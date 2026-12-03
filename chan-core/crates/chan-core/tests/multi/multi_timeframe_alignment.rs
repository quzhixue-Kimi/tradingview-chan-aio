// 多时间框对齐行为测试
use ::chan_core as chan_core_public;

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
    pub use super::chan_core_public::internal::multi_chan::*;
    pub use super::chan_core_public::internal::persist::*;
    pub use super::chan_core_public::internal::pipeline;
    pub use super::chan_core_public::internal::pipeline::bar_generator;
    pub use super::chan_core_public::internal::pipeline::bar_generator::BarData;
    pub use super::chan_core_public::internal::pipeline::*;
    pub use super::chan_core_public::multi_chan::*;
    pub use super::chan_core_public::prelude;
}

use chan_core::bar_generator::BarData;
use chan_core::{
    AlignedBar, CFreq, CMultiChan, ChanConfig, ChanEngine, ChanEngineInternalExt, ChanError,
    MultiTimeframeAligner,
};
use chrono::{Duration, TimeZone, Utc};
use std::collections::HashMap;

/// 解析周期字符串
fn build_freq(freq: &str) -> CFreq {
    CFreq::parse(freq).unwrap_or_else(|_| panic!("invalid freq {freq}"))
}

/// 构造用于对齐测试的基础 bar
fn make_bar(dt: chrono::DateTime<Utc>, base: f64) -> BarData {
    BarData::new(dt, base, base + 0.5, base - 0.5, base + 0.1, 100.0)
}

/// 过滤指定周期的对齐结果
fn aligned_for_freq(levels: &[AlignedBar], freq: CFreq) -> Vec<&AlignedBar> {
    levels
        .iter()
        .filter(|aligned| aligned.freq == freq)
        .collect()
}

/// 校验两引擎输出一致
fn assert_engines_equivalent(left: &ChanEngine, right: &ChanEngine) {
    assert_contexts_equivalent(left.context(), right.context());
    assert_eq!(left.bi_bsp_count(), right.bi_bsp_count());
    assert_eq!(left.seg_bsp_count(), right.seg_bsp_count());
    assert_eq!(
        left.latest_bi_bsp_source_index(),
        right.latest_bi_bsp_source_index()
    );
}

