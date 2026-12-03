// 多通道快照对比 runner 入口
mod snapshot_runner {
    use std::collections::{HashMap, HashSet};
    use std::fs::File;
    use std::path::PathBuf;
    use std::time::Instant;

    use anyhow::{Context, Result, anyhow, ensure};
    use chrono::{NaiveDateTime, TimeZone, Utc};
    use clap::{Parser, ValueEnum};
    use csv::ReaderBuilder;

    use chan_core::BarData;
    use chan_core::common::{CFreq, resolve_runtime_path};
    use chan_core::config::ChanConfig;
    use chan_core::domain::{
        BollModel, BspInfo, CBSPoint, CBi, CMACD, CSeg, CTrendLine, CTrendModel, CZS, Element,
        ElementProvider, KDJ, Line, MetricModelEnum, MetricModelList, RSI, SegProvider, ZSProvider,
    };
    use chan_core::engine::ChanEngine;
    use chan_core::internal::engine::ChanEngineInternalExt;
    use chan_core::internal::pipeline::{CBSPointList, CEigen, CEigenFX};
    use chan_core::multi_chan::{CMultiChan, CMultiChanBuilder};

    #[derive(Debug, Clone, Copy, ValueEnum)]
    enum CompareMode {
        All,
        Metric,
    }

    #[derive(Debug, Parser)]
    struct Args {
        #[arg(long, default_value = "../test_data/klu_1m.csv")]
        input: PathBuf,

        #[arg(long, default_value = "../test_data/chan_config.yaml")]
        config: PathBuf,

        #[arg(long, default_value = "1m,5m,30m,4h")]
        freqs: String,

        /// 0 表示处理全部数据
        #[arg(long, default_value_t = 0)]
        limit: usize,

        #[arg(long, default_value_t = CompareMode::All, value_enum)]
        compare: CompareMode,

        /// 是否为 snapshot 引擎启用自动快照（baseline 始终关闭）
        #[arg(long, default_value_t = true)]
        auto_snapshot: bool,

        #[arg(long)]
        progress: bool,
    }

    pub fn run() -> Result<()> {
        let args = Args::parse();
        execute(args)
    }

    fn execute(args: Args) -> Result<()> {
        let input_path = resolve_runtime_path(&args.input);
        let config_path = resolve_runtime_path(&args.config);
        let freq_list = parse_freqs(&args.freqs)?;
        ensure!(
            !freq_list.is_empty(),
            "频率列表不能为空，当前参数: {}",
            args.freqs
        );

        let base_config = ChanConfig::from_path_or_default_sample(&config_path)
            .with_context(|| format!("加载配置文件 {:?} 失败", config_path))?;
        let mut config_map = HashMap::new();
        for freq in &freq_list {
            config_map.insert(*freq, base_config.clone());
        }

        let bars = load_bars(&input_path, args.limit)?;
        ensure!(!bars.is_empty(), "输入数据为空: {:?}", input_path);

        let base_freq = freq_list[0];

        let mut baseline = build_multi_from_map(&freq_list, &config_map, base_freq, false)
            .context("初始化 baseline CMultiChan 失败")?;
        let mut snapshot =
            build_multi_from_map(&freq_list, &config_map, base_freq, args.auto_snapshot)
                .context("初始化带快照的 CMultiChan 失败")?;

        println!(
            "📈 处理频率: {} (基础周期 {})",
            freq_list
                .iter()
                .map(|f| f.to_string())
                .collect::<Vec<_>>()
                .join(","),
            base_freq
        );
        println!(
            "📦 数据源: {:?} | limit={} | 实际加载 {} 条 | auto_snapshot={}",
            input_path,
            args.limit,
            bars.len(),
            args.auto_snapshot
        );

        let start = Instant::now();
        let mut committed_klus: HashMap<CFreq, usize> = freq_list.iter().map(|f| (*f, 0)).collect();

        let total_bars = bars.len();
        for (idx, bar) in bars.iter().enumerate() {
            baseline
                .push_bar(bar)
                .with_context(|| format!("Baseline on_bar 失败 @{}", bar.dt))?;

            snapshot
                .push_bar(bar)
                .with_context(|| format!("Snapshot on_bar 失败 @{}", bar.dt))?;

            compare_engine_for_freq(&baseline, &snapshot, &base_freq, args.compare)
                .with_context(|| format!("多周期状态对齐失败 @[{}] freq={}", bar.dt, base_freq))?;

            for freq in freq_list.iter().filter(|freq| **freq != base_freq) {
                let baseline_engine = baseline
                    .get_engine_by_freq(freq)
                    .ok_or_else(|| anyhow!(format!("baseline 缺少周期 {}", freq)))?;
                let current_len = baseline_engine.context().klus.len();
                let entry = committed_klus.entry(*freq).or_insert(0);
                if current_len > *entry {
                    compare_engine_for_freq(&baseline, &snapshot, freq, args.compare)
                        .with_context(|| {
                            format!("多周期状态对齐失败 @[{}] freq={}", bar.dt, freq)
                        })?;
                    *entry = current_len;
                }
            }

            if args.progress {
                let processed = idx + 1;
                if processed % 50_000 == 0 || processed == total_bars {
                    println!(
                        "    progress: {}/{} ({:.2}%)",
                        processed,
                        total_bars,
                        (processed as f64) * 100.0 / (total_bars as f64)
                    );
                }
            }
        }

        // 数据流结束时，自动快照引擎可能仍停留在未确认窗口，需要回滚到最后一次确认态
        snapshot.rollback_uncommitted();
        for freq in &freq_list {
            compare_engine_for_freq(&baseline, &snapshot, freq, args.compare)
                .with_context(|| format!("末尾多周期状态不一致 freq={}", freq))?;
            if *freq != base_freq {
                if let Some(engine) = baseline.get_engine_by_freq(freq) {
                    committed_klus.insert(*freq, engine.context().klus.len());
                }
            }
        }

        let elapsed = start.elapsed();

        println!(
            "✅ 所有周期输出一致 | 耗时 {:.2?} | 平均 {:.6?}/bar",
            elapsed,
            elapsed / (bars.len() as u32)
        );

        Ok(())
    }

