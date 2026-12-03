// 回归测试：真实数据多快照管线对齐
use ::chan_core as chan_core_public;
use anyhow::{Result, anyhow, ensure};

#[allow(unused_imports)]
mod chan_core {
    pub use super::chan_core_public::common;
    pub use super::chan_core_public::common::*;
    pub use super::chan_core_public::config;
    pub use super::chan_core_public::config::*;
    pub use super::chan_core_public::domain;
    pub use super::chan_core_public::domain::*;
    pub use super::chan_core_public::engine::ChanEngine;
    pub use super::chan_core_public::internal::engine::*;
    pub use super::chan_core_public::internal::persist::*;
    pub use super::chan_core_public::internal::pipeline;
    pub use super::chan_core_public::internal::pipeline::bar_generator;
    pub use super::chan_core_public::internal::pipeline::bar_generator::BarData;
    pub use super::chan_core_public::internal::pipeline::*;
    pub use super::chan_core_public::multi_chan::*;
    pub use super::chan_core_public::prelude;
}

use chan_core::bar_generator::BarData;
use chan_core::common::resolve_runtime_path;
use chan_core::{CFreq, CMultiChan, ChanConfig, ChanEngine, MetricModelEnum};
use csv::ReaderBuilder;
use std::collections::HashMap;

/// 买卖点条目签名（用于对比）
type BspEntry = (
    usize,
    usize,
    bool,
    Vec<chan_core::BSPointType>,
    Option<usize>,
);

const SAMPLE_PATH: &str = "../test_data/klu_1m.csv";
const SAMPLE_LIMIT: usize = 0; // 0 = load entire CSV for exhaustive regression

/// 构造用户正式回归里使用的指标配置，专门覆盖 Trend/Mean 快照恢复。
fn build_formal_metric_config() -> ChanConfig {
    let mut config = ChanConfig::default();
    config.global_config.trigger_step = true;
    config.global_config.kl_data_check = false;
    config.global_config.max_kl_misalign_cnt = 2;
    config.global_config.max_kl_inconsistent_cnt = 5;
    config.global_config.auto_skip_illegal_sub_lv = false;
    config.global_config.print_warning = false;
    config.global_config.print_err_time = false;
    config.global_config.mean_metrics = vec![5, 10, 20, 60];
    config.global_config.trend_metrics = vec![5, 10, 20, 60];
    config
}

#[test]
fn real_data_formal_metric_snapshot_parity_up_to_first_5m_boundary() -> Result<()> {
    let freqs = vec![
        CFreq::parse("1m")?,
        CFreq::parse("5m")?,
        CFreq::parse("30m")?,
        CFreq::parse("4h")?,
    ];
    let base_freq = freqs[0];

    let mut configs = HashMap::new();
    let config = build_formal_metric_config();
    for freq in &freqs {
        configs.insert(*freq, config.clone());
    }

    let mut baseline = CMultiChan::new(freqs.clone(), configs.clone(), Some(base_freq))?;
    baseline.set_auto_snapshot_enabled(false);

    let mut snapshot = CMultiChan::new(freqs.clone(), configs, Some(base_freq))?;
    snapshot.set_auto_snapshot_enabled(true);

    // 00:00 -> 13:19 足够覆盖此前 runner 首次报错的 2024-10-01 12:35 5m 边界。
    let bars = load_bars(SAMPLE_PATH, 800)?;
    let mut committed_klus: HashMap<CFreq, usize> = freqs.iter().map(|f| (*f, 0)).collect();

    for bar in &bars {
        baseline.push_bar(bar)?;
        snapshot.push_bar(bar)?;
        compare_engine_for_freq(&baseline, &snapshot, &base_freq)?;

        for freq in freqs.iter().filter(|freq| **freq != base_freq) {
            let baseline_engine = baseline
                .get_engine_by_freq(freq)
                .ok_or_else(|| anyhow!(format!("baseline missing freq {freq}")))?;
            let current_len = baseline_engine.context().klus.len();
            let entry = committed_klus.entry(*freq).or_insert(0);
            if current_len > *entry {
                compare_engine_for_freq(&baseline, &snapshot, freq)?;
                *entry = current_len;
            }
        }
    }

    snapshot.rollback_uncommitted();
    for freq in &freqs {
        compare_engine_for_freq(&baseline, &snapshot, freq)?;
    }

    Ok(())
}

