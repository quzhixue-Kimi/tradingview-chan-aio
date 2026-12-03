// 单通道快照 runner 可执行入口
mod runner {
    use std::fs::File;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use anyhow::{Context, Result, anyhow, ensure};
    use chrono::{NaiveDateTime, TimeZone, Utc};
    use clap::Parser;
    use csv::ReaderBuilder;

    use chan_core::BarData;
    use chan_core::common::{CFreq, resolve_runtime_path};
    use chan_core::config::ChanConfig;
    use chan_core::domain::{
        AnalysisContext, BspInfo, CBi, CSeg, Element, ElementProvider, EngineSnapshot, KLineUnit,
        SegProvider, TradeInfo, ZSProvider,
    };
    use chan_core::engine::ChanEngine;
    use chan_core::internal::engine::ChanEngineInternalExt;
    use chan_core::internal::pipeline::bar_generator::{BarGenerator, freq_start_time};

    #[derive(Debug, Parser)]
    struct Args {
        /// 输入 CSV 文件 (必须包含 time, open, high, low, close 列)
        #[arg(long, default_value = "../test_data/klu_1m.csv")]
        input: PathBuf,

        /// 缠论配置文件
        #[arg(long, default_value = "../test_data/chan_config.yaml")]
        config: PathBuf,

        /// 处理的 bar 数量，为 0 表示全部
        #[arg(long, default_value_t = 0)]
        limit: usize,

        /// 目标频率，例如 5m
        #[arg(long, default_value = "5m")]
        target_freq: String,

        /// 禁用快照（仅执行基线流程）
        #[arg(long, default_value_t = false)]
        disable_snapshot: bool,
    }

    pub fn main() -> Result<()> {
        let args = Args::parse();
        execute(args)
    }