    fn parse_freqs(freqs: &str) -> Result<Vec<CFreq>> {
        let mut uniq = HashSet::new();
        let mut list = Vec::new();
        for item in freqs.split(',') {
            let trimmed = item.trim();
            if trimmed.is_empty() {
                continue;
            }
            let freq =
                CFreq::parse(trimmed).with_context(|| format!("解析周期 `{}` 失败", trimmed))?;
            ensure!(
                uniq.insert(freq.to_seconds()),
                "频率列表包含重复项: {}",
                trimmed
            );
            list.push(freq);
        }
        ensure!(!list.is_empty(), "频率列表不能为空，当前参数: {}", freqs);
        list.sort_by_key(|f| f.to_seconds());
        Ok(list)
    }

    fn load_bars(path: &PathBuf, limit: usize) -> Result<Vec<BarData>> {
        ensure!(path.exists(), "数据文件 {:?} 不存在", path);
        let file = File::open(path).with_context(|| format!("无法打开 {:?}", path))?;
        let mut reader = ReaderBuilder::new().has_headers(true).from_reader(file);
        let mut bars = Vec::new();

        for (idx, record) in reader.records().enumerate() {
            let record = record?;
            if limit > 0 && idx >= limit {
                break;
            }
            let ts_str = record
                .get(0)
                .ok_or_else(|| anyhow!("缺少 time 列 (row={})", idx))?;
            let dt = NaiveDateTime::parse_from_str(ts_str, "%Y-%m-%d %H:%M:%S")
                .with_context(|| format!("无法解析时间: {}", ts_str))?;
            let dt = Utc.from_utc_datetime(&dt);

            let open_str = record
                .get(1)
                .ok_or_else(|| anyhow!("缺少 open 列 (row={})", idx))?;
            let open: f64 = open_str
                .trim()
                .parse()
                .with_context(|| format!("无法解析 open='{}' (row={})", open_str, idx))?;

            let high_str = record
                .get(2)
                .ok_or_else(|| anyhow!("缺少 high 列 (row={})", idx))?;
            let high: f64 = high_str
                .trim()
                .parse()
                .with_context(|| format!("无法解析 high='{}' (row={})", high_str, idx))?;

            let low_str = record
                .get(3)
                .ok_or_else(|| anyhow!("缺少 low 列 (row={})", idx))?;
            let low: f64 = low_str
                .trim()
                .parse()
                .with_context(|| format!("无法解析 low='{}' (row={})", low_str, idx))?;

            let close_str = record
                .get(4)
                .ok_or_else(|| anyhow!("缺少 close 列 (row={})", idx))?;
            let close: f64 = close_str
                .trim()
                .parse()
                .with_context(|| format!("无法解析 close='{}' (row={})", close_str, idx))?;

            bars.push(BarData::new(dt, open, high, low, close, 0.0));
        }

        Ok(bars)
    }

    fn build_multi_from_map(
        freqs: &[CFreq],
        configs: &HashMap<CFreq, ChanConfig>,
        base: CFreq,
        auto_snapshot: bool,
    ) -> Result<CMultiChan> {
        let mut builder = CMultiChanBuilder::new(base).enable_auto_snapshot(auto_snapshot);
        for freq in freqs {
            let cfg = configs
                .get(freq)
                .cloned()
                .ok_or_else(|| anyhow!("缺少周期 {freq} 的配置"))?;
            builder = builder.with_level(*freq, cfg);
        }
        Ok(builder.with_trigger_step(true).build()?)
    }

    fn compare_engine_for_freq(
        reference: &CMultiChan,
        candidate: &CMultiChan,
        freq: &CFreq,
        mode: CompareMode,
    ) -> Result<()> {
        let base_engine = reference
            .get_engine_by_freq(freq)
            .ok_or_else(|| anyhow!(format!("reference 缺少周期 {}", freq)))?;
        let snap_engine = candidate
            .get_engine_by_freq(freq)
            .ok_or_else(|| anyhow!(format!("candidate 缺少周期 {}", freq)))?;

        match mode {
            CompareMode::All => {
                compare_engines(base_engine, snap_engine)
                    .with_context(|| format!("周期 {} 的快照输出与基线不一致", freq))?;
                compare_metric_models(base_engine, snap_engine)
                    .with_context(|| format!("周期 {} 的指标状态不一致", freq))?;
            }
            CompareMode::Metric => compare_metric_models(base_engine, snap_engine)
                .with_context(|| format!("周期 {} 的指标状态不一致", freq))?,
        }

        Ok(())
    }