#[test]
#[ignore = "Real-data bar-by-bar parity run is very slow; enable via cargo test --test multi_snapshot_real_data -- --ignored when needed"]
fn real_data_multi_period_snapshot_parity() -> Result<()> {
    let freqs = vec![
        CFreq::parse("1m")?,
        CFreq::parse("5m")?,
        CFreq::parse("30m")?,
        CFreq::parse("4h")?,
    ];
    let base_freq = freqs
        .iter()
        .min_by_key(|freq| freq.to_seconds())
        .copied()
        .ok_or_else(|| anyhow!("freq list must not be empty"))?;

    let mut configs = HashMap::new();
    for freq in &freqs {
        configs.insert(*freq, ChanConfig::default());
    }

    let mut baseline = CMultiChan::new(freqs.clone(), configs.clone(), Some(base_freq))?;
    baseline.set_auto_snapshot_enabled(false);

    let mut snapshot = CMultiChan::new(freqs.clone(), configs, Some(base_freq))?;
    snapshot.set_auto_snapshot_enabled(true);

    let bars = load_bars(SAMPLE_PATH, SAMPLE_LIMIT)?;

    const PROGRESS_STEP: usize = 5_000;
    let mut committed_klus: HashMap<CFreq, usize> = freqs.iter().map(|f| (*f, 0)).collect();
    for (idx, bar) in bars.iter().enumerate() {
        baseline.push_bar(bar)?;
        snapshot.push_bar(bar)?;
        compare_engine_for_freq(&baseline, &snapshot, &base_freq)?;

        for freq in freqs.iter().filter(|freq| **freq != base_freq) {
            let baseline_engine = baseline
                .get_engine_by_freq(freq)
                .ok_or_else(|| anyhow!(format!("baseline missing freq {freq}")))?;
            let current_len = baseline_engine.context().klus.len();
            let entry = committed_klus.entry(*freq).or_insert(0);
            if current_len > *entry {
                compare_engine_for_freq(&baseline, &snapshot, freq)?;
                *entry = current_len;
            }
        }

        if idx % PROGRESS_STEP == 0 {
            // 保持静默，避免长跑测试刷屏
        }
    }

    // 数据流结束时回到最后一次确认态，消除未完成父级窗口的尾部残留
    snapshot.rollback_uncommitted();

    for freq in &freqs {
        compare_engine_for_freq(&baseline, &snapshot, freq)?;
        if *freq != base_freq {
            if let Some(engine) = baseline.get_engine_by_freq(freq) {
                committed_klus.insert(*freq, engine.context().klus.len());
            }
        }
    }

    Ok(())
}

/// 从 CSV 加载 bar 数据
fn load_bars(path: &str, limit: usize) -> Result<Vec<BarData>> {
    let resolved_path = resolve_runtime_path(path);
    let mut reader = ReaderBuilder::new()
        .has_headers(true)
        .from_path(&resolved_path)?;
    let mut bars = Vec::new();

    for (idx, record) in reader.records().enumerate() {
        if limit > 0 && idx >= limit {
            break;
        }
        let record = record?;
        let ts = record
            .get(0)
            .ok_or_else(|| anyhow!("missing timestamp column"))?;
        let dt = chrono::NaiveDateTime::parse_from_str(ts, "%Y-%m-%d %H:%M:%S")?.and_utc();
        let open: f64 = record
            .get(1)
            .ok_or_else(|| anyhow!("missing open"))?
            .parse()?;
        let high: f64 = record
            .get(2)
            .ok_or_else(|| anyhow!("missing high"))?
            .parse()?;
        let low: f64 = record
            .get(3)
            .ok_or_else(|| anyhow!("missing low"))?
            .parse()?;
        let close: f64 = record
            .get(4)
            .ok_or_else(|| anyhow!("missing close"))?
            .parse()?;
        let volume: f64 = record.get(5).unwrap_or("0").parse().unwrap_or(0.0);

        bars.push(BarData::new(dt, open, high, low, close, volume));
    }

    Ok(bars)
}