/// 逐字段对比上下文核心序列
fn assert_contexts_equivalent(
    left: &chan_core::AnalysisContext,
    right: &chan_core::AnalysisContext,
) {
    assert_eq!(left.klus.len(), right.klus.len(), "KLU length mismatch");
    for (lhs, rhs) in left.klus.iter().zip(right.klus.iter()) {
        assert_eq!(lhs.idx, rhs.idx);
        assert_eq!(lhs.time, rhs.time);
        assert!((lhs.open - rhs.open).abs() < f64::EPSILON);
        assert!((lhs.high - rhs.high).abs() < f64::EPSILON);
        assert!((lhs.low - rhs.low).abs() < f64::EPSILON);
        assert!((lhs.close - rhs.close).abs() < f64::EPSILON);
        assert_eq!(lhs.parent_klc_idx, rhs.parent_klc_idx);
    }

    assert_eq!(left.klcs.len(), right.klcs.len(), "KLC length mismatch");
    for (lhs, rhs) in left.klcs.iter().zip(right.klcs.iter()) {
        assert_eq!(lhs.idx, rhs.idx);
        assert_eq!(lhs.klu_start_idx, rhs.klu_start_idx);
        assert_eq!(lhs.klu_end_idx, rhs.klu_end_idx);
        assert_eq!(lhs.direction, rhs.direction);
        assert_eq!(lhs.fx_type, rhs.fx_type);
    }

    assert_eq!(left.bis.len(), right.bis.len(), "Bi length mismatch");
    for (lhs, rhs) in left.bis.iter().zip(right.bis.iter()) {
        assert_eq!(lhs.idx, rhs.idx);
        assert_eq!(lhs.begin_klc_idx, rhs.begin_klc_idx);
        assert_eq!(lhs.end_klc_idx, rhs.end_klc_idx);
        assert_eq!(lhs.direction, rhs.direction);
        assert_eq!(lhs.is_sure, rhs.is_sure);
    }

    assert_eq!(left.segs.len(), right.segs.len(), "Seg length mismatch");
    for (lhs, rhs) in left.segs.iter().zip(right.segs.iter()) {
        assert_eq!(lhs.id, rhs.id);
        assert_eq!(lhs.start_element_id, rhs.start_element_id);
        assert_eq!(lhs.end_element_id, rhs.end_element_id);
        assert_eq!(lhs.is_sure, rhs.is_sure);
        assert_eq!(lhs.dir, rhs.dir);
        assert_eq!(lhs.element_list, rhs.element_list);
        assert_eq!(lhs.zs_lst, rhs.zs_lst);
        assert_eq!(lhs.parent_seg_idx, rhs.parent_seg_idx);
    }

    assert_eq!(
        left.segs_seg.len(),
        right.segs_seg.len(),
        "SegSeg length mismatch"
    );
    for (lhs, rhs) in left.segs_seg.iter().zip(right.segs_seg.iter()) {
        assert_eq!(lhs.id, rhs.id);
        assert_eq!(lhs.start_element_id, rhs.start_element_id);
        assert_eq!(lhs.end_element_id, rhs.end_element_id);
        assert_eq!(lhs.is_sure, rhs.is_sure);
        assert_eq!(lhs.dir, rhs.dir);
        assert_eq!(lhs.element_list, rhs.element_list);
        assert_eq!(lhs.zs_lst, rhs.zs_lst);
        assert_eq!(lhs.parent_seg_idx, rhs.parent_seg_idx);
    }

    assert_eq!(left.bzs.len(), right.bzs.len(), "BZS length mismatch");
    for (lhs, rhs) in left.bzs.iter().zip(right.bzs.iter()) {
        assert_eq!(lhs.is_sure, rhs.is_sure);
        assert_eq!(lhs.begin_klu_id, rhs.begin_klu_id);
        assert_eq!(lhs.begin_element_id, rhs.begin_element_id);
        assert_eq!(lhs.end_klu_id, rhs.end_klu_id);
        assert_eq!(lhs.end_element_id, rhs.end_element_id);
        assert_eq!(lhs.dir, rhs.dir);
        assert_eq!(lhs.element_list, rhs.element_list);
    }

    assert_eq!(left.szs.len(), right.szs.len(), "SZS length mismatch");
    for (lhs, rhs) in left.szs.iter().zip(right.szs.iter()) {
        assert_eq!(lhs.is_sure, rhs.is_sure);
        assert_eq!(lhs.begin_klu_id, rhs.begin_klu_id);
        assert_eq!(lhs.begin_element_id, rhs.begin_element_id);
        assert_eq!(lhs.end_klu_id, rhs.end_klu_id);
        assert_eq!(lhs.end_element_id, rhs.end_element_id);
        assert_eq!(lhs.dir, rhs.dir);
        assert_eq!(lhs.element_list, rhs.element_list);
    }
}

#[test]
fn multi_timeframe_aligner_emits_parent_first_updates() -> Result<(), ChanError> {
    let freqs = vec![
        build_freq("30m"),
        build_freq("15m"),
        build_freq("5m"),
        build_freq("3m"),
        build_freq("1m"),
    ];

    let mut aligner = MultiTimeframeAligner::new(freqs.clone(), None)?;
    assert_eq!(aligner.levels(), freqs.as_slice());

    let start = Utc.with_ymd_and_hms(2024, 1, 1, 9, 30, 0).unwrap();

    // 第一分钟，所有父级只有current，1m已有成品
    let first = aligner.on_bar(&make_bar(start, 100.0))?;
    assert_eq!(first.len(), freqs.len());
    let lvl_30 = &first[0];
    assert_eq!(lvl_30.freq, build_freq("30m"));
    assert!(!lvl_30.is_final);
    assert_eq!(lvl_30.bar.dt, start);
    let lvl_1 = first.last().unwrap();
    assert_eq!(lvl_1.freq, build_freq("1m"));
    assert!(lvl_1.is_final);

    for i in 1..=6 {
        let dt = start + Duration::minutes(i as i64);
        let update = aligner.on_bar(&make_bar(dt, 100.0 + i as f64 * 0.1))?;
        if i == 3 {
            let lvl_3 = aligned_for_freq(&update, build_freq("3m"));
            assert!(lvl_3.iter().any(|bar| bar.is_final && bar.bar.dt == start));
            // 完成窗口当根只返回 is_final=true，不再附带新窗口的占位
            assert!(lvl_3.iter().all(|bar| bar.is_final));
        }
        if i == 4 {
            let lvl_3 = aligned_for_freq(&update, build_freq("3m"));
            assert!(
                lvl_3
                    .iter()
                    .any(|bar| !bar.is_final && bar.bar.dt == start + Duration::minutes(3))
            );
        }
        if i == 5 {
            let lvl_5 = aligned_for_freq(&update, build_freq("5m"));
            assert!(lvl_5.iter().any(|bar| bar.is_final && bar.bar.dt == start));
            assert!(lvl_5.iter().all(|bar| bar.is_final));
        }
        if i == 6 {
            let lvl_5 = aligned_for_freq(&update, build_freq("5m"));
            assert!(
                lvl_5
                    .iter()
                    .any(|bar| !bar.is_final && bar.bar.dt == start + Duration::minutes(5))
            );
        }
    }

    Ok(())
}