    fn compare_engines(base: &ChanEngine, candidate: &ChanEngine) -> Result<()> {
        ensure!(
            base.context().klcs.len() == candidate.context().klcs.len(),
            "聚合 K 线数量不一致: {} vs {}",
            base.context().klcs.len(),
            candidate.context().klcs.len()
        );
        for (idx, (lhs, rhs)) in base
            .context()
            .klcs
            .iter()
            .zip(candidate.context().klcs.iter())
            .enumerate()
        {
            ensure!(lhs.idx == rhs.idx, "klc[{}] idx 不一致", idx);
            ensure!(
                float_eq(lhs.high, rhs.high),
                "klc[{}] high 不一致 (base={} snapshot={})",
                idx,
                lhs.high,
                rhs.high
            );
            ensure!(
                float_eq(lhs.low, rhs.low),
                "klc[{}] low 不一致 (base={} snapshot={})",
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
                "klc[{}] klu_start 不一致",
                idx
            );
            ensure!(
                lhs.klu_end_idx == rhs.klu_end_idx,
                "klc[{}] klu_end 不一致",
                idx
            );
            ensure!(lhs.fx_type == rhs.fx_type, "klc[{}] fx_type 不一致", idx);
        }

        ensure!(
            base.context().klus.len() == candidate.context().klus.len(),
            "KLU 数量不一致"
        );

        ensure!(
            base.last_sure_seg_start_bi_idx() == candidate.last_sure_seg_start_bi_idx(),
            "last_sure_seg_start_bi_idx 不一致: base={} snapshot={}",
            base.last_sure_seg_start_bi_idx(),
            candidate.last_sure_seg_start_bi_idx()
        );
        ensure!(
            base.last_sure_segseg_start_bi_idx() == candidate.last_sure_segseg_start_bi_idx(),
            "last_sure_segseg_start_bi_idx 不一致: base={} snapshot={}",
            base.last_sure_segseg_start_bi_idx(),
            candidate.last_sure_segseg_start_bi_idx()
        );
        ensure_kline_processor_state(base, candidate)?;

        let base_bis = &base.context().bis;
        let snap_bis = &candidate.context().bis;
        ensure!(base_bis.len() == snap_bis.len(), "笔数量不一致");
        for (idx, (lhs, rhs)) in base_bis.iter().zip(snap_bis.iter()).enumerate() {
            ensure_bi_eq(idx, lhs, rhs)?;
        }
        let base_segs = &base.context().segs;
        let snap_segs = &candidate.context().segs;
        ensure!(base_segs.len() == snap_segs.len(), "线段数量不一致");
        for (idx, (lhs, rhs)) in base_segs.iter().zip(snap_segs.iter()).enumerate() {
            ensure_seg_eq("seg", idx, lhs, rhs)?;
        }

        let base_segseg = &base.context().segs_seg;
        let snap_segseg = &candidate.context().segs_seg;
        ensure!(
            base_segseg.len() == snap_segseg.len(),
            "线段的线段数量不一致"
        );
        for (idx, (lhs, rhs)) in base_segseg.iter().zip(snap_segseg.iter()).enumerate() {
            ensure_seg_eq("segseg", idx, lhs, rhs)?;
        }

        let base_bzs_len = base.context().bzs.len();
        let snap_bzs_len = candidate.context().bzs.len();
        if base_bzs_len != snap_bzs_len {
            ensure!(base_bzs_len == snap_bzs_len, "笔中枢数量不一致");
        }
        for (idx, (lhs, rhs)) in base
            .context()
            .bzs
            .iter()
            .zip(candidate.context().bzs.iter())
            .enumerate()
        {
            ensure_czs_eq("bzs", idx, lhs, rhs)?;
        }

        ensure!(
            base.bzs_list.last_sure_pos == candidate.bzs_list.last_sure_pos,
            "BZS last_sure_pos 不一致: base={} snapshot={}",
            base.bzs_list.last_sure_pos,
            candidate.bzs_list.last_sure_pos
        );
        ensure!(
            base.bzs_list.last_seg_idx == candidate.bzs_list.last_seg_idx,
            "BZS last_seg_idx 不一致: base={} snapshot={}",
            base.bzs_list.last_seg_idx,
            candidate.bzs_list.last_seg_idx
        );
        ensure!(
            base.bzs_list.free_item_lst == candidate.bzs_list.free_item_lst,
            "BZS free_item_lst 不一致"
        );

        ensure!(
            base.context().szs.len() == candidate.context().szs.len(),
            "线段中枢数量不一致"
        );
        for (idx, (lhs, rhs)) in base
            .context()
            .szs
            .iter()
            .zip(candidate.context().szs.iter())
            .enumerate()
        {
            ensure_czs_eq("szs", idx, lhs, rhs)?;
        }

        ensure!(
            base.szs_list.last_sure_pos == candidate.szs_list.last_sure_pos,
            "SZS last_sure_pos 不一致: base={} snapshot={}",
            base.szs_list.last_sure_pos,
            candidate.szs_list.last_sure_pos
        );
        ensure!(
            base.szs_list.last_seg_idx == candidate.szs_list.last_seg_idx,
            "SZS last_seg_idx 不一致: base={} snapshot={}",
            base.szs_list.last_seg_idx,
            candidate.szs_list.last_seg_idx
        );
        ensure!(
            base.szs_list.free_item_lst == candidate.szs_list.free_item_lst,
            "SZS free_item_lst 不一致"
        );

        compare_bsp_lists(
            &base.context().bbs_point_list,
            &candidate.context().bbs_point_list,
            "BBS",
        )?;
        compare_bsp_lists(
            &base.context().sbs_point_list,
            &candidate.context().sbs_point_list,
            "SBS",
        )?;

        Ok(())
    }

    fn compare_metric_models(base: &ChanEngine, candidate: &ChanEngine) -> Result<()> {
        ensure_metric_models_eq(
            base.context().metric_models.as_ref(),
            candidate.context().metric_models.as_ref(),
        )
    }