    fn execute(args: Args) -> Result<()> {
        let input_path = resolve_runtime_path(&args.input);
        let config_path = resolve_runtime_path(&args.config);
        let bars = load_bars(&input_path, args.limit)
            .with_context(|| format!("加载数据 {:?} 失败", input_path))?;
        ensure!(!bars.is_empty(), "输入数据为空: {:?}", input_path);

        let mut config = ChanConfig::from_path_or_default_sample(&config_path)
            .with_context(|| format!("读取配置 {:?} 失败", config_path))?;
        // 以 API 覆盖方式启用 trigger_step，避免外部配置漂移
        config.global_config.trigger_step = true;

        let target_freq = CFreq::parse(&args.target_freq)
            .with_context(|| format!("解析频率 {} 失败", args.target_freq))?;
        let base_freq = CFreq::parse("1m").expect("1m freq must parse");
        ensure!(
            target_freq.to_seconds() >= base_freq.to_seconds(),
            "目标频率必须大于等于基础频率"
        );

        println!(
            "📦 数据源 {:?} | limit={} | 实际加载 {} 条 | target_freq={} | disable_snapshot={}",
            input_path,
            args.limit,
            bars.len(),
            target_freq,
            args.disable_snapshot
        );

        let mut baseline = ChanEngine::new(config.clone());
        let mut rewind = ChanEngine::new(config);

        let mut snapshot: Option<SnapshotState> = None;

        #[derive(Clone)]
        struct SnapshotState {
            snapshot: EngineSnapshot,
            window_start: chrono::DateTime<chrono::Utc>,
        }

        let mut generator = BarGenerator::new(base_freq, target_freq);

        let start = Instant::now();
        let mut recompute_time = Duration::ZERO;
        let mut recompute_calls = 0usize;

        for bar in bars.iter() {
            let finished = generator.update(bar);

            if args.disable_snapshot {
                if let Some(finished_bar) = finished {
                    apply_bar(&mut baseline, &finished_bar, &target_freq)
                        .with_context(|| format!("baseline 处理失败 @{}", finished_bar.dt))?;
                }
                continue;
            }

            if let Some(finished_bar) = finished.clone() {
                let window_start = freq_start_time(finished_bar.dt, &target_freq);

                if !args.disable_snapshot {
                    if let Some(state) = snapshot.as_ref() {
                        if state.window_start == window_start {
                            rewind.restore_snapshot(&state.snapshot);
                            recompute_time += recompute_buy_sell_points(&mut rewind)?;
                            recompute_calls += 1;
                        }
                    }
                }

                apply_bar(&mut baseline, &finished_bar, &target_freq)
                    .with_context(|| format!("baseline 处理失败 @{}", finished_bar.dt))?;

                if !args.disable_snapshot {
                    if let Some(state) = snapshot.as_ref() {
                        if state.window_start == window_start {
                            rewind.restore_snapshot(&state.snapshot);
                            recompute_time += recompute_buy_sell_points(&mut rewind)?;
                            recompute_calls += 1;
                        }
                    }
                }

                if args.disable_snapshot {
                    apply_bar(&mut baseline, &finished_bar, &target_freq)?;
                } else {
                    apply_bar(&mut rewind, &finished_bar, &target_freq)
                        .with_context(|| format!("rewind 处理失败 @{}", finished_bar.dt))?;

                    ensure_engine_state_eq(&baseline, &rewind)
                        .with_context(|| format!("回滚引擎与基线不一致 @{}", finished_bar.dt))?;

                    snapshot = None;
                }
            }

            let current_opt = generator.current_bar().cloned();

            if let Some(current_bar) = current_opt {
                if !args.disable_snapshot {
                    let window_start = freq_start_time(current_bar.dt, &target_freq);

                    match &snapshot {
                        Some(state) if state.window_start == window_start => {
                            rewind.restore_snapshot(&state.snapshot);
                            recompute_time += recompute_buy_sell_points(&mut rewind)?;
                            recompute_calls += 1;
                        }
                        _ => {
                            let state = SnapshotState {
                                snapshot: rewind.capture_snapshot(),
                                window_start,
                            };
                            snapshot = Some(state);
                        }
                    }

                    apply_bar(&mut rewind, &current_bar, &target_freq)
                        .with_context(|| format!("rewind current 处理失败 @{}", current_bar.dt))?;

                    if let Some(state) = snapshot.as_ref() {
                        rewind.restore_snapshot(&state.snapshot);
                        recompute_time += recompute_buy_sell_points(&mut rewind)?;
                        recompute_calls += 1;
                    }
                }
            }
        }

        if let Some(pending) = generator.finalize_current() {
            if args.disable_snapshot {
                apply_bar(&mut baseline, &pending, &target_freq)
                    .with_context(|| format!("baseline flush 失败 @{}", pending.dt))?;
            } else {
                apply_bar(&mut baseline, &pending, &target_freq)
                    .with_context(|| format!("baseline flush 失败 @{}", pending.dt))?;

                if let Some(state) = snapshot.as_ref() {
                    rewind.restore_snapshot(&state.snapshot);
                    recompute_time += recompute_buy_sell_points(&mut rewind)?;
                    recompute_calls += 1;
                }

                apply_bar(&mut rewind, &pending, &target_freq)
                    .with_context(|| format!("rewind flush 失败 @{}", pending.dt))?;
                ensure_engine_state_eq(&baseline, &rewind)
                    .with_context(|| format!("回滚引擎与基线不一致 @{}", pending.dt))?;
            }
        }

        let elapsed = start.elapsed();
        println!(
            "✅ 单周期快照重放通过 | 条数 {} | 耗时 {:.3?} | 平均 {:.6?}/bar",
            bars.len(),
            elapsed,
            elapsed / (bars.len() as u32)
        );

        if !args.disable_snapshot && recompute_calls > 0 {
            let ratio = if elapsed.is_zero() {
                0.0
            } else {
                recompute_time.as_secs_f64() / elapsed.as_secs_f64() * 100.0
            };
            println!(
                "🕒 买卖点全量重算: {} 次 | 累计 {:.3?} | 占总耗时 {:.2}%",
                recompute_calls, recompute_time, ratio
            );
        }

        Ok(())
    }

    fn apply_bar(engine: &mut ChanEngine, bar: &BarData, freq: &CFreq) -> Result<()> {
        let klu_idx = engine.context().kline_units_len();

        let trade_info = TradeInfo::with_volume(bar.volume);

        let klu = KLineUnit::new(
            klu_idx,
            *freq,
            bar.dt.timestamp_millis(),
            bar.open,
            bar.high,
            bar.low,
            bar.close,
            Some(trade_info),
            true,
        )?;

        engine
            .on_bar(&klu)
            .with_context(|| format!("engine.on_bar 失败 @{}", bar.dt))?;

        Ok(())
    }