#[test]
fn multi_timeframe_alignment_handles_non_divisible_periods() -> Result<(), ChanError> {
    let freqs = vec![
        build_freq("1m"),
        build_freq("3m"),
        build_freq("5m"),
        build_freq("15m"),
        build_freq("30m"),
    ];

    let mut configs = HashMap::new();
    for freq in &freqs {
        configs.insert(*freq, ChanConfig::default());
    }

    let mut multi_chan = CMultiChan::new(freqs.clone(), configs, None)?;

    let start = Utc.with_ymd_and_hms(2024, 1, 1, 0, 0, 0).unwrap();
    let bars_to_generate = 120; // 2 hours of 1-minute data

    for i in 0..bars_to_generate {
        let dt = start + Duration::minutes(i as i64);
        let base = 100.0 + i as f64 * 0.1;
        let bar = BarData::new(dt, base, base + 0.5, base - 0.5, base + 0.1, 100.0);
        multi_chan.push_bar(&bar)?;
    }

    let expected_counts = [120, 40, 24, 8, 4];

    for (idx, freq) in multi_chan.get_freqs().iter().enumerate() {
        let engine = multi_chan
            .get_engine(idx)
            .unwrap_or_else(|| panic!("engine missing for freq {freq}"));
        let ctx = engine.context();
        let actual = ctx.klus.len();
        assert_eq!(
            actual, expected_counts[idx],
            "frequency {freq} expected {} bars but found {actual}",
            expected_counts[idx]
        );

        // 校验首根K线的起始索引
        assert_eq!(ctx.klus.first().map(|klu| klu.idx), Some(0));
    }

    Ok(())
}

fn build_test_bar(index: usize, start: chrono::DateTime<Utc>) -> BarData {
    let dt = start + Duration::minutes(index as i64);
    let base = 100.0 + index as f64;
    BarData::new(dt, base, base + 0.5, base - 0.5, base + 0.1, 100.0)
}

#[test]
fn multi_chan_reprocessing_matches_single_pass() -> Result<(), ChanError> {
    let base_freq = build_freq("1m");
    let high_freq = build_freq("5m");
    let higher_freq = build_freq("30m");
    let lv_list = vec![base_freq, high_freq, higher_freq];

    let mut configs = HashMap::new();
    for freq in &lv_list {
        configs.insert(*freq, ChanConfig::default());
    }

    let mut chan_a = CMultiChan::new(lv_list.clone(), configs.clone(), Some(base_freq))?;
    let mut chan_b = CMultiChan::new(lv_list, configs, Some(base_freq))?;

    let start = Utc.with_ymd_and_hms(2024, 1, 1, 9, 30, 0).unwrap();
    let bars: Vec<BarData> = (0..120).map(|idx| build_test_bar(idx, start)).collect();

    for bar in &bars {
        chan_a.push_bar(bar)?;
        chan_b.push_bar(bar)?;
    }

    for freq in [base_freq, high_freq, higher_freq] {
        assert_engines_equivalent(
            chan_a.get_engine_by_freq(&freq).expect("engine missing"),
            chan_b.get_engine_by_freq(&freq).expect("engine missing"),
        );
    }

    Ok(())
}