    fn compare_bsp_lists<T>(
        base: &CBSPointList<T>,
        candidate: &CBSPointList<T>,
        name: &str,
    ) -> Result<()>
    where
        T: Element + ElementProvider + SegProvider + ZSProvider + std::fmt::Debug,
    {
        if base.len() != candidate.len() {
            return Err(anyhow!(
                "{} 数量不一致: {} vs {} (base_last_sure_pos={} snap_last_sure_pos={} base_last_sure_seg_idx={} snap_last_sure_seg_idx={})",
                name,
                base.len(),
                candidate.len(),
                base.last_sure_pos(),
                candidate.last_sure_pos(),
                base.last_sure_seg_idx(),
                candidate.last_sure_seg_idx()
            ));
        }

        ensure!(
            base.last_sure_pos() == candidate.last_sure_pos(),
            "{} last_sure_pos 不一致: base={} snapshot={}",
            name,
            base.last_sure_pos(),
            candidate.last_sure_pos()
        );
        ensure!(
            base.last_sure_seg_idx() == candidate.last_sure_seg_idx(),
            "{} last_sure_seg_idx 不一致: base={} snapshot={}",
            name,
            base.last_sure_seg_idx(),
            candidate.last_sure_seg_idx()
        );

        for (idx, (lhs, rhs)) in base
            .iter_ordered_infos()
            .zip(candidate.iter_ordered_infos())
            .enumerate()
        {
            ensure!(
                lhs.element == rhs.element,
                "{}[{}] element 不一致",
                name,
                idx
            );
            ensure!(lhs.is_buy == rhs.is_buy, "{}[{}] is_buy 不一致", name, idx);
            ensure!(lhs.types == rhs.types, "{}[{}] types 不一致", name, idx);
            ensure!(
                lhs.klu_idx == rhs.klu_idx,
                "{}[{}] klu_idx 不一致",
                name,
                idx
            );
            ensure!(
                lhs.is_segbsp == rhs.is_segbsp,
                "{}[{}] is_segbsp 不一致",
                name,
                idx
            );
            ensure!(
                lhs.relate_bsp1_element == rhs.relate_bsp1_element,
                "{}[{}] relate_bsp1_element 不一致",
                name,
                idx
            );
            ensure!(
                lhs.is_target == rhs.is_target,
                "{}[{}] is_target 不一致",
                name,
                idx
            );
            ensure_features_eq(name, idx, &lhs.features, &rhs.features)?;
        }

        Ok(())
    }

    fn ensure_kline_processor_state(base: &ChanEngine, candidate: &ChanEngine) -> Result<()> {
        let base_state = base.kline_processor_state();
        let snap_state = candidate.kline_processor_state();
        ensure!(
            base_state.last_klu_vec_idx() == snap_state.last_klu_vec_idx(),
            "KLineProcessor last_klu_vec_idx 不一致: base={:?} snapshot={:?}",
            base_state.last_klu_vec_idx(),
            snap_state.last_klu_vec_idx()
        );
        ensure!(
            base_state.prev_confirmed_klc_idx() == snap_state.prev_confirmed_klc_idx(),
            "KLineProcessor prev_confirmed_klc_idx 不一致: base={:?} snapshot={:?}",
            base_state.prev_confirmed_klc_idx(),
            snap_state.prev_confirmed_klc_idx()
        );
        Ok(())
    }

    fn ensure_bi_eq(idx: usize, lhs: &CBi, rhs: &CBi) -> Result<()> {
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
        ensure!(lhs.typ == rhs.typ, "bis[{}] typ 不一致", idx);
        ensure!(lhs.is_sure == rhs.is_sure, "bis[{}] is_sure 不一致", idx);
        ensure!(lhs.sure_end == rhs.sure_end, "bis[{}] sure_end 不一致", idx);
        ensure!(lhs.seg_idx == rhs.seg_idx, "bis[{}] seg_idx 不一致", idx);
        ensure!(
            lhs.parent_seg_idx == rhs.parent_seg_idx,
            "bis[{}] parent_seg_idx 不一致",
            idx
        );
        let left_bsp = extract_bsp_snapshot(&lhs.bsp);
        let right_bsp = extract_bsp_snapshot(&rhs.bsp);
        compare_bsp_snapshot("bis", idx, "bsp", &left_bsp, &right_bsp)?;
        ensure!(
            lhs.cached_end_klu_idx == rhs.cached_end_klu_idx,
            "bis[{}] cached_end_klu_idx 不一致",
            idx
        );
        ensure!(
            lhs.frozen_end_klu_idx == rhs.frozen_end_klu_idx,
            "bis[{}] frozen_end_klu_idx 不一致",
            idx
        );
        Ok(())
    }

    fn ensure_seg_eq<T>(label: &str, idx: usize, lhs: &CSeg<T>, rhs: &CSeg<T>) -> Result<()>
    where
        T: Element + ElementProvider,
    {
        ensure!(lhs.id == rhs.id, "{}[{}] id 不一致", label, idx);
        ensure!(
            lhs.start_element_id == rhs.start_element_id,
            "{}[{}] start 不一致",
            label,
            idx
        );
        ensure!(
            lhs.end_element_id == rhs.end_element_id,
            "{}[{}] end 不一致",
            label,
            idx
        );
        ensure!(
            lhs.is_sure == rhs.is_sure,
            "{}[{}] is_sure 不一致",
            label,
            idx
        );
        ensure!(lhs.dir == rhs.dir, "{}[{}] dir 不一致", label, idx);
        ensure!(
            lhs.element_list == rhs.element_list,
            "{}[{}] element_list 不一致",
            label,
            idx
        );
        ensure!(lhs.zs_lst == rhs.zs_lst, "{}[{}] zs_lst 不一致", label, idx);
        ensure!(
            lhs.seg_idx == rhs.seg_idx,
            "{}[{}] seg_idx 不一致",
            label,
            idx
        );
        ensure!(
            lhs.parent_seg_idx == rhs.parent_seg_idx,
            "{}[{}] parent_seg_idx 不一致",
            label,
            idx
        );
        ensure!(lhs.reason == rhs.reason, "{}[{}] reason 不一致", label, idx);
        ensure!(
            lhs.ele_inside_is_sure == rhs.ele_inside_is_sure,
            "{}[{}] ele_inside_is_sure 不一致",
            label,
            idx
        );
        ensure!(
            lhs.last_eigen_third_element_idx == rhs.last_eigen_third_element_idx,
            "{}[{}] last_eigen_third_element_idx 不一致",
            label,
            idx
        );
        ensure!(
            lhs.last_eigen_third_was_sure == rhs.last_eigen_third_was_sure,
            "{}[{}] last_eigen_third_was_sure 不一致",
            label,
            idx
        );
        let left_bsp = extract_bsp_snapshot(&lhs.bsp);
        let right_bsp = extract_bsp_snapshot(&rhs.bsp);
        compare_bsp_snapshot(label, idx, "bsp", &left_bsp, &right_bsp)?;
        ensure_eigen_fx_opt_eq(label, idx, lhs.eigen_fx.as_ref(), rhs.eigen_fx.as_ref())?;
        ensure_trend_line_opt_eq(
            label,
            idx,
            "support_trend_line",
            lhs.support_trend_line.as_ref(),
            rhs.support_trend_line.as_ref(),
        )?;
        ensure_trend_line_opt_eq(
            label,
            idx,
            "resistance_trend_line",
            lhs.resistance_trend_line.as_ref(),
            rhs.resistance_trend_line.as_ref(),
        )?;
        Ok(())
    }