    fn recompute_buy_sell_points(engine: &mut ChanEngine) -> Result<Duration> {
        let start = Instant::now();
        engine
            .cal_seg_and_zs()
            .map_err(|err| anyhow!("cal_seg_and_zs 失败: {err}"))?;
        Ok(start.elapsed())
    }

    fn load_bars(path: &PathBuf, limit: usize) -> Result<Vec<BarData>> {
        ensure!(path.exists(), "数据文件 {:?} 不存在", path);
        let file = File::open(path).with_context(|| format!("打开 {:?} 失败", path))?;
        let mut reader = ReaderBuilder::new().has_headers(true).from_reader(file);

        let mut bars = Vec::new();
        for (idx, record) in reader.records().enumerate() {
            if limit > 0 && idx >= limit {
                break;
            }
            let record = record?;
            let ts_str = record
                .get(0)
                .ok_or_else(|| anyhow!("缺少 time 列 (row {})", idx))?;
            let dt = NaiveDateTime::parse_from_str(ts_str, "%Y-%m-%d %H:%M:%S")
                .with_context(|| format!("无法解析时间 {}", ts_str))?;
            let dt = Utc.from_utc_datetime(&dt);

            let open: f64 = record
                .get(1)
                .ok_or_else(|| anyhow!("缺少 open 列 (row {})", idx))?
                .parse()?;
            let high: f64 = record
                .get(2)
                .ok_or_else(|| anyhow!("缺少 high 列 (row {})", idx))?
                .parse()?;
            let low: f64 = record
                .get(3)
                .ok_or_else(|| anyhow!("缺少 low 列 (row {})", idx))?
                .parse()?;
            let close: f64 = record
                .get(4)
                .ok_or_else(|| anyhow!("缺少 close 列 (row {})", idx))?
                .parse()?;

            bars.push(BarData::new(dt, open, high, low, close, 0.0));
        }

        Ok(bars)
    }

    fn float_eq(lhs: f64, rhs: f64) -> bool {
        (lhs - rhs).abs() <= 1e-9
    }