/// 对比指定周期的引擎输出
fn compare_engine_for_freq(
    baseline: &CMultiChan,
    snapshot: &CMultiChan,
    freq: &CFreq,
) -> Result<()> {
    ensure_freqs_equal(baseline, snapshot)?;

    let left = baseline
        .get_engine_by_freq(freq)
        .ok_or_else(|| anyhow!(format!("baseline missing freq {freq}")))?;
    let right = snapshot
        .get_engine_by_freq(freq)
        .ok_or_else(|| anyhow!(format!("snapshot missing freq {freq}")))?;

    compare_contexts(left, right)?;
    ensure!(
        collect_stored_bsp_entries(&left.context().bbs_point_list, left.context())
            == collect_stored_bsp_entries(&right.context().bbs_point_list, right.context()),
        "笔级买卖点不一致(freq={freq})"
    );
    ensure!(
        collect_stored_bsp_entries(&left.context().sbs_point_list, left.context())
            == collect_stored_bsp_entries(&right.context().sbs_point_list, right.context()),
        "线段级买卖点不一致(freq={freq})"
    );
    ensure!(
        metric_signature(left.context()) == metric_signature(right.context()),
        "指标模型不一致(freq={freq})"
    );

    Ok(())
}

/// 校验多周期列表一致
fn ensure_freqs_equal(baseline: &CMultiChan, snapshot: &CMultiChan) -> Result<()> {
    ensure!(
        baseline.get_freqs() == snapshot.get_freqs(),
        "frequency set mismatch"
    );
    Ok(())
}

/// 对比上下文核心结构
fn compare_contexts(left: &ChanEngine, right: &ChanEngine) -> Result<()> {
    let ctx_l = left.context();
    let ctx_r = right.context();

    compare_klus(ctx_l, ctx_r)?;
    compare_klcs(ctx_l, ctx_r)?;
    compare_bis(ctx_l, ctx_r)?;
    compare_segs(ctx_l, ctx_r)?;
    compare_segsegs(ctx_l, ctx_r)?;

    ensure!(ctx_l.bzs.len() == ctx_r.bzs.len(), "BZS count mismatch");
    for (lhs, rhs) in ctx_l.bzs.iter().zip(ctx_r.bzs.iter()) {
        ensure!(lhs.is_sure == rhs.is_sure, "BZS is_sure mismatch");
        ensure!(
            lhs.begin_element_id == rhs.begin_element_id,
            "BZS begin mismatch"
        );
        ensure!(lhs.end_element_id == rhs.end_element_id, "BZS end mismatch");
        ensure!(
            lhs.element_list == rhs.element_list,
            "BZS elements mismatch"
        );
    }

    ensure!(ctx_l.szs.len() == ctx_r.szs.len(), "SZS count mismatch");
    for (lhs, rhs) in ctx_l.szs.iter().zip(ctx_r.szs.iter()) {
        ensure!(lhs.is_sure == rhs.is_sure, "SZS is_sure mismatch");
        ensure!(
            lhs.begin_element_id == rhs.begin_element_id,
            "SZS begin mismatch"
        );
        ensure!(lhs.end_element_id == rhs.end_element_id, "SZS end mismatch");
        ensure!(
            lhs.element_list == rhs.element_list,
            "SZS elements mismatch"
        );
    }

    Ok(())
}

/// 对比基础 K 线序列
fn compare_klus(
    ctx_l: &chan_core::AnalysisContext,
    ctx_r: &chan_core::AnalysisContext,
) -> Result<()> {
    ensure!(ctx_l.klus.len() == ctx_r.klus.len(), "KLU count mismatch");
    for (lhs, rhs) in ctx_l.klus.iter().zip(ctx_r.klus.iter()) {
        ensure!(lhs.idx == rhs.idx, "KLU idx mismatch");
        ensure!(lhs.time == rhs.time, "KLU time mismatch");
        ensure!((lhs.open - rhs.open).abs() < 1e-9, "KLU open mismatch");
        ensure!((lhs.high - rhs.high).abs() < 1e-9, "KLU high mismatch");
        ensure!((lhs.low - rhs.low).abs() < 1e-9, "KLU low mismatch");
        ensure!((lhs.close - rhs.close).abs() < 1e-9, "KLU close mismatch");
    }
    Ok(())
}

fn compare_klcs(
    ctx_l: &chan_core::AnalysisContext,
    ctx_r: &chan_core::AnalysisContext,
) -> Result<()> {
    ensure!(ctx_l.klcs.len() == ctx_r.klcs.len(), "KLC count mismatch");
    for (lhs, rhs) in ctx_l.klcs.iter().zip(ctx_r.klcs.iter()) {
        ensure!(lhs.idx == rhs.idx, "KLC idx mismatch");
        ensure!(lhs.klu_start_idx == rhs.klu_start_idx, "KLC start mismatch");
        ensure!(lhs.klu_end_idx == rhs.klu_end_idx, "KLC end mismatch");
        ensure!(lhs.direction == rhs.direction, "KLC dir mismatch");
        ensure!(lhs.fx_type == rhs.fx_type, "KLC fx mismatch");
    }
    Ok(())
}