    fn ensure_eigen_fx_opt_eq<T>(
        label: &str,
        idx: usize,
        lhs: Option<&CEigenFX<T>>,
        rhs: Option<&CEigenFX<T>>,
    ) -> Result<()>
    where
        T: Element + ElementProvider,
    {
        match (lhs, rhs) {
            (None, None) => Ok(()),
            (Some(left), Some(right)) => ensure_eigen_fx_eq(label, idx, left, right),
            _ => Err(anyhow!("{}[{}] eigen_fx 存在性不一致", label, idx)),
        }
    }

    fn ensure_eigen_fx_eq<T>(
        label: &str,
        idx: usize,
        lhs: &CEigenFX<T>,
        rhs: &CEigenFX<T>,
    ) -> Result<()>
    where
        T: Element + ElementProvider,
    {
        ensure!(lhs.dir == rhs.dir, "{}[{}] eigen_fx.dir 不一致", label, idx);
        ensure!(lhs.lst == rhs.lst, "{}[{}] eigen_fx.lst 不一致", label, idx);
        ensure!(
            lhs.exclude_included == rhs.exclude_included,
            "{}[{}] eigen_fx.exclude_included 不一致",
            label,
            idx
        );
        ensure!(
            lhs.kl_dir == rhs.kl_dir,
            "{}[{}] eigen_fx.kl_dir 不一致",
            label,
            idx
        );
        ensure!(
            lhs.last_evidence_bi == rhs.last_evidence_bi,
            "{}[{}] eigen_fx.last_evidence_bi 不一致",
            label,
            idx
        );
        ensure!(lhs.lv == rhs.lv, "{}[{}] eigen_fx.lv 不一致", label, idx);
        for (ele_idx, (left_ele, right_ele)) in lhs.ele.iter().zip(rhs.ele.iter()).enumerate() {
            match (left_ele, right_ele) {
                (None, None) => {}
                (Some(l), Some(r)) => ensure_eigen_eq(label, idx, ele_idx, l, r)?,
                _ => {
                    return Err(anyhow!(
                        "{}[{}] eigen_fx.ele[{}] 存在性不一致",
                        label,
                        idx,
                        ele_idx
                    ));
                }
            }
        }
        Ok(())
    }

    fn ensure_eigen_eq<T>(
        label: &str,
        idx: usize,
        ele_idx: usize,
        lhs: &CEigen<T>,
        rhs: &CEigen<T>,
    ) -> Result<()>
    where
        T: Element,
    {
        ensure!(
            lhs.time_begin == rhs.time_begin && lhs.time_end == rhs.time_end,
            "{}[{}] eigen[{}] time 不一致",
            label,
            idx,
            ele_idx
        );
        ensure!(
            float_eq(lhs.high, rhs.high) && float_eq(lhs.low, rhs.low),
            "{}[{}] eigen[{}] high/low 不一致",
            label,
            idx,
            ele_idx
        );
        ensure!(
            lhs.gap == rhs.gap && lhs.fx == rhs.fx && lhs.direction == rhs.direction,
            "{}[{}] eigen[{}] 状态不一致",
            label,
            idx,
            ele_idx
        );
        ensure!(
            lhs.start_index == rhs.start_index && lhs.end_index == rhs.end_index,
            "{}[{}] eigen[{}] index 不一致",
            label,
            idx,
            ele_idx
        );
        Ok(())
    }

    fn ensure_trend_line_opt_eq(
        label: &str,
        idx: usize,
        field: &str,
        lhs: Option<&CTrendLine>,
        rhs: Option<&CTrendLine>,
    ) -> Result<()> {
        match (lhs, rhs) {
            (None, None) => Ok(()),
            (Some(l), Some(r)) => ensure_trend_line_eq(label, idx, field, l, r),
            _ => Err(anyhow!("{}[{}].{} 存在性不一致", label, idx, field)),
        }
    }

    fn ensure_trend_line_eq(
        label: &str,
        idx: usize,
        field: &str,
        lhs: &CTrendLine,
        rhs: &CTrendLine,
    ) -> Result<()> {
        ensure!(
            lhs.side == rhs.side,
            "{}[{}].{} side 不一致",
            label,
            idx,
            field
        );
        match (&lhs.line, &rhs.line) {
            (None, None) => Ok(()),
            (Some(l), Some(r)) => {
                ensure_line_eq(label, idx, field, l, r)?;
                Ok(())
            }
            _ => Err(anyhow!("{}[{}].{} line 存在性不一致", label, idx, field)),
        }
    }

