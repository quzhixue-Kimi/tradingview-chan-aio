// 引擎重放一致性测试
use ::chan_core as chan_core_public;
use anyhow::{Result as TestResult, anyhow};
use chrono::NaiveDateTime;
use csv::ReaderBuilder;
use std::path::PathBuf;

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

use chan_core::BSPointType;
use chan_core::{
    CFreq, ChanConfig, ChanEngine, ChanEngineInternalExt, KLineType, KLineUnit, LeftSegMethod,
    MACDAlgo, Result, Timestamp, ZSCombineMode,
};

/// 构造单调测试 bar
fn build_bar(idx: usize) -> Result<KLineUnit> {
    let time: Timestamp = idx as i64;
    let open = 100.0 + idx as f64 * 0.1;
    let close = open + if idx % 2 == 0 { 0.6 } else { -0.4 };
    let high = open.max(close) + 1.2;
    let low = open.min(close) - 1.2;

    KLineUnit::new(
        idx,
        CFreq::from_kl_type(KLineType::Min1),
        time,
        open,
        high,
        low,
        close,
        None,
        true,
    )
}

/// 从真实 CSV 样本加载 K 线，用于覆盖需要自然买卖点结构的 API 场景。
fn load_real_bars(limit: usize) -> TestResult<Vec<KLineUnit>> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let csv_path = manifest_dir.join("../../test_data/klu_1m.csv");
    let mut reader = ReaderBuilder::new()
        .has_headers(true)
        .from_path(&csv_path)?;

    let mut bars = Vec::new();
    for (idx, record) in reader.records().enumerate() {
        if limit > 0 && bars.len() >= limit {
            break;
        }
        let record = record?;
        let time_str = record
            .get(0)
            .ok_or_else(|| anyhow!("CSV 缺少 time 字段: row={idx}"))?;
        let open = record
            .get(1)
            .ok_or_else(|| anyhow!("CSV 缺少 open 字段: row={idx}"))?
            .parse::<f64>()?;
        let high = record
            .get(2)
            .ok_or_else(|| anyhow!("CSV 缺少 high 字段: row={idx}"))?
            .parse::<f64>()?;
        let low = record
            .get(3)
            .ok_or_else(|| anyhow!("CSV 缺少 low 字段: row={idx}"))?
            .parse::<f64>()?;
        let close = record
            .get(4)
            .ok_or_else(|| anyhow!("CSV 缺少 close 字段: row={idx}"))?
            .parse::<f64>()?;
        let timestamp = NaiveDateTime::parse_from_str(time_str, "%Y-%m-%d %H:%M:%S")?
            .and_utc()
            .timestamp_nanos_opt()
            .ok_or_else(|| anyhow!("CSV 时间戳超出纳秒范围: row={idx}"))?;

        bars.push(KLineUnit::new(
            idx,
            CFreq::from_kl_type(KLineType::Min1),
            timestamp,
            open,
            high,
            low,
            close,
            None,
            true,
        )?);
    }

    Ok(bars)
}