    fn ensure_engine_state_eq(expected: &ChanEngine, actual: &ChanEngine) -> Result<()> {
        let exp_ctx = expected.context();
        let act_ctx = actual.context();

        ensure!(
            exp_ctx.klcs.len() == act_ctx.klcs.len(),
            "聚合 K 线数量不一致: expected={} actual={}",
            exp_ctx.klcs.len(),
            act_ctx.klcs.len()
        );
        for (idx, (lhs, rhs)) in exp_ctx.klcs.iter().zip(act_ctx.klcs.iter()).enumerate() {
            ensure!(lhs.idx == rhs.idx, "klc[{}] idx 不一致", idx);
            ensure!(
                float_eq(lhs.high, rhs.high),
                "klc[{}] high 不一致 (lhs={} rhs={})",
                idx,
                lhs.high,
                rhs.high
            );
            ensure!(
                float_eq(lhs.low, rhs.low),
                "klc[{}] low 不一致 (lhs={} rhs={})",
                idx,
                lhs.low,
                rhs.low
            );
            ensure!(
                lhs.direction == rhs.direction,
                "klc[{}] direction 不一致",
                idx
            );
            ensure!(
                lhs.klu_start_idx == rhs.klu_start_idx,
                "klc[{}] klu_start_idx 不一致",
                idx
            );
            ensure!(
                lhs.klu_end_idx == rhs.klu_end_idx,
                "klc[{}] klu_end_idx 不一致",
                idx
            );
            ensure!(lhs.fx_type == rhs.fx_type, "klc[{}] fx_type 不一致", idx);
        }

        ensure!(
            exp_ctx.klus.len() == act_ctx.klus.len(),
            "KLU 数量不一致: {} vs {}",
            exp_ctx.klus.len(),
            act_ctx.klus.len()
        );

        ensure!(
            exp_ctx.bis.len() == act_ctx.bis.len(),
            "笔数量不一致: {} vs {}",
            exp_ctx.bis.len(),
            act_ctx.bis.len()
        );
        for (idx, (lhs, rhs)) in exp_ctx.bis.iter().zip(act_ctx.bis.iter()).enumerate() {
            ensure!(lhs.idx == rhs.idx, "bis[{}] idx 不一致", idx);
            ensure!(
                lhs.begin_klc_idx == rhs.begin_klc_idx,
                "bis[{}] begin 不一致",
                idx
            );
            ensure!(
                lhs.end_klc_idx == rhs.end_klc_idx,
                "bis[{}] end 不一致",
                idx
            );
            ensure!(
                lhs.direction == rhs.direction,
                "bis[{}] direction 不一致",
                idx
            );
            ensure!(lhs.is_sure == rhs.is_sure, "bis[{}] is_sure 不一致", idx);
        }

        ensure!(
            exp_ctx.segs.len() == act_ctx.segs.len(),
            "线段数量不一致: {} vs {}",
            exp_ctx.segs.len(),
            act_ctx.segs.len()
        );
        for (idx, (lhs, rhs)) in exp_ctx.segs.iter().zip(act_ctx.segs.iter()).enumerate() {
            ensure!(lhs.id == rhs.id, "seg[{}] id 不一致", idx);
            ensure!(
                lhs.start_element_id == rhs.start_element_id,
                "seg[{}] start_element_id 不一致",
                idx
            );
            ensure!(
                lhs.end_element_id == rhs.end_element_id,
                "seg[{}] end_element_id 不一致",
                idx
            );
            ensure!(lhs.is_sure == rhs.is_sure, "seg[{}] is_sure 不一致", idx);
            ensure!(lhs.dir == rhs.dir, "seg[{}] dir 不一致", idx);
            ensure!(
                lhs.element_list == rhs.element_list,
                "seg[{}] element_list 不一致",
                idx
            );
        }

        ensure!(
            exp_ctx.segs_seg.len() == act_ctx.segs_seg.len(),
            "线段的线段数量不一致: {} vs {}",
            exp_ctx.segs_seg.len(),
            act_ctx.segs_seg.len()
        );
        for (idx, (lhs, rhs)) in exp_ctx
            .segs_seg
            .iter()
            .zip(act_ctx.segs_seg.iter())
            .enumerate()
        {
            ensure!(lhs.id == rhs.id, "segseg[{}] id 不一致", idx);
            ensure!(
                lhs.start_element_id == rhs.start_element_id,
                "segseg[{}] start_element_id 不一致",
                idx
            );
            ensure!(
                lhs.end_element_id == rhs.end_element_id,
                "segseg[{}] end_element_id 不一致",
                idx
            );
            ensure!(lhs.is_sure == rhs.is_sure, "segseg[{}] is_sure 不一致", idx);
        }

        compare_zs_list::<CBi>(exp_ctx, act_ctx, "BZS")?;
        compare_zs_list::<CSeg<CBi>>(exp_ctx, act_ctx, "SZS")?;

        compare_bsp_lists(
            &expected.bi_bsp_infos(),
            exp_ctx.bbs_point_list.last_sure_pos,
            exp_ctx.bbs_point_list.last_sure_seg_idx,
            &actual.bi_bsp_infos(),
            act_ctx.bbs_point_list.last_sure_pos,
            act_ctx.bbs_point_list.last_sure_seg_idx,
            "BBS",
        )?;
        compare_bsp_lists(
            &expected.seg_bsp_infos(),
            exp_ctx.sbs_point_list.last_sure_pos,
            exp_ctx.sbs_point_list.last_sure_seg_idx,
            &actual.seg_bsp_infos(),
            act_ctx.sbs_point_list.last_sure_pos,
            act_ctx.sbs_point_list.last_sure_seg_idx,
            "SBS",
        )?;

        compare_metrics(exp_ctx, act_ctx)?;

        Ok(())
    }

    fn compare_zs_list<T>(
        lhs_ctx: &AnalysisContext,
        rhs_ctx: &AnalysisContext,
        name: &str,
    ) -> Result<()>
    where
        T: Element + ElementProvider + SegProvider + ZSProvider,
    {
        let lhs_zs = T::get_zs_list(lhs_ctx);
        let rhs_zs = T::get_zs_list(rhs_ctx);

        ensure!(
            lhs_zs.len() == rhs_zs.len(),
            "{} 数量不一致: {} vs {}",
            name,
            lhs_zs.len(),
            rhs_zs.len()
        );

        for (idx, (lhs, rhs)) in lhs_zs.iter().zip(rhs_zs.iter()).enumerate() {
            ensure!(
                lhs.is_sure == rhs.is_sure,
                "{}[{}] is_sure 不一致",
                name,
                idx
            );
            ensure!(
                lhs.begin_element_id == rhs.begin_element_id,
                "{}[{}] begin_element_id 不一致",
                name,
                idx
            );
            ensure!(
                lhs.end_element_id == rhs.end_element_id,
                "{}[{}] end_element_id 不一致",
                name,
                idx
            );
            ensure!(
                lhs.element_list == rhs.element_list,
                "{}[{}] element_list 不一致",
                name,
                idx
            );
        }

        Ok(())
    }