    fn ensure_line_eq(label: &str, idx: usize, field: &str, lhs: &Line, rhs: &Line) -> Result<()> {
        ensure!(
            lhs.p.x == rhs.p.x,
            "{}[{}].{} line.p.x 不一致",
            label,
            idx,
            field
        );
        ensure!(
            float_eq(lhs.p.y, rhs.p.y),
            "{}[{}].{} line.p.y 不一致: base={} snapshot={}",
            label,
            idx,
            field,
            lhs.p.y,
            rhs.p.y
        );
        ensure!(
            float_eq(lhs.slope, rhs.slope),
            "{}[{}].{} line.slope 不一致: base={} snapshot={}",
            label,
            idx,
            field,
            lhs.slope,
            rhs.slope
        );
        Ok(())
    }

    fn ensure_czs_eq<T>(label: &str, idx: usize, lhs: &CZS<T>, rhs: &CZS<T>) -> Result<()>
    where
        T: Element + ElementProvider,
    {
        ensure!(
            lhs.is_sure == rhs.is_sure,
            "{}[{}] is_sure 不一致",
            label,
            idx
        );
        ensure!(
            lhs.begin_klu_id == rhs.begin_klu_id
                && lhs.begin_element_id == rhs.begin_element_id
                && lhs.end_klu_id == rhs.end_klu_id
                && lhs.end_element_id == rhs.end_element_id,
            "{}[{}] 边界不一致",
            label,
            idx
        );
        ensure!(
            float_eq(lhs.low, rhs.low)
                && float_eq(lhs.high, rhs.high)
                && float_eq(lhs.mid, rhs.mid)
                && float_eq(lhs.peak_high, rhs.peak_high)
                && float_eq(lhs.peak_low, rhs.peak_low),
            "{}[{}] 价格区间不一致",
            label,
            idx
        );
        ensure!(
            lhs.bi_in_id == rhs.bi_in_id && lhs.bi_out_id == rhs.bi_out_id && lhs.dir == rhs.dir,
            "{}[{}] 关联笔信息不一致",
            label,
            idx
        );
        ensure!(
            lhs.element_list == rhs.element_list,
            "{}[{}] element_list 不一致",
            label,
            idx
        );
        ensure!(
            lhs.sub_zs_lst.len() == rhs.sub_zs_lst.len(),
            "{}[{}] sub_zs 数量不一致",
            label,
            idx
        );
        for (sub_idx, (l_sub, r_sub)) in
            lhs.sub_zs_lst.iter().zip(rhs.sub_zs_lst.iter()).enumerate()
        {
            ensure_czs_eq(&format!("{}[{}].sub", label, idx), sub_idx, l_sub, r_sub)?;
        }
        Ok(())
    }

    fn extract_bsp_snapshot<T>(
        bsp: &Option<std::rc::Rc<std::cell::RefCell<CBSPoint<T>>>>,
    ) -> Option<BspInfo>
    where
        T: Element,
    {
        bsp.as_ref().map(|handle| {
            let point = handle.borrow();
            BspInfo::from(&*point)
        })
    }

    fn compare_bsp_snapshot(
        label: &str,
        idx: usize,
        field: &str,
        lhs: &Option<BspInfo>,
        rhs: &Option<BspInfo>,
    ) -> Result<()> {
        match (lhs, rhs) {
            (None, None) => Ok(()),
            (Some(left), Some(right)) => {
                ensure!(
                    left.element == right.element,
                    "{}[{}].{} 元素不一致",
                    label,
                    idx,
                    field
                );
                ensure!(
                    left.klu_idx == right.klu_idx,
                    "{}[{}].{} klu_idx 不一致",
                    label,
                    idx,
                    field
                );
                ensure!(
                    left.is_buy == right.is_buy,
                    "{}[{}].{} is_buy 不一致",
                    label,
                    idx,
                    field
                );
                ensure!(
                    left.types == right.types,
                    "{}[{}].{} types 不一致",
                    label,
                    idx,
                    field
                );
                ensure!(
                    left.relate_bsp1_element == right.relate_bsp1_element,
                    "{}[{}].{} relate_bsp1_element 不一致",
                    label,
                    idx,
                    field
                );
                ensure!(
                    left.is_segbsp == right.is_segbsp,
                    "{}[{}].{} is_segbsp 不一致",
                    label,
                    idx,
                    field
                );
                ensure!(
                    left.is_target == right.is_target,
                    "{}[{}].{} is_target 不一致",
                    label,
                    idx,
                    field
                );
                ensure_features_eq(label, idx, &left.features, &right.features)
            }
            _ => Err(anyhow!("{}[{}].{} 存在性不一致", label, idx, field)),
        }
    }

    fn ensure_features_eq(
        label: &str,
        idx: usize,
        lhs: &chan_core::domain::Features,
        rhs: &chan_core::domain::Features,
    ) -> Result<()> {
        if lhs == rhs {
            return Ok(());
        }
        let lhs_map = lhs.to_hash_map();
        let rhs_map = rhs.to_hash_map();
        ensure_feature_maps_eq(label, idx, &lhs_map, &rhs_map)
    }

    fn ensure_feature_maps_eq(
        label: &str,
        idx: usize,
        lhs: &HashMap<String, f64>,
        rhs: &HashMap<String, f64>,
    ) -> Result<()> {
        ensure!(
            lhs.len() == rhs.len(),
            "{} @{} 特征数量不一致: {} vs {}",
            label,
            idx,
            lhs.len(),
            rhs.len()
        );
        for (key, l_val) in lhs {
            let Some(r_val) = rhs.get(key) else {
                return Err(anyhow!("{} @{} 缺少特征键 {}", label, idx, key));
            };
            ensure!(
                float_eq(*l_val, *r_val),
                "{} @{} 特征 {} 不一致: {} vs {}",
                label,
                idx,
                key,
                l_val,
                r_val
            );
        }
        Ok(())
    }