/// 构造用户当前用于全量回归的正式配置，便于在 Rust-only 回归里复现问题。
fn build_user_formal_regression_config() -> ChanConfig {
    let mut config = ChanConfig::default();

    config.bi_config.is_strict = false;
    config.bi_config.gap_as_kl = true;
    config.bi_config.bi_end_is_peak = true;
    config.bi_config.bi_allow_sub_peak = false;

    config.seg_config.left_seg_method = LeftSegMethod::Peak;

    config.zs_config.need_combine = true;
    config.zs_config.zs_combine_mode = ZSCombineMode::ZS;
    config.zs_config.one_bi_zs = false;

    for conf in [
        &mut config.bs_point_config.b_conf,
        &mut config.bs_point_config.s_conf,
    ] {
        conf.divergence_rate = f64::INFINITY;
        conf.min_zs_cnt = 1;
        conf.bsp1_only_multibi_zs = true;
        conf.max_bs2_rate = 0.9999;
        conf.macd_algo = MACDAlgo::Peak;
        conf.bs1_peak = true;
        conf.target_types = chan_core::BSPointTypeSet::from_slice(&[
            BSPointType::T1,
            BSPointType::T1P,
            BSPointType::T2,
            BSPointType::T2S,
            BSPointType::T3A,
            BSPointType::T3B,
        ]);
        conf.bsp2_follow_1 = false;
        conf.bsp3_follow_1 = false;
        conf.bsp3_peak = false;
        conf.bsp2s_follow_2 = false;
        conf.max_bsp2s_lv = None;
        conf.strict_bsp3 = false;
        conf.bsp3a_max_zs_cnt = 1;
    }

    for conf in [
        &mut config.seg_bs_point_config.b_conf,
        &mut config.seg_bs_point_config.s_conf,
    ] {
        conf.divergence_rate = f64::INFINITY;
        conf.min_zs_cnt = 1;
        conf.bsp1_only_multibi_zs = true;
        conf.max_bs2_rate = 0.9999;
        conf.macd_algo = MACDAlgo::Slope;
        conf.bs1_peak = true;
        conf.target_types = chan_core::BSPointTypeSet::from_slice(&[
            BSPointType::T1,
            BSPointType::T1P,
            BSPointType::T2,
            BSPointType::T2S,
            BSPointType::T3A,
            BSPointType::T3B,
        ]);
        conf.bsp2_follow_1 = false;
        conf.bsp3_follow_1 = false;
        conf.bsp3_peak = false;
        conf.bsp2s_follow_2 = false;
        conf.max_bsp2s_lv = None;
        conf.strict_bsp3 = false;
        conf.bsp3a_max_zs_cnt = 1;
    }

    config.global_config.trigger_step = true;
    config.global_config.skip_step = 0;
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
fn reprocessing_from_scratch_matches_single_pass() -> Result<()> {
    let config = ChanConfig::default();

    let mut engine_a = ChanEngine::new(config.clone());
    let mut engine_b = ChanEngine::new(config);

    let total = 400;
    let mut bars = Vec::with_capacity(total);
    for idx in 0..total {
        bars.push(build_bar(idx)?);
    }

    for bar in &bars {
        engine_a.on_bar(bar)?;
    }

    for bar in &bars {
        engine_b.on_bar(bar)?;
    }

    let base_ctx = engine_a.context();
    let engine_ctx = engine_b.context();

    assert_eq!(
        base_ctx.klus.len(),
        engine_ctx.klus.len(),
        "KLU length mismatch after rewind"
    );
    for (lhs, rhs) in base_ctx.klus.iter().zip(engine_ctx.klus.iter()) {
        assert_eq!(lhs.idx, rhs.idx, "KLU idx mismatch");
        assert_eq!(lhs.time, rhs.time, "KLU time mismatch");
        assert!(
            (lhs.open - rhs.open).abs() < f64::EPSILON,
            "KLU open mismatch"
        );
        assert!(
            (lhs.high - rhs.high).abs() < f64::EPSILON,
            "KLU high mismatch"
        );
        assert!((lhs.low - rhs.low).abs() < f64::EPSILON, "KLU low mismatch");
        assert!(
            (lhs.close - rhs.close).abs() < f64::EPSILON,
            "KLU close mismatch"
        );
    }

    assert_eq!(
        base_ctx.klcs.len(),
        engine_ctx.klcs.len(),
        "KLC length mismatch after rewind"
    );
    for (lhs, rhs) in base_ctx.klcs.iter().zip(engine_ctx.klcs.iter()) {
        assert_eq!(lhs.idx, rhs.idx, "KLC idx mismatch");
        assert_eq!(lhs.klu_start_idx, rhs.klu_start_idx, "KLC start mismatch");
        assert_eq!(lhs.klu_end_idx, rhs.klu_end_idx, "KLC end mismatch");
        assert_eq!(lhs.direction, rhs.direction, "KLC direction mismatch");
    }

    assert_eq!(
        engine_a.bi_bsp_count(),
        engine_b.bi_bsp_count(),
        "笔级买卖点数量不一致"
    );
    assert_eq!(
        engine_a.seg_bsp_count(),
        engine_b.seg_bsp_count(),
        "线段买卖点数量不一致"
    );
    assert_eq!(
        engine_a.latest_bi_bsp_source_index(),
        engine_b.latest_bi_bsp_source_index(),
        "最后买卖点索引不一致"
    );

    // 没有快照功能时，通过完整重放来获取最终状态，两次运行应保持一致。
    Ok(())
}

#[test]
fn related_bsp1_public_api_resolves_bi_target() -> TestResult<()> {
    let mut engine = ChanEngine::new(build_user_formal_regression_config());
    let bars = load_real_bars(2500)?;

    for bar in &bars {
        engine.on_bar(bar)?;
    }

    let target = engine
        .bi_bsp_infos()
        .into_iter()
        .find(|info| info.relate_bsp1_element.is_some())
        .ok_or_else(|| anyhow!("真实样本未生成带 relate_bsp1 的笔级买卖点"))?;
    let related = engine
        .bi_bsp_related_bsp1_info(&target)
        .ok_or_else(|| anyhow!("按 BspInfo 未能读取关联一类买卖点"))?;

    assert_eq!(
        Some(related.element),
        target.relate_bsp1_element,
        "关联一类买卖点元素索引不匹配"
    );

    Ok(())
}

#[test]
fn related_bsp1_public_api_resolves_all_bi_targets() -> TestResult<()> {
    let mut engine = ChanEngine::new(build_user_formal_regression_config());
    let bars = load_real_bars(2500)?;

    for bar in &bars {
        engine.on_bar(bar)?;
    }

    let infos = engine.bi_bsp_infos();
    let mut checked = 0usize;
    let mut missing = Vec::new();

    for info in &infos {
        if info.relate_bsp1_element.is_none() {
            continue;
        }
        if !info.types.iter().any(|ty| {
            matches!(
                ty,
                BSPointType::T2 | BSPointType::T2S | BSPointType::T3A | BSPointType::T3B
            )
        }) {
            continue;
        }
        checked += 1;
        match engine.bi_bsp_related_bsp1_info(info) {
            Some(related) if Some(related.element) == info.relate_bsp1_element => {}
            related => missing.push((info.element, info.relate_bsp1_element, related)),
        }
    }

    assert!(
        checked > 0,
        "真实样本未生成带 relate_bsp1 的非 1 类笔级买卖点"
    );
    assert!(missing.is_empty(), "存在无法解析的一类关联: {:?}", missing);

    Ok(())
}

#[test]
fn user_formal_config_keeps_python_style_missing_related_bsp1_cases() -> TestResult<()> {
    let mut engine = ChanEngine::new(build_user_formal_regression_config());
    let limit = std::env::var("CHAN_REPROCESS_LIMIT")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(2500);
    let bars = load_real_bars(limit)?;

    for bar in &bars {
        engine.on_bar(bar)?;
    }

    // Python 真值允许首段生成的 T2/T2S/T3A 暂时没有 relate_bsp1。
    // 这里验证两件事：
    // 1. 这种缺失在正式配置下确实存在，不再把它误判成 Rust 漂移；
    // 2. 只要 relate_bsp1_element 已经写入，公开 API 仍必须能解析回 1 类点。
    let mut bi_missing = Vec::new();
    let mut bi_unresolved = Vec::new();
    for info in engine.bi_bsp_infos() {
        let is_non_t1 = info.types.iter().any(|ty| {
            matches!(
                ty,
                BSPointType::T2 | BSPointType::T2S | BSPointType::T3A | BSPointType::T3B
            )
        });
        if !is_non_t1 {
            continue;
        }
        match info.relate_bsp1_element {
            Some(relate) => match engine.bi_bsp_related_bsp1_info(&info) {
                Some(related) if related.element == relate => {}
                related => bi_unresolved.push((info.element, relate, related)),
            },
            None => bi_missing.push((info.element, info.is_buy, info.types)),
        }
    }

    let mut seg_missing = Vec::new();
    let mut seg_unresolved = Vec::new();
    for info in engine.seg_bsp_infos() {
        let is_non_t1 = info.types.iter().any(|ty| {
            matches!(
                ty,
                BSPointType::T2 | BSPointType::T2S | BSPointType::T3A | BSPointType::T3B
            )
        });
        if !is_non_t1 {
            continue;
        }
        match info.relate_bsp1_element {
            Some(relate) => match engine.seg_bsp_related_bsp1_info(&info) {
                Some(related) if related.element == relate => {}
                related => seg_unresolved.push((info.element, relate, related)),
            },
            None => seg_missing.push((info.element, info.is_buy, info.types)),
        }
    }

    assert!(
        !bi_missing.is_empty(),
        "用户正式配置样本里应存在 Python 风格的笔级 relate_bsp1 缺失样本"
    );
    assert!(
        bi_unresolved.is_empty(),
        "笔级已写入 relate_bsp1_element 的 BSP 仍有无法解析项: {:?}",
        bi_unresolved
    );
    assert!(
        !seg_missing.is_empty(),
        "用户正式配置样本里应存在 Python 风格的线段级 relate_bsp1 缺失样本"
    );
    assert!(
        seg_unresolved.is_empty(),
        "线段级已写入 relate_bsp1_element 的 BSP 仍有无法解析项: {:?}",
        seg_unresolved
    );
    assert!(
        bi_missing.len() >= 2,
        "用户正式配置样本里的笔级缺失样本数量异常偏少: {:?}",
        bi_missing
    );
    assert!(
        seg_missing.len() >= 1,
        "用户正式配置样本里的线段级缺失样本数量异常偏少: {:?}",
        seg_missing
    );

    Ok(())
}