fn compare_bis(
    ctx_l: &chan_core::AnalysisContext,
    ctx_r: &chan_core::AnalysisContext,
) -> Result<()> {
    ensure!(ctx_l.bis.len() == ctx_r.bis.len(), "Bi count mismatch");
    for (lhs, rhs) in ctx_l.bis.iter().zip(ctx_r.bis.iter()) {
        ensure!(lhs.idx == rhs.idx, "Bi idx mismatch");
        ensure!(lhs.begin_klc_idx == rhs.begin_klc_idx, "Bi begin mismatch");
        ensure!(lhs.end_klc_idx == rhs.end_klc_idx, "Bi end mismatch");
        ensure!(lhs.direction == rhs.direction, "Bi dir mismatch");
        ensure!(lhs.is_sure == rhs.is_sure, "Bi is_sure mismatch");
    }
    Ok(())
}

fn compare_segs(
    ctx_l: &chan_core::AnalysisContext,
    ctx_r: &chan_core::AnalysisContext,
) -> Result<()> {
    ensure!(ctx_l.segs.len() == ctx_r.segs.len(), "Seg count mismatch");
    for (lhs, rhs) in ctx_l.segs.iter().zip(ctx_r.segs.iter()) {
        ensure!(lhs.id == rhs.id, "Seg id mismatch");
        ensure!(
            lhs.start_element_id == rhs.start_element_id,
            "Seg start mismatch"
        );
        ensure!(lhs.end_element_id == rhs.end_element_id, "Seg end mismatch");
        ensure!(lhs.is_sure == rhs.is_sure, "Seg is_sure mismatch");
        ensure!(
            lhs.element_list == rhs.element_list,
            "Seg elements mismatch"
        );
        ensure!(lhs.zs_lst == rhs.zs_lst, "Seg zs list mismatch");
    }
    Ok(())
}

fn compare_segsegs(
    ctx_l: &chan_core::AnalysisContext,
    ctx_r: &chan_core::AnalysisContext,
) -> Result<()> {
    ensure!(
        ctx_l.segs_seg.len() == ctx_r.segs_seg.len(),
        "SegSeg count mismatch"
    );
    for (lhs, rhs) in ctx_l.segs_seg.iter().zip(ctx_r.segs_seg.iter()) {
        ensure!(lhs.id == rhs.id, "SegSeg id mismatch");
        ensure!(
            lhs.element_list == rhs.element_list,
            "SegSeg elements mismatch"
        );
        ensure!(lhs.zs_lst == rhs.zs_lst, "SegSeg zs list mismatch");
        ensure!(lhs.is_sure == rhs.is_sure, "SegSeg is_sure mismatch");
    }
    Ok(())
}

fn collect_stored_bsp_entries<T>(
    list: &chan_core::pipeline::CBSPointList<T>,
    ctx: &chan_core::AnalysisContext,
) -> Vec<BspEntry>
where
    T: chan_core::Element
        + chan_core::ElementProvider
        + chan_core::SegProvider
        + chan_core::ZSProvider
        + std::fmt::Debug,
{
    let mut entries: Vec<_> = list
        .iter_stored_infos(ctx)
        .map(|info| {
            (
                info.element,
                info.klu_idx,
                info.is_buy,
                info.types.to_vec(),
                info.relate_bsp1_element,
            )
        })
        .collect();
    entries.sort_by_key(|entry| entry.0);
    entries
}

fn metric_signature(ctx: &chan_core::AnalysisContext) -> Option<Vec<String>> {
    ctx.metric_models.as_ref().map(|models| {
        let mut signature: Vec<String> = models
            .models
            .iter()
            .map(|model| match model {
                MetricModelEnum::Macd(macd) => {
                    format!("MACD:{:.6?}", macd.items())
                }
                MetricModelEnum::Boll(boll) => {
                    format!("BOLL:{}:{:.6?}", boll.window(), boll.values())
                }
                MetricModelEnum::TrendModel(trend) => {
                    format!("TREND:{:?}:{:.6?}", trend.trend_type, trend.arr)
                }
                MetricModelEnum::Rsi(rsi) => {
                    format!("RSI:{:.6?}", rsi.close_arr)
                }
                MetricModelEnum::Kdj(kdj) => {
                    format!("KDJ:{}:{:.6?}", kdj.period(), kdj.points())
                }
            })
            .collect();
        signature.sort();
        signature
    })
}