    fn ensure_metric_models_eq(
        lhs: Option<&MetricModelList>,
        rhs: Option<&MetricModelList>,
    ) -> Result<()> {
        match (lhs, rhs) {
            (None, None) => Ok(()),
            (Some(left), Some(right)) => {
                ensure!(
                    left.models.len() == right.models.len(),
                    "metric_models 长度不一致: {} vs {}",
                    left.models.len(),
                    right.models.len()
                );
                for (idx, (l_model, r_model)) in
                    left.models.iter().zip(right.models.iter()).enumerate()
                {
                    ensure!(
                        std::mem::discriminant::<MetricModelEnum>(l_model)
                            == std::mem::discriminant::<MetricModelEnum>(r_model),
                        "metric_models[{}] 类型不一致: {:?} vs {:?}",
                        idx,
                        l_model.get_type(),
                        r_model.get_type()
                    );
                    match (l_model, r_model) {
                        (MetricModelEnum::Macd(l), MetricModelEnum::Macd(r)) => {
                            ensure_macd_eq(idx, l, r)?
                        }
                        (MetricModelEnum::Boll(l), MetricModelEnum::Boll(r)) => {
                            ensure_boll_eq(idx, l, r)?
                        }
                        (MetricModelEnum::TrendModel(l), MetricModelEnum::TrendModel(r)) => {
                            ensure_trend_eq(idx, l, r)?
                        }
                        (MetricModelEnum::Rsi(l), MetricModelEnum::Rsi(r)) => {
                            ensure_rsi_eq(idx, l, r)?
                        }
                        (MetricModelEnum::Kdj(l), MetricModelEnum::Kdj(r)) => {
                            ensure_kdj_eq(idx, l, r)?
                        }
                        _ => unreachable!("已校验类型，但遇到未覆盖的指标对"),
                    }
                }
                Ok(())
            }
            _ => Err(anyhow!("metric_models 存在性不一致")),
        }
    }

    fn ensure_macd_eq(idx: usize, lhs: &CMACD, rhs: &CMACD) -> Result<()> {
        let (lf, ls, lsig) = lhs.periods();
        let (rf, rs, rsig) = rhs.periods();
        ensure!(
            lf == rf && ls == rs && lsig == rsig,
            "metric_models[{}].MACD 周期不一致: ({},{},{}) vs ({},{},{})",
            idx,
            lf,
            ls,
            lsig,
            rf,
            rs,
            rsig
        );
        ensure!(
            lhs.len() == rhs.len(),
            "metric_models[{}].MACD 长度不一致: {} vs {}",
            idx,
            lhs.len(),
            rhs.len()
        );
        if lhs.items() == rhs.items() {
            return Ok(());
        }
        for (i, (l, r)) in lhs.items().iter().zip(rhs.items().iter()).enumerate() {
            ensure!(
                float_eq(l.fast_ema, r.fast_ema)
                    && float_eq(l.slow_ema, r.slow_ema)
                    && float_eq(l.dif, r.dif)
                    && float_eq(l.dea, r.dea)
                    && float_eq(l.macd, r.macd),
                "metric_models[{}].MACD[{}] 数值不一致",
                idx,
                i
            );
        }
        Ok(())
    }

    fn ensure_boll_eq(idx: usize, lhs: &BollModel, rhs: &BollModel) -> Result<()> {
        ensure!(
            lhs.window() == rhs.window(),
            "metric_models[{}].BOLL window 不一致: {} vs {}",
            idx,
            lhs.window(),
            rhs.window()
        );
        ensure!(
            lhs.values().len() == rhs.values().len(),
            "metric_models[{}].BOLL 缓存长度不一致: {} vs {}",
            idx,
            lhs.values().len(),
            rhs.values().len()
        );
        if lhs.values() == rhs.values() {
            return Ok(());
        }
        for (i, (l, r)) in lhs.values().iter().zip(rhs.values().iter()).enumerate() {
            ensure!(
                float_eq(*l, *r),
                "metric_models[{}].BOLL 值不一致 @{}: {} vs {}",
                idx,
                i,
                l,
                r
            );
        }
        Ok(())
    }

    fn ensure_trend_eq(idx: usize, lhs: &CTrendModel, rhs: &CTrendModel) -> Result<()> {
        ensure!(
            lhs.trend_type == rhs.trend_type,
            "metric_models[{}].Trend 类型不一致: {:?} vs {:?}",
            idx,
            lhs.trend_type,
            rhs.trend_type
        );
        ensure!(
            lhs.t == rhs.t,
            "metric_models[{}].Trend 窗口不一致: {} vs {}",
            idx,
            lhs.t,
            rhs.t
        );
        ensure!(
            lhs.arr.len() == rhs.arr.len(),
            "metric_models[{}].Trend 缓存长度不一致: {} vs {}",
            idx,
            lhs.arr.len(),
            rhs.arr.len()
        );
        if lhs.arr == rhs.arr {
            return Ok(());
        }
        for (i, (l, r)) in lhs.arr.iter().zip(rhs.arr.iter()).enumerate() {
            ensure!(
                float_eq(*l, *r),
                "metric_models[{}].Trend 值不一致 @{}: {} vs {}",
                idx,
                i,
                l,
                r
            );
        }
        Ok(())
    }