    fn compare_bsp_lists(
        lhs_infos: &[BspInfo],
        lhs_last_sure_pos: i32,
        lhs_last_sure_seg_idx: i32,
        rhs_infos: &[BspInfo],
        rhs_last_sure_pos: i32,
        rhs_last_sure_seg_idx: i32,
        name: &str,
    ) -> Result<()> {
        let mut lhs_entries: Vec<_> = lhs_infos
            .iter()
            .map(|info| {
                (
                    info.element,
                    info.klu_idx,
                    info.is_buy,
                    info.types.to_vec(),
                    info.relate_bsp1_element,
                    info.features.to_hash_map(),
                )
            })
            .collect();
        lhs_entries.sort_by_key(|entry| entry.0);

        let mut rhs_entries: Vec<_> = rhs_infos
            .iter()
            .map(|info| {
                (
                    info.element,
                    info.klu_idx,
                    info.is_buy,
                    info.types.to_vec(),
                    info.relate_bsp1_element,
                    info.features.to_hash_map(),
                )
            })
            .collect();
        rhs_entries.sort_by_key(|entry| entry.0);

        if lhs_entries.len() != rhs_entries.len() {
            eprintln!(
                "[{}] len mismatch: lhs={} rhs={}",
                name,
                lhs_entries.len(),
                rhs_entries.len()
            );
            eprintln!("lhs entries: {:?}", lhs_entries);
            eprintln!("rhs entries: {:?}", rhs_entries);
            anyhow::bail!(
                "{} 数量不一致: {} vs {} (lhs_last_sure_pos={} rhs_last_sure_pos={} lhs_last_sure_seg_idx={} rhs_last_sure_seg_idx={})",
                name,
                lhs_entries.len(),
                rhs_entries.len(),
                lhs_last_sure_pos,
                rhs_last_sure_pos,
                lhs_last_sure_seg_idx,
                rhs_last_sure_seg_idx
            );
        }

        for (idx, (lhs_entry, rhs_entry)) in lhs_entries.iter().zip(rhs_entries.iter()).enumerate()
        {
            ensure!(
                lhs_entry.0 == rhs_entry.0,
                "{}[{}] element 不一致",
                name,
                idx
            );
            ensure!(
                lhs_entry.1 == rhs_entry.1,
                "{}[{}] klu_idx 不一致",
                name,
                idx
            );
            ensure!(
                lhs_entry.2 == rhs_entry.2,
                "{}[{}] is_buy 不一致",
                name,
                idx
            );
            ensure!(lhs_entry.3 == rhs_entry.3, "{}[{}] types 不一致", name, idx);
            ensure!(
                lhs_entry.4 == rhs_entry.4,
                "{}[{}] relate_bsp1 不一致",
                name,
                idx
            );
            ensure!(
                lhs_entry.5 == rhs_entry.5,
                "{}[{}] features 不一致",
                name,
                idx
            );
        }

        Ok(())
    }

    fn compare_metrics(lhs_ctx: &AnalysisContext, rhs_ctx: &AnalysisContext) -> Result<()> {
        match (&lhs_ctx.metric_models, &rhs_ctx.metric_models) {
            (Some(lhs_models), Some(rhs_models)) => {
                ensure!(
                    lhs_models.models.len() == rhs_models.models.len(),
                    "指标模型数量不一致"
                );

                for (idx, (lhs_model, rhs_model)) in lhs_models
                    .models
                    .iter()
                    .zip(rhs_models.models.iter())
                    .enumerate()
                {
                    ensure!(
                        std::mem::discriminant(lhs_model) == std::mem::discriminant(rhs_model),
                        "指标模型类型不一致 @{}",
                        idx
                    );
                }
                Ok(())
            }
            (None, None) => Ok(()),
            _ => Err(anyhow!(
                "指标模型存在与否不一致: lhs={:?} rhs={:?}",
                lhs_ctx.metric_models.is_some(),
                rhs_ctx.metric_models.is_some()
            )),
        }
    }
}

fn main() -> anyhow::Result<()> {
    runner::main()
}