    fn ensure_rsi_eq(idx: usize, lhs: &RSI, rhs: &RSI) -> Result<()> {
        ensure!(
            lhs.period == rhs.period,
            "metric_models[{}].RSI 周期不一致: {} vs {}",
            idx,
            lhs.period,
            rhs.period
        );
        ensure!(
            lhs.close_arr.len() == rhs.close_arr.len(),
            "metric_models[{}].RSI close_len 不一致: {} vs {}",
            idx,
            lhs.close_arr.len(),
            rhs.close_arr.len()
        );
        ensure!(
            lhs.diff.len() == rhs.diff.len(),
            "metric_models[{}].RSI diff_len 不一致: {} vs {}",
            idx,
            lhs.diff.len(),
            rhs.diff.len()
        );
        ensure!(
            lhs.up.len() == rhs.up.len(),
            "metric_models[{}].RSI up_len 不一致: {} vs {}",
            idx,
            lhs.up.len(),
            rhs.up.len()
        );
        ensure!(
            lhs.down.len() == rhs.down.len(),
            "metric_models[{}].RSI down_len 不一致: {} vs {}",
            idx,
            lhs.down.len(),
            rhs.down.len()
        );
        if lhs.close_arr == rhs.close_arr
            && lhs.diff == rhs.diff
            && lhs.up == rhs.up
            && lhs.down == rhs.down
        {
            return Ok(());
        }
        for (i, (l, r)) in lhs.close_arr.iter().zip(rhs.close_arr.iter()).enumerate() {
            ensure!(
                float_eq(*l, *r),
                "metric_models[{}].RSI close 不一致 @{}: {} vs {}",
                idx,
                i,
                l,
                r
            );
        }
        for (i, (l, r)) in lhs.diff.iter().zip(rhs.diff.iter()).enumerate() {
            ensure!(
                float_eq(*l, *r),
                "metric_models[{}].RSI diff 不一致 @{}: {} vs {}",
                idx,
                i,
                l,
                r
            );
        }
        for (i, (l, r)) in lhs.up.iter().zip(rhs.up.iter()).enumerate() {
            ensure!(
                float_eq(*l, *r),
                "metric_models[{}].RSI up 不一致 @{}: {} vs {}",
                idx,
                i,
                l,
                r
            );
        }
        for (i, (l, r)) in lhs.down.iter().zip(rhs.down.iter()).enumerate() {
            ensure!(
                float_eq(*l, *r),
                "metric_models[{}].RSI down 不一致 @{}: {} vs {}",
                idx,
                i,
                l,
                r
            );
        }
        Ok(())
    }

    fn ensure_kdj_eq(idx: usize, lhs: &KDJ, rhs: &KDJ) -> Result<()> {
        ensure!(
            lhs.period() == rhs.period(),
            "metric_models[{}].KDJ 周期不一致: {} vs {}",
            idx,
            lhs.period(),
            rhs.period()
        );
        ensure!(
            lhs.len() == rhs.len(),
            "metric_models[{}].KDJ 长度不一致: {} vs {}",
            idx,
            lhs.len(),
            rhs.len()
        );

        for (i, (l, r)) in lhs.points_iter().zip(rhs.points_iter()).enumerate() {
            ensure!(
                float_eq(l.0, r.0) && float_eq(l.1, r.1),
                "metric_models[{}].KDJ 点序列不一致 @{}: ({}, {}) vs ({}, {})",
                idx,
                i,
                l.0,
                l.1,
                r.0,
                r.1
            );
        }

        ensure!(
            float_eq(lhs.pre_kdj.k, rhs.pre_kdj.k)
                && float_eq(lhs.pre_kdj.d, rhs.pre_kdj.d)
                && float_eq(lhs.pre_kdj.j, rhs.pre_kdj.j),
            "metric_models[{}].KDJ pre_kdj 不一致: ({},{},{}) vs ({},{},{})",
            idx,
            lhs.pre_kdj.k,
            lhs.pre_kdj.d,
            lhs.pre_kdj.j,
            rhs.pre_kdj.k,
            rhs.pre_kdj.d,
            rhs.pre_kdj.j
        );
        Ok(())
    }

    fn float_eq(lhs: f64, rhs: f64) -> bool {
        (lhs - rhs).abs() <= 1e-9
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use chrono::{TimeZone, Utc};
        use std::io::Write;
        use tempfile::tempdir;

        fn write_sample_csv(path: &std::path::Path) {
            let mut file = std::fs::File::create(path).expect("create sample csv");
            writeln!(file, "time,open,high,low,close,volume").unwrap();
            let start = Utc.with_ymd_and_hms(2024, 1, 1, 0, 0, 0).unwrap();
            for i in 0..6 {
                let dt = start + chrono::Duration::minutes(i);
                let base = 100.0 + i as f64;
                writeln!(
                    file,
                    "{}, {:.2}, {:.2}, {:.2}, {:.2}, {:.2}",
                    dt.format("%Y-%m-%d %H:%M:%S"),
                    base,
                    base + 1.0,
                    base - 1.0,
                    base + 0.5,
                    10.0
                )
                .unwrap();
            }
        }

        #[test]
        fn runner_executes_with_minimal_data() {
            let tmp = tempdir().expect("tempdir");
            let csv_path = tmp.path().join("bars.csv");
            write_sample_csv(&csv_path);

            let args = Args {
                input: csv_path,
                config: std::path::PathBuf::from("../test_data/chan_config.yaml"),
                freqs: "1m,5m".to_string(),
                limit: 0,
                compare: CompareMode::All,
                auto_snapshot: true,
                progress: false,
            };

            execute(args).expect("runner should succeed on minimal dataset");
        }

        #[test]
        fn runner_fails_on_missing_input() {
            let args = Args {
                input: std::path::PathBuf::from("non-existent.csv"),
                config: std::path::PathBuf::from("../test_data/chan_config.yaml"),
                freqs: "1m".to_string(),
                limit: 10,
                compare: CompareMode::Metric,
                auto_snapshot: true,
                progress: false,
            };

            let err = execute(args).expect_err("should error on missing file");
            assert!(
                err.to_string().contains("不存在"),
                "unexpected error message: {err}"
            );
        }
    }
}

fn main() {
    if let Err(err) = snapshot_runner::run() {
        eprintln!("multi_chan_snapshot_runner failed: {err:#}");
        std::process::exit(1);
    }
}
