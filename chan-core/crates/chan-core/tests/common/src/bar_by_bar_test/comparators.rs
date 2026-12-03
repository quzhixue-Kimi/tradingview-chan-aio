// 提供 bar-by-bar 比对逻辑与断言
// 比较器
// 比较Rust实现与Python参考实现的状态

use super::test_types::{
    BSPStateRecord, BiStateRow, BspTailRecord, KlcStateRow, KlcTailRecord, MetricStateRecord,
    SegBSPStateRecord, SegBspTailRecord, SegSegStateRecord, SegSegTailRecord, SegStateRecord,
    SegZSStateRecord, SegZsTailRecord, ZSStateRecord, ZsTailRecord,
};
use super::test_utils::*;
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
    pub use super::chan_core_public::internal::persist::*;
    pub use super::chan_core_public::internal::pipeline;
    pub use super::chan_core_public::internal::pipeline::bar_generator;
    pub use super::chan_core_public::internal::pipeline::bar_generator::BarData;
    pub use super::chan_core_public::internal::pipeline::*;
    pub use super::chan_core_public::multi_chan::*;
    pub use super::chan_core_public::prelude;
}

use chan_core::BSPointType;
use chan_core::Direction;
use chan_core::Element;
use chan_core::pipeline::CEigen;
use chan_core::{
    AnalysisContext, BspInfo, CBi, CSeg, ChanEngine, ChanEngineInternalExt, FxType,
    KLineCombineDir, MetricModelEnum,
};

// 比较结果结构体
#[derive(Debug, Clone)]
pub struct ComponentComparison {
    /// 是否完全匹配
    pub matches: bool,
    /// Rust 实际数量
    pub actual_count: usize,
    /// Python 期望数量
    pub expected_count: usize,
}

/// 解析布尔值字符串
fn parse_bool_from_str(s: &str) -> bool {
    matches!(s, "True" | "true")
}

/// 从 KLC 覆盖的 KLU 区间直接读取时间窗口。
///
/// `klu_start_idx / klu_end_idx` 是 KLU 索引，不是 KLC 索引。
/// 因此这里必须直接读 `ctx.klus`，不能调用 `ctx.get_kline(...)`。
fn klc_time_window_ns(ctx: &AnalysisContext, klc: &chan_core::CKLine) -> (i64, i64) {
    let start_ts = ctx.klus.get(klc.klu_start_idx).map(|k| k.time).unwrap_or(0);
    let end_ts = ctx.klus.get(klc.klu_end_idx).map(|k| k.time).unwrap_or(0);
    (start_ts, end_ts)
}

/// 将 Rust 买卖点类型转为可对比标签集合
fn normalized_rust_types(info: &BspInfo) -> Vec<String> {
    info.types.iter().map(|t| t.value().to_string()).collect()
}

fn is_t1_like_type(ty: BSPointType) -> bool {
    matches!(ty, BSPointType::T1 | BSPointType::T1P)
}

fn has_t1_like_type(info: &BspInfo) -> bool {
    info.types.iter().any(is_t1_like_type)
}

fn has_non_t1_type(info: &BspInfo) -> bool {
    info.types.iter().any(|ty| !is_t1_like_type(ty))
}

fn format_type_labels(info: &BspInfo) -> String {
    let labels = normalized_rust_types(info);
    if labels.is_empty() {
        "<empty>".to_string()
    } else {
        labels.join(",")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct BspRelationSummary {
    non1_count: usize,
    resolved_count: usize,
    missing_count: usize,
    signature: String,
}

fn fnv1a64_hex<'a>(entries: impl IntoIterator<Item = &'a str>) -> String {
    let mut value = 0xcbf29ce484222325u64;
    for entry in entries {
        for byte in entry.as_bytes() {
            value ^= u64::from(*byte);
            value = value.wrapping_mul(0x100000001b3);
        }
        value ^= u64::from(b'\n');
        value = value.wrapping_mul(0x100000001b3);
    }
    format!("{value:016x}")
}

fn bsp_relation_summary<F>(infos: &[BspInfo], mut related_lookup: F) -> BspRelationSummary
where
    F: FnMut(&BspInfo) -> Option<BspInfo>,
{
    let mut non1_count = 0usize;
    let mut resolved_count = 0usize;
    let mut missing_count = 0usize;
    let mut signature_entries = Vec::new();

    for info in infos {
        if !has_non_t1_type(info) {
            continue;
        }

        non1_count += 1;
        let relate_element = info.relate_bsp1_element;
        let related_is_t1 = related_lookup(info).is_some_and(|related| {
            Some(related.element) == relate_element && has_t1_like_type(&related)
        });
        if related_is_t1 {
            resolved_count += 1;
        } else {
            missing_count += 1;
        }

        signature_entries.push(format!(
            "{}|{}|{}|{}",
            info.element,
            if info.is_buy { 1 } else { 0 },
            normalized_rust_types(info).join(","),
            relate_element
                .map(|element| element.to_string())
                .unwrap_or_default()
        ));
    }

    BspRelationSummary {
        non1_count,
        resolved_count,
        missing_count,
        signature: fnv1a64_hex(signature_entries.iter().map(String::as_str)),
    }
}

fn compare_relation_summary(
    bar_idx: usize,
    kind: &str,
    actual: &BspRelationSummary,
    expected_non1_count: usize,
    expected_resolved_count: usize,
    expected_missing_count: usize,
    expected_signature: &str,
) -> Result<(), String> {
    if actual.non1_count != expected_non1_count {
        return Err(format!(
            "❌ BSP关系摘要校验失败: Bar {bar_idx} {kind} 非 1 类数量不匹配: Rust={}, Python={}",
            actual.non1_count, expected_non1_count
        ));
    }

    if actual.resolved_count != expected_resolved_count {
        return Err(format!(
            "❌ BSP关系摘要校验失败: Bar {bar_idx} {kind} 可解析关联数量不匹配: Rust={}, Python={}",
            actual.resolved_count, expected_resolved_count
        ));
    }

    if actual.missing_count != expected_missing_count {
        return Err(format!(
            "❌ BSP关系摘要校验失败: Bar {bar_idx} {kind} 无法解析关联数量不匹配: Rust={}, Python={}",
            actual.missing_count, expected_missing_count
        ));
    }

    if actual.signature != expected_signature {
        return Err(format!(
            "❌ BSP关系摘要校验失败: Bar {bar_idx} {kind} 关系签名不匹配: Rust={}, Python={}",
            actual.signature, expected_signature
        ));
    }

    Ok(())
}

fn validate_bsp_related_bsp1_entries<F>(
    bar_idx: usize,
    kind: &str,
    infos: &[BspInfo],
    mut related_lookup: F,
) -> Result<(), String>
where
    F: FnMut(&BspInfo) -> Option<BspInfo>,
{
    for info in infos {
        if !has_non_t1_type(info) {
            continue;
        }

        let Some(relate_element) = info.relate_bsp1_element else {
            continue;
        };

        let related = related_lookup(info).ok_or_else(|| {
            format!(
                "❌ BSP关联校验失败: Bar {bar_idx} {kind} element={} types={} relate_bsp1={} 无法解析为一类买卖点",
                info.element,
                format_type_labels(info),
                relate_element
            )
        })?;

        if related.element != relate_element {
            return Err(format!(
                "❌ BSP关联校验失败: Bar {bar_idx} {kind} element={} types={} relate_bsp1={} 解析到了错误元素 {}",
                info.element,
                format_type_labels(info),
                relate_element,
                related.element
            ));
        }

        if !has_t1_like_type(&related) {
            return Err(format!(
                "❌ BSP关联校验失败: Bar {bar_idx} {kind} element={} types={} relate_bsp1={} 解析结果不是 1 类/1p: related_types={}",
                info.element,
                format_type_labels(info),
                relate_element,
                format_type_labels(&related)
            ));
        }
    }

    Ok(())
}

pub fn validate_bi_bsp_relations(analyzer: &ChanEngine, bar_idx: usize) -> Result<(), String> {
    let infos = analyzer.bi_bsp_infos();
    validate_bsp_related_bsp1_entries(bar_idx, "笔级买卖点", &infos, |info| {
        analyzer.bi_bsp_related_bsp1_info(info)
    })
}

pub fn validate_seg_bsp_relations(analyzer: &ChanEngine, bar_idx: usize) -> Result<(), String> {
    let infos = analyzer.seg_bsp_infos();
    validate_bsp_related_bsp1_entries(bar_idx, "线段级买卖点", &infos, |info| {
        analyzer.seg_bsp_related_bsp1_info(info)
    })
}

/// 按尾部偏移生成稳定标签。
fn tail_label(kind: &str, offset_from_last: usize) -> String {
    match offset_from_last {
        0 => format!("最后一个{}", kind),
        1 => format!("倒数第二个{}", kind),
        _ => format!("倒数第{}个{}", offset_from_last + 1, kind),
    }
}

/// 比较K线合并状态
pub fn compare_klc(
    ctx: &AnalysisContext,
    bar_idx: usize,
    python_klc_data: &[super::test_utils::FinalKlcRow],
) -> Result<ComponentComparison, String> {
    // 检查K线合并数量
    let actual_count = ctx.klcs.len();
    let expected_count = python_klc_data.len();

    if actual_count != expected_count {
        return Ok(ComponentComparison {
            matches: false,
            actual_count,
            expected_count,
        });
    }

    // 检查最后一个K线合并的详细属性
    if let (Some(last_rust_klc), Some(last_python_klc)) = (ctx.klcs.last(), python_klc_data.last())
    {
        // 索引比较
        if last_rust_klc.idx != last_python_klc.idx {
            return Err(format!(
                "❌ KLC比较失败: [Bar {}] KLC索引不匹配: Rust={}, Python={}",
                bar_idx, last_rust_klc.idx, last_python_klc.idx
            ));
        }

        // 高点比较
        if (last_rust_klc.high - last_python_klc.high).abs() > 0.001 {
            return Err(format!(
                "❌ KLC比较失败: [Bar {}] KLC高点不匹配: Rust={}, Python={}",
                bar_idx, last_rust_klc.high, last_python_klc.high
            ));
        }

        // 低点比较
        if (last_rust_klc.low - last_python_klc.low).abs() > 0.001 {
            return Err(format!(
                "❌ KLC比较失败: [Bar {}] KLC低点不匹配: Rust={}, Python={}",
                bar_idx, last_rust_klc.low, last_python_klc.low
            ));
        }

        // K线数量比较
        let rust_klu_count = last_rust_klc.klu_end_idx - last_rust_klc.klu_start_idx + 1;
        if rust_klu_count != last_python_klc.klu_count {
            return Err(format!(
                "❌ KLC比较失败: [Bar {}] KLC包含的K线数量不匹配: Rust={}, Python={}",
                bar_idx, rust_klu_count, last_python_klc.klu_count
            ));
        }

        // 方向比较
        let rust_dir_str = match last_rust_klc.direction {
            KLineCombineDir::Up => "UP",
            KLineCombineDir::Down => "DOWN",
            KLineCombineDir::Combine => "COMBINE",
            KLineCombineDir::Included => "INCLUDED",
        };
        if rust_dir_str != last_python_klc.dir {
            return Err(format!(
                "❌ KLC比较失败: [Bar {}] KLC方向不匹配: Rust={}, Python={}",
                bar_idx, rust_dir_str, last_python_klc.dir
            ));
        }

        // 分型比较
        let rust_fx_str = match last_rust_klc.fx_type {
            FxType::Top => "TOP",
            FxType::Bottom => "BOTTOM",
            FxType::Unknown => "NONE",
        };
        if rust_fx_str != last_python_klc.fx {
            return Err(format!(
                "❌ KLC比较失败: [Bar {}] KLC分型不匹配: Rust={}, Python={}",
                bar_idx, rust_fx_str, last_python_klc.fx
            ));
        }

        // 开始/结束时间比较（Python 提供为字符串时间戳）
        let (rust_start_ts, rust_end_ts) = klc_time_window_ns(ctx, last_rust_klc);
        let py_start_ts = last_python_klc
            .start_dt
            .timestamp_nanos_opt()
            .ok_or_else(|| format!("Python start_dt 无效: {}", last_python_klc.start_dt))?;
        let py_end_ts = last_python_klc
            .end_dt
            .timestamp_nanos_opt()
            .ok_or_else(|| format!("Python end_dt 无效: {}", last_python_klc.end_dt))?;
        if rust_start_ts != py_start_ts {
            return Err(format!(
                "❌ KLC比较失败: [Bar {}] start_dt 不匹配: Rust={}, Python={}",
                bar_idx, rust_start_ts, py_start_ts
            ));
        }
        if rust_end_ts != py_end_ts {
            return Err(format!(
                "❌ KLC比较失败: [Bar {}] end_dt 不匹配: Rust={}, Python={}",
                bar_idx, rust_end_ts, py_end_ts
            ));
        }
    }

    Ok(ComponentComparison {
        matches: true,
        actual_count,
        expected_count,
    })
}

/// 比较逐 Bar KLC 尾部状态。
pub fn compare_klc_state(
    ctx: &AnalysisContext,
    bar_idx: usize,
    klc_truth: &KlcStateRow,
) -> Result<ComponentComparison, String> {
    let actual_count = ctx.klcs.len();
    let expected_count = klc_truth.klc_count;
    if actual_count != expected_count {
        return Ok(ComponentComparison {
            matches: false,
            actual_count,
            expected_count,
        });
    }

    for (offset, truth) in klc_truth.tail.iter().enumerate() {
        let rust_idx = actual_count.checked_sub(offset + 1).ok_or_else(|| {
            format!(
                "❌ KLC比较失败: [Bar {}] Python 尾部长度超过 Rust 数量",
                bar_idx
            )
        })?;
        let rust_klc = ctx.klcs.get(rust_idx).ok_or_else(|| {
            format!(
                "❌ KLC比较失败: [Bar {}] Rust 缺少尾部 KLC {}",
                bar_idx, rust_idx
            )
        })?;
        compare_single_klc_state(ctx, bar_idx, &tail_label("KLC", offset), rust_klc, truth)?;
    }

    Ok(ComponentComparison {
        matches: true,
        actual_count,
        expected_count,
    })
}

pub fn compare_bi(
    ctx: &AnalysisContext,
    bar_idx: usize,
    bi_truth: &BiStateRow,
) -> Result<ComponentComparison, String> {
    let actual_count = ctx.bis_len();
    let expected_count = bi_truth.bi_count;

    if actual_count != expected_count {
        return Ok(ComponentComparison {
            matches: false,
            actual_count,
            expected_count,
        });
    }

    for (offset, truth) in bi_truth.tail.iter().enumerate() {
        let rust_index = actual_count.checked_sub(offset + 1).ok_or_else(|| {
            format!(
                "❌ 测试失败: [Bar {}] Python 笔尾部长度超过 Rust 数量",
                bar_idx
            )
        })?;
        let rust_bi = ctx.bis.get(rust_index);
        compare_bi_state_safe(
            ctx,
            &tail_label("笔", offset),
            bar_idx,
            rust_bi,
            Some(truth.idx),
            Some(truth.dir.as_str()),
            Some(truth.high),
            Some(truth.low),
            Some(truth.start_klc_idx),
            Some(truth.end_klc_idx),
            Some(truth.is_sure.as_str()),
            truth.seg_idx,
            truth.next_idx,
            truth.parent_seg_idx,
            Some(truth.sure_end_cnt),
        )?;
    }

    Ok(ComponentComparison {
        matches: true,
        actual_count,
        expected_count,
    })
}

pub fn compare_seg(
    ctx: &AnalysisContext,
    bar_idx: usize,
    seg_truth: &SegStateRecord,
) -> Result<ComponentComparison, String> {
    let actual_count = ctx.segs.len();
    let expected_count = seg_truth.seg_count;

    if actual_count != expected_count {
        return Ok(ComponentComparison {
            matches: false,
            actual_count,
            expected_count,
        });
    }

    for (offset, truth) in seg_truth.tail.iter().enumerate() {
        let rust_index = actual_count.checked_sub(offset + 1).ok_or_else(|| {
            format!(
                "❌ 测试失败: [Bar {}] Python 线段尾部长度超过 Rust 数量",
                bar_idx
            )
        })?;
        let rust_seg = ctx.segs.get(rust_index);
        compare_seg_state_safe(
            ctx,
            &tail_label("线段", offset),
            bar_idx,
            rust_seg,
            Some(truth.idx),
            Some(truth.dir.as_str()),
            Some(truth.high),
            Some(truth.low),
            Some(truth.start_bi_idx),
            Some(truth.end_bi_idx),
            Some(truth.is_sure.as_str()),
            truth.start_k_idx,
            truth.end_k_idx,
            truth.seg_idx,
            Some(truth.zs_lst_count as i64),
            truth.parent_seg_idx,
            truth.next_idx,
            truth.eigen_dir.as_deref(),
            truth.eigen_lv.as_deref(),
            truth.eigen_ele0.as_deref(),
            truth.eigen_ele1.as_deref(),
            truth.eigen_ele1_gap,
            truth.eigen_ele2.as_deref(),
            truth.eigen_lst.as_deref(),
            truth.eigen_last_evidence_idx.as_deref(),
        )?;
    }

    Ok(ComponentComparison {
        matches: true,
        actual_count,
        expected_count,
    })
}

pub fn compare_zs(
    analyzer: &ChanEngine,
    bar_idx: usize,
    zs_truth: &ZSStateRecord,
) -> Result<ComponentComparison, String> {
    let ctx = analyzer.context();
    let zs_list = &ctx.bzs;
    let actual_count = zs_list.len();
    let expected_count = zs_truth.zs_count;

    // 检查中枢数量
    if actual_count != expected_count {
        return Ok(ComponentComparison {
            matches: false,
            actual_count,
            expected_count,
        });
    }

    if let Some(expect_pos) = zs_truth.last_sure_pos {
        if analyzer.bzs_list.last_sure_pos as i64 != expect_pos {
            return Err(format!(
                "❌ 测试失败: Bar {} ZS last_sure_pos 不匹配! Rust: {}, Python: {}",
                bar_idx, analyzer.bzs_list.last_sure_pos, expect_pos
            ));
        }
    }
    if let Some(expect_seg_idx) = zs_truth.last_seg_idx {
        if analyzer.bzs_list.last_seg_idx as i64 != expect_seg_idx {
            return Err(format!(
                "❌ 测试失败: Bar {} ZS last_seg_idx 不匹配! Rust: {}, Python: {}",
                bar_idx, analyzer.bzs_list.last_seg_idx, expect_seg_idx
            ));
        }
    }
    if let Some(expect_free_len) = zs_truth.free_item_len {
        if analyzer.bzs_list.free_item_lst.len() != expect_free_len {
            return Err(format!(
                "❌ 测试失败: Bar {} ZS free_item_lst.len 不匹配! Rust: {}, Python: {}",
                bar_idx,
                analyzer.bzs_list.free_item_lst.len(),
                expect_free_len
            ));
        }
    }
    for (offset, truth) in zs_truth.tail.iter().enumerate() {
        let rust_index = actual_count.checked_sub(offset + 1).ok_or_else(|| {
            format!(
                "❌ 测试失败: Bar {} Python 中枢尾部长度超过 Rust 数量",
                bar_idx
            )
        })?;
        let rust_zs = zs_list.get(rust_index).ok_or_else(|| {
            format!(
                "❌ 测试失败: Bar {} Rust 缺少尾部中枢 {}",
                bar_idx, rust_index
            )
        })?;
        compare_single_zs_state(ctx, bar_idx, &tail_label("中枢", offset), rust_zs, truth)?;
    }

    Ok(ComponentComparison {
        matches: true,
        actual_count,
        expected_count,
    })
}

pub fn compare_bsp(
    analyzer: &ChanEngine,
    bar_idx: usize,
    bsp_truth: &BSPStateRecord,
) -> Result<ComponentComparison, String> {
    let rust_infos = analyzer.bi_bsp_infos();
    validate_bsp_related_bsp1_entries(bar_idx, "笔级买卖点", &rust_infos, |info| {
        analyzer.bi_bsp_related_bsp1_info(info)
    })?;
    let relation_summary =
        bsp_relation_summary(&rust_infos, |info| analyzer.bi_bsp_related_bsp1_info(info));
    compare_relation_summary(
        bar_idx,
        "笔级买卖点",
        &relation_summary,
        bsp_truth.relation_non1_count,
        bsp_truth.relation_resolved_count,
        bsp_truth.relation_missing_count,
        &bsp_truth.relation_signature,
    )?;

    let actual_count = analyzer
        .context()
        .bbs_point_list
        .iter_ordered_infos()
        .count();
    let expected_count = bsp_truth.bsp_count;

    if actual_count != expected_count {
        return Ok(ComponentComparison {
            matches: false,
            actual_count,
            expected_count,
        });
    }

    // 2. 检查last_sure_pos - 对应Go版本的goLastSurePos比较
    let truth_last_sure_pos = bsp_truth.last_sure_pos;
    let rust_last_sure_pos = analyzer.bi_bsp_last_stable_klu_index();
    if rust_last_sure_pos as i64 != truth_last_sure_pos {
        return Err(format!(
            "❌ 测试失败: Bar {} last_sure_pos不匹配! Rust: {}, Python: {}",
            bar_idx, rust_last_sure_pos, truth_last_sure_pos
        ));
    }
    if let Some(expected_seg_idx) = bsp_truth.last_sure_seg_idx {
        if analyzer.context().bbs_point_list.last_sure_seg_idx as i64 != expected_seg_idx {
            return Err(format!(
                "❌ 测试失败: Bar {} last_sure_seg_idx不匹配! Rust: {}, Python: {}",
                bar_idx,
                analyzer.context().bbs_point_list.last_sure_seg_idx,
                expected_seg_idx
            ));
        }
    }

    for (offset, truth) in bsp_truth.tail.iter().enumerate() {
        let rust_index = actual_count.checked_sub(offset + 1).ok_or_else(|| {
            format!(
                "❌ 测试失败: Bar {} Python 买卖点尾部长度超过 Rust 数量",
                bar_idx
            )
        })?;
        let info = rust_infos.get(rust_index).ok_or_else(|| {
            format!(
                "❌ 测试失败: Bar {} Rust 缺少尾部买卖点 {}",
                bar_idx, rust_index
            )
        })?;
        compare_single_bsp_state(bar_idx, &tail_label("买卖点", offset), info, truth)?;
    }

    Ok(ComponentComparison {
        matches: true,
        actual_count,
        expected_count,
    })
}

pub fn compare_segseg(
    ctx: &AnalysisContext,
    bar_idx: usize,
    segseg_truth: &SegSegStateRecord,
) -> Result<ComponentComparison, String> {
    let actual_count = ctx.segs_seg.len();
    let expected_count = segseg_truth.segseg_count;

    if actual_count != expected_count {
        return Ok(ComponentComparison {
            matches: false,
            actual_count,
            expected_count,
        });
    }

    for (offset, truth) in segseg_truth.tail.iter().enumerate() {
        let rust_index = actual_count.checked_sub(offset + 1).ok_or_else(|| {
            format!(
                "❌ 测试失败: Bar {} Python 线段线段尾部长度超过 Rust 数量",
                bar_idx
            )
        })?;
        let rust_segseg = ctx.segs_seg.get(rust_index).ok_or_else(|| {
            format!(
                "❌ 测试失败: Bar {} Rust 缺少尾部线段线段 {}",
                bar_idx, rust_index
            )
        })?;
        compare_single_segseg_state(
            ctx,
            bar_idx,
            &tail_label("线段的线段", offset),
            rust_segseg,
            truth,
        )?;
    }

    Ok(ComponentComparison {
        matches: true,
        actual_count,
        expected_count,
    })
}

pub fn compare_metrics(
    ctx: &AnalysisContext,
    bar_idx: usize,
    metric_truth: &MetricStateRecord,
) -> Result<ComponentComparison, String> {
    let metric_models = ctx.metric_models.as_ref().ok_or_else(|| {
        format!(
            "❌ 测试失败: Bar {} Rust metric_models 缺失，但 Python 提供了指标状态",
            bar_idx
        )
    })?;

    let actual_count = metric_models.models.len();
    let expected_count = metric_truth.metric_models_len.unwrap_or(actual_count);
    if actual_count != expected_count {
        return Ok(ComponentComparison {
            matches: false,
            actual_count,
            expected_count,
        });
    }

    let find_model =
        |pred: fn(&MetricModelEnum) -> bool| metric_models.models.iter().find(|m| pred(m));

    if let Some(expect_len) = metric_truth.macd_len {
        if let Some(MetricModelEnum::Macd(macd)) =
            find_model(|m| matches!(m, MetricModelEnum::Macd(_)))
        {
            if macd.len() != expect_len {
                return Err(format!(
                    "❌ 测试失败: Bar {} MACD 长度不匹配: Rust={} Python={}",
                    bar_idx,
                    macd.len(),
                    expect_len
                ));
            }
        } else {
            return Err(format!(
                "❌ 测试失败: Bar {} 缺少 MACD 模型，Python 期望长度 {}",
                bar_idx, expect_len
            ));
        }
    }

    if let Some(expect_len) = metric_truth.boll_len {
        if let Some(MetricModelEnum::Boll(boll)) =
            find_model(|m| matches!(m, MetricModelEnum::Boll(_)))
        {
            if boll.values().len() != expect_len {
                return Err(format!(
                    "❌ 测试失败: Bar {} BOLL 长度不匹配: Rust={} Python={}",
                    bar_idx,
                    boll.values().len(),
                    expect_len
                ));
            }
        } else {
            return Err(format!(
                "❌ 测试失败: Bar {} 缺少 BOLL 模型，Python 期望长度 {}",
                bar_idx, expect_len
            ));
        }
    }

    if let Some(expect_len) = metric_truth.rsi_len {
        if let Some(MetricModelEnum::Rsi(rsi)) =
            find_model(|m| matches!(m, MetricModelEnum::Rsi(_)))
        {
            if rsi.len() != expect_len {
                return Err(format!(
                    "❌ 测试失败: Bar {} RSI 长度不匹配: Rust={} Python={}",
                    bar_idx,
                    rsi.len(),
                    expect_len
                ));
            }
        } else {
            return Err(format!(
                "❌ 测试失败: Bar {} 缺少 RSI 模型，Python 期望长度 {}",
                bar_idx, expect_len
            ));
        }
    }

    if let Some(expect_len) = metric_truth.kdj_len {
        if let Some(MetricModelEnum::Kdj(kdj)) =
            find_model(|m| matches!(m, MetricModelEnum::Kdj(_)))
        {
            if kdj.len() != expect_len {
                return Err(format!(
                    "❌ 测试失败: Bar {} KDJ 长度不匹配: Rust={} Python={}",
                    bar_idx,
                    kdj.len(),
                    expect_len
                ));
            }
        } else {
            return Err(format!(
                "❌ 测试失败: Bar {} 缺少 KDJ 模型，Python 期望长度 {}",
                bar_idx, expect_len
            ));
        }
    }

    if let Some(expect_len) = metric_truth.trend_len {
        if let Some(MetricModelEnum::TrendModel(trend)) =
            find_model(|m| matches!(m, MetricModelEnum::TrendModel(_)))
        {
            if trend.arr.len() != expect_len {
                return Err(format!(
                    "❌ 测试失败: Bar {} Trend 长度不匹配: Rust={} Python={}",
                    bar_idx,
                    trend.arr.len(),
                    expect_len
                ));
            }
        } else {
            return Err(format!(
                "❌ 测试失败: Bar {} 缺少 Trend 模型，Python 期望长度 {}",
                bar_idx, expect_len
            ));
        }
    }

    Ok(ComponentComparison {
        matches: true,
        actual_count,
        expected_count,
    })
}

pub fn compare_segzs(
    analyzer: &ChanEngine,
    bar_idx: usize,
    segzs_truth: &SegZSStateRecord,
) -> Result<ComponentComparison, String> {
    let ctx = analyzer.context();
    let segzs_list = &ctx.szs;
    let actual_count = segzs_list.len();
    let expected_count = segzs_truth.segzs_count;

    // 检查线段中枢数量
    if actual_count != expected_count {
        return Ok(ComponentComparison {
            matches: false,
            actual_count,
            expected_count,
        });
    }

    if let Some(expect_pos) = segzs_truth.segzs_last_sure_pos {
        if analyzer.szs_list.last_sure_pos as i64 != expect_pos {
            return Err(format!(
                "❌ 测试失败: Bar {} segzs last_sure_pos 不匹配! Rust: {}, Python: {}",
                bar_idx, analyzer.szs_list.last_sure_pos, expect_pos
            ));
        }
    }
    if let Some(expect_seg_idx) = segzs_truth.segzs_last_seg_idx {
        if analyzer.szs_list.last_seg_idx as i64 != expect_seg_idx {
            return Err(format!(
                "❌ 测试失败: Bar {} segzs last_seg_idx 不匹配! Rust: {}, Python: {}",
                bar_idx, analyzer.szs_list.last_seg_idx, expect_seg_idx
            ));
        }
    }
    if let Some(expect_free_len) = segzs_truth.segzs_free_item_len {
        if analyzer.szs_list.free_item_lst.len() != expect_free_len {
            return Err(format!(
                "❌ 测试失败: Bar {} segzs free_item_lst.len 不匹配! Rust: {}, Python: {}",
                bar_idx,
                analyzer.szs_list.free_item_lst.len(),
                expect_free_len
            ));
        }
    }
    for (offset, truth) in segzs_truth.tail.iter().enumerate() {
        let rust_index = actual_count.checked_sub(offset + 1).ok_or_else(|| {
            format!(
                "❌ 测试失败: Bar {} Python 线段中枢尾部长度超过 Rust 数量",
                bar_idx
            )
        })?;
        let rust_segzs = segzs_list.get(rust_index).ok_or_else(|| {
            format!(
                "❌ 测试失败: Bar {} Rust 缺少尾部线段中枢 {}",
                bar_idx, rust_index
            )
        })?;
        compare_single_segzs_state(
            ctx,
            bar_idx,
            &tail_label("线段中枢", offset),
            rust_index,
            rust_segzs,
            truth,
        )?;
    }

    Ok(ComponentComparison {
        matches: true,
        actual_count,
        expected_count,
    })
}

pub fn compare_segbsp(
    analyzer: &ChanEngine,
    bar_idx: usize,
    segbsp_truth: &SegBSPStateRecord,
) -> Result<ComponentComparison, String> {
    let rust_infos = analyzer.seg_bsp_infos();
    validate_bsp_related_bsp1_entries(bar_idx, "线段级买卖点", &rust_infos, |info| {
        analyzer.seg_bsp_related_bsp1_info(info)
    })?;
    let relation_summary =
        bsp_relation_summary(&rust_infos, |info| analyzer.seg_bsp_related_bsp1_info(info));
    compare_relation_summary(
        bar_idx,
        "线段级买卖点",
        &relation_summary,
        segbsp_truth.relation_non1_count,
        segbsp_truth.relation_resolved_count,
        segbsp_truth.relation_missing_count,
        &segbsp_truth.relation_signature,
    )?;

    let actual_count = analyzer
        .context()
        .sbs_point_list
        .iter_ordered_infos()
        .count();
    let expected_count = segbsp_truth.segbsp_count;

    // last_sure_pos 对齐
    if analyzer.context().sbs_point_list.last_sure_pos as i64 != segbsp_truth.last_sure_pos {
        return Err(format!(
            "❌ 测试失败: Bar {} segbsp last_sure_pos不匹配! Rust: {}, Python: {}",
            bar_idx,
            analyzer.context().sbs_point_list.last_sure_pos,
            segbsp_truth.last_sure_pos
        ));
    }

    if actual_count != expected_count {
        // 避免噪声：数量不一致时直接返回不匹配
        return Ok(ComponentComparison {
            matches: false,
            actual_count,
            expected_count,
        });
    }

    if let Some(expected_seg_idx) = segbsp_truth.last_sure_seg_idx {
        if analyzer.context().sbs_point_list.last_sure_seg_idx as i64 != expected_seg_idx {
            return Err(format!(
                "❌ 测试失败: Bar {} segbsp last_sure_seg_idx不匹配! Rust: {}, Python: {}",
                bar_idx,
                analyzer.context().sbs_point_list.last_sure_seg_idx,
                expected_seg_idx
            ));
        }
    }

    for (offset, truth) in segbsp_truth.tail.iter().enumerate() {
        let rust_index = actual_count.checked_sub(offset + 1).ok_or_else(|| {
            format!(
                "❌ 测试失败: Bar {} Python 线段买卖点尾部长度超过 Rust 数量",
                bar_idx
            )
        })?;
        let info = rust_infos.get(rust_index).ok_or_else(|| {
            format!(
                "❌ 测试失败: Bar {} Rust 缺少尾部线段买卖点 {}",
                bar_idx, rust_index
            )
        })?;
        compare_single_segbsp_state(bar_idx, &tail_label("线段买卖点", offset), info, truth)?;
    }

    Ok(ComponentComparison {
        matches: true,
        actual_count,
        expected_count,
    })
}

/// 比较单个 KLC 尾部记录。
fn compare_single_klc_state(
    ctx: &AnalysisContext,
    bar_idx: usize,
    label: &str,
    rust_klc: &chan_core::CKLine,
    truth: &KlcTailRecord,
) -> Result<(), String> {
    if rust_klc.idx != truth.idx {
        return Err(format!(
            "❌ KLC比较失败: [Bar {}] {} 索引不匹配: Rust={}, Python={}",
            bar_idx, label, rust_klc.idx, truth.idx
        ));
    }
    if (rust_klc.high - truth.high).abs() > 0.001 {
        return Err(format!(
            "❌ KLC比较失败: [Bar {}] {} 高点不匹配: Rust={}, Python={}",
            bar_idx, label, rust_klc.high, truth.high
        ));
    }
    if (rust_klc.low - truth.low).abs() > 0.001 {
        return Err(format!(
            "❌ KLC比较失败: [Bar {}] {} 低点不匹配: Rust={}, Python={}",
            bar_idx, label, rust_klc.low, truth.low
        ));
    }
    let rust_dir = match rust_klc.direction {
        KLineCombineDir::Up => "UP",
        KLineCombineDir::Down => "DOWN",
        KLineCombineDir::Combine => "COMBINE",
        KLineCombineDir::Included => "INCLUDED",
    };
    if rust_dir != truth.dir {
        return Err(format!(
            "❌ KLC比较失败: [Bar {}] {} 方向不匹配: Rust={}, Python={}",
            bar_idx, label, rust_dir, truth.dir
        ));
    }
    let rust_fx = match rust_klc.fx_type {
        FxType::Top => "TOP",
        FxType::Bottom => "BOTTOM",
        FxType::Unknown => "NONE",
    };
    if rust_fx != truth.fx {
        return Err(format!(
            "❌ KLC比较失败: [Bar {}] {} 分型不匹配: Rust={}, Python={}",
            bar_idx, label, rust_fx, truth.fx
        ));
    }
    let rust_klu_count = rust_klc.klu_end_idx - rust_klc.klu_start_idx + 1;
    if rust_klu_count != truth.klu_count {
        return Err(format!(
            "❌ KLC比较失败: [Bar {}] {} klu_count 不匹配: Rust={}, Python={}",
            bar_idx, label, rust_klu_count, truth.klu_count
        ));
    }
    let (rust_start_ts, rust_end_ts) = klc_time_window_ns(ctx, rust_klc);
    let py_start_ts = super::test_utils::parse_datetime_str(&truth.start_dt)
        .map_err(|e| {
            format!(
                "❌ KLC比较失败: [Bar {}] {} 起始时间解析失败: {}",
                bar_idx, label, e
            )
        })?
        .timestamp_nanos_opt()
        .unwrap_or_default();
    let py_end_ts = super::test_utils::parse_datetime_str(&truth.end_dt)
        .map_err(|e| {
            format!(
                "❌ KLC比较失败: [Bar {}] {} 结束时间解析失败: {}",
                bar_idx, label, e
            )
        })?
        .timestamp_nanos_opt()
        .unwrap_or_default();
    if rust_start_ts != py_start_ts || rust_end_ts != py_end_ts {
        return Err(format!(
            "❌ KLC比较失败: [Bar {}] {} 时间窗口不匹配: Rust=({}, {}), Python=({}, {})",
            bar_idx, label, rust_start_ts, rust_end_ts, py_start_ts, py_end_ts
        ));
    }
    Ok(())
}

/// 解析逗号分隔的买卖点类型字符串。
fn parse_type_string(raw: Option<&str>) -> Vec<String> {
    raw.unwrap_or("")
        .split(',')
        .map(|item| item.trim())
        .filter(|item| !item.is_empty())
        .map(|item| item.to_string())
        .collect()
}

/// 比较单个中枢尾部记录。
fn compare_single_zs_state(
    ctx: &AnalysisContext,
    bar_idx: usize,
    label: &str,
    rust_zs: &chan_core::CZS<CBi>,
    truth: &ZsTailRecord,
) -> Result<(), String> {
    let rust_dir = match rust_zs.dir {
        Direction::Up => "UP",
        Direction::Down => "DOWN",
    };
    if rust_dir != truth.dir {
        return Err(format!(
            "❌ 测试失败: Bar {} {} 方向不匹配: Rust={}, Python={}",
            bar_idx, label, rust_dir, truth.dir
        ));
    }
    if rust_zs.begin_element_id != truth.idx || rust_zs.begin_element_id != truth.begin_bi_idx {
        return Err(format!(
            "❌ 测试失败: Bar {} {} begin_idx 不匹配: Rust={}, Python={}",
            bar_idx, label, rust_zs.begin_element_id, truth.begin_bi_idx
        ));
    }
    if rust_zs.end_element_id != truth.end_bi_idx {
        return Err(format!(
            "❌ 测试失败: Bar {} {} end_idx 不匹配: Rust={}, Python={}",
            bar_idx, label, rust_zs.end_element_id, truth.end_bi_idx
        ));
    }
    let rust_is_end = if rust_zs.bi_out_id.is_some() {
        "True"
    } else {
        "False"
    };
    if rust_is_end != truth.is_end {
        return Err(format!(
            "❌ 测试失败: Bar {} {} is_end 不匹配: Rust={}, Python={}",
            bar_idx, label, rust_is_end, truth.is_end
        ));
    }
    if (rust_zs.high - truth.high).abs() > 0.001
        || (rust_zs.low - truth.low).abs() > 0.001
        || (rust_zs.peak_high - truth.gg).abs() > 0.001
        || (rust_zs.peak_low - truth.dd).abs() > 0.001
    {
        return Err(format!(
            "❌ 测试失败: Bar {} {} 价格区间不匹配",
            bar_idx, label
        ));
    }
    if rust_zs.element_list.len() != truth.bi_count {
        return Err(format!(
            "❌ 测试失败: Bar {} {} bi_count 不匹配: Rust={}, Python={}",
            bar_idx,
            label,
            rust_zs.element_list.len(),
            truth.bi_count
        ));
    }
    let rust_list = rust_zs
        .element_list
        .iter()
        .map(|item| item.to_string())
        .collect::<Vec<_>>()
        .join(",");
    if truth.bi_idx_list.as_deref().unwrap_or("") != rust_list {
        return Err(format!(
            "❌ 测试失败: Bar {} {} bi_idx_list 不匹配: Rust={}, Python={}",
            bar_idx,
            label,
            rust_list,
            truth.bi_idx_list.as_deref().unwrap_or("")
        ));
    }
    if rust_zs.element_list.first().copied() != truth.first_bi_idx {
        return Err(format!(
            "❌ 测试失败: Bar {} {} first_bi_idx 不匹配: Rust={:?}, Python={:?}",
            bar_idx,
            label,
            rust_zs.element_list.first(),
            truth.first_bi_idx
        ));
    }
    if rust_zs.element_list.last().copied() != truth.last_bi_idx {
        return Err(format!(
            "❌ 测试失败: Bar {} {} last_bi_idx 不匹配: Rust={:?}, Python={:?}",
            bar_idx,
            label,
            rust_zs.element_list.last(),
            truth.last_bi_idx
        ));
    }
    if rust_zs.bi_in_id != truth.bi_in_idx || rust_zs.bi_out_id != truth.bi_out_idx {
        return Err(format!(
            "❌ 测试失败: Bar {} {} bi_in/bi_out 不匹配: Rust=({:?},{:?}) Python=({:?},{:?})",
            bar_idx, label, rust_zs.bi_in_id, rust_zs.bi_out_id, truth.bi_in_idx, truth.bi_out_idx
        ));
    }
    let rust_is_sure = if rust_zs.is_sure { "True" } else { "False" };
    if rust_is_sure != truth.is_sure {
        return Err(format!(
            "❌ 测试失败: Bar {} {} is_sure 不匹配: Rust={}, Python={}",
            bar_idx, label, rust_is_sure, truth.is_sure
        ));
    }
    if rust_zs.is_one_bi_zs(ctx) != truth.is_one_bi {
        return Err(format!(
            "❌ 测试失败: Bar {} {} is_one_bi 不匹配: Rust={}, Python={}",
            bar_idx,
            label,
            rust_zs.is_one_bi_zs(ctx),
            truth.is_one_bi
        ));
    }
    if rust_zs.sub_zs_lst.len() != truth.sub_zs_cnt {
        return Err(format!(
            "❌ 测试失败: Bar {} {} sub_zs_cnt 不匹配: Rust={}, Python={}",
            bar_idx,
            label,
            rust_zs.sub_zs_lst.len(),
            truth.sub_zs_cnt
        ));
    }
    Ok(())
}

/// 比较单个买卖点尾部记录。
fn compare_single_bsp_state(
    bar_idx: usize,
    label: &str,
    info: &BspInfo,
    truth: &BspTailRecord,
) -> Result<(), String> {
    if info.element != truth.element_idx || info.is_buy != truth.is_buy {
        return Err(format!(
            "❌ 测试失败: Bar {} {} 基本字段不匹配: Rust=({}, {}), Python=({}, {})",
            bar_idx, label, info.element, info.is_buy, truth.element_idx, truth.is_buy
        ));
    }
    let rust_types = normalized_rust_types(info);
    let truth_types = parse_type_string(truth.types.as_deref());
    if rust_types != truth_types {
        return Err(format!(
            "❌ 测试失败: Bar {} {} 类型集合不匹配",
            bar_idx, label
        ));
    }
    if info.relate_bsp1_element != truth.relate_bsp1_idx {
        return Err(format!(
            "❌ 测试失败: Bar {} {} relate_bsp1_idx 不匹配: Rust={:?}, Python={:?}",
            bar_idx, label, info.relate_bsp1_element, truth.relate_bsp1_idx
        ));
    }
    Ok(())
}

/// 比较单个线段的线段尾部记录。
fn compare_single_segseg_state(
    ctx: &AnalysisContext,
    bar_idx: usize,
    label: &str,
    rust_segseg: &CSeg<CSeg<CBi>>,
    truth: &SegSegTailRecord,
) -> Result<(), String> {
    if rust_segseg.id != truth.idx {
        return Err(format!(
            "❌ 测试失败: Bar {} {} 索引不匹配: Rust={}, Python={}",
            bar_idx, label, rust_segseg.id, truth.idx
        ));
    }
    let rust_dir = match rust_segseg.dir {
        Direction::Up => "UP",
        Direction::Down => "DOWN",
    };
    if rust_dir != truth.dir {
        return Err(format!(
            "❌ 测试失败: Bar {} {} 方向不匹配: Rust={}, Python={}",
            bar_idx, label, rust_dir, truth.dir
        ));
    }
    if (rust_segseg.high(ctx) - truth.high).abs() > 0.001
        || (rust_segseg.low(ctx) - truth.low).abs() > 0.001
    {
        return Err(format!(
            "❌ 测试失败: Bar {} {} 高低点不匹配",
            bar_idx, label
        ));
    }
    if rust_segseg.start_element_id != truth.start_seg_idx
        || rust_segseg.end_element_id != truth.end_seg_idx
    {
        return Err(format!(
            "❌ 测试失败: Bar {} {} 起止索引不匹配",
            bar_idx, label
        ));
    }
    let rust_is_sure = if rust_segseg.is_sure { "True" } else { "False" };
    if rust_is_sure != truth.is_sure {
        return Err(format!(
            "❌ 测试失败: Bar {} {} is_sure 不匹配: Rust={}, Python={}",
            bar_idx, label, rust_is_sure, truth.is_sure
        ));
    }
    if rust_segseg.parent_seg_idx != truth.parent_seg_idx
        || rust_segseg.next_idx != truth.next_idx
        || rust_segseg.zs_lst.len() != truth.zs_lst_count
    {
        return Err(format!(
            "❌ 测试失败: Bar {} {} 归属字段不匹配",
            bar_idx, label
        ));
    }
    let need_eigen = truth.eigen_dir.is_some()
        || truth.eigen_lv.is_some()
        || truth.eigen_ele0.is_some()
        || truth.eigen_ele1.is_some()
        || truth.eigen_ele1_gap.is_some()
        || truth.eigen_ele2.is_some()
        || truth.eigen_lst.is_some()
        || truth.eigen_last_evidence_idx.is_some();
    if need_eigen {
        let rust_fx = rust_segseg
            .eigen_fx
            .as_ref()
            .ok_or_else(|| format!("❌ 测试失败: Bar {} {} Rust 缺少 eigen_fx", bar_idx, label))?;
        let rust_dir = match rust_fx.dir {
            Direction::Up => "UP",
            Direction::Down => "DOWN",
        };
        let rust_lv = rust_fx.lv.to_string();
        if truth.eigen_dir.as_deref() != Some(rust_dir)
            || truth.eigen_lv.as_deref() != Some(rust_lv.as_str())
        {
            return Err(format!(
                "❌ 测试失败: Bar {} {} eigen 元字段不匹配",
                bar_idx, label
            ));
        }
        let ele_to_str = |ele_opt: &Option<CEigen<CSeg<CBi>>>| -> Option<String> {
            ele_opt.as_ref().map(|ele| {
                format!(
                    "{:?}",
                    (ele.start_index..=ele.end_index).collect::<Vec<_>>()
                )
            })
        };
        if ele_to_str(&rust_fx.ele[0]) != truth.eigen_ele0
            || ele_to_str(&rust_fx.ele[1]) != truth.eigen_ele1
            || rust_fx.ele[1].as_ref().map(|e| e.gap) != truth.eigen_ele1_gap
            || ele_to_str(&rust_fx.ele[2]) != truth.eigen_ele2
        {
            return Err(format!(
                "❌ 测试失败: Bar {} {} eigen 元素不匹配",
                bar_idx, label
            ));
        }
        let rust_lst = if rust_fx.lst.is_empty() {
            "[]".to_string()
        } else {
            format!("{:?}", rust_fx.lst)
        };
        if truth.eigen_lst.as_deref() != Some(rust_lst.as_str())
            || rust_fx.last_evidence_bi.map(|v| v.to_string()) != truth.eigen_last_evidence_idx
        {
            return Err(format!(
                "❌ 测试失败: Bar {} {} eigen 列表不匹配",
                bar_idx, label
            ));
        }
    }
    Ok(())
}

/// 比较单个线段中枢尾部记录。
fn compare_single_segzs_state(
    ctx: &AnalysisContext,
    bar_idx: usize,
    label: &str,
    rust_index: usize,
    rust_segzs: &chan_core::CZS<CSeg<CBi>>,
    truth: &SegZsTailRecord,
) -> Result<(), String> {
    let rust_dir = match rust_segzs.dir {
        Direction::Up => "UP",
        Direction::Down => "DOWN",
    };
    if truth.dir != rust_dir
        || truth.idx != rust_index
        || truth.begin_idx != rust_segzs.begin_element_id
        || truth.end_idx != rust_segzs.end_element_id
    {
        return Err(format!(
            "❌ 测试失败: Bar {} {} 基本字段不匹配",
            bar_idx, label
        ));
    }
    if (rust_segzs.high - truth.zg).abs() > 0.001
        || (rust_segzs.low - truth.zd).abs() > 0.001
        || (rust_segzs.peak_high - truth.gg).abs() > 0.001
        || (rust_segzs.peak_low - truth.dd).abs() > 0.001
    {
        return Err(format!(
            "❌ 测试失败: Bar {} {} 价格区间不匹配",
            bar_idx, label
        ));
    }
    if rust_segzs.element_list.first().copied() != truth.first_seg_idx
        || rust_segzs.element_list.last().copied() != truth.last_seg_idx
        || rust_segzs.element_list.len() != truth.seg_count
    {
        return Err(format!(
            "❌ 测试失败: Bar {} {} element_list 不匹配",
            bar_idx, label
        ));
    }
    let rust_list = rust_segzs
        .element_list
        .iter()
        .map(|item| item.to_string())
        .collect::<Vec<_>>()
        .join(",");
    if truth.seg_idx_list.as_deref().unwrap_or("") != rust_list {
        return Err(format!(
            "❌ 测试失败: Bar {} {} seg_idx_list 不匹配",
            bar_idx, label
        ));
    }
    if rust_segzs.bi_in_id != truth.seg_in_idx
        || rust_segzs.bi_out_id != truth.seg_out_idx
        || rust_segzs.is_sure != truth.is_sure
        || rust_segzs.is_one_bi_zs(ctx) != truth.is_one_seg
        || rust_segzs.sub_zs_lst.len() != truth.sub_zs_cnt
        || rust_segzs.bi_out_id.is_some() != truth.is_end
    {
        return Err(format!(
            "❌ 测试失败: Bar {} {} 状态字段不匹配",
            bar_idx, label
        ));
    }
    Ok(())
}

/// 比较单个线段买卖点尾部记录。
fn compare_single_segbsp_state(
    bar_idx: usize,
    label: &str,
    info: &BspInfo,
    truth: &SegBspTailRecord,
) -> Result<(), String> {
    if info.element != truth.element_idx || info.is_buy != truth.is_buy {
        return Err(format!(
            "❌ 测试失败: Bar {} {} 基本字段不匹配",
            bar_idx, label
        ));
    }
    let rust_types = normalized_rust_types(info);
    let truth_types = parse_type_string(truth.types.as_deref());
    if rust_types != truth_types || info.relate_bsp1_element != truth.relate_bsp1_idx {
        return Err(format!(
            "❌ 测试失败: Bar {} {} 类型或关联字段不匹配",
            bar_idx, label
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn compare_bi_state_safe(
    ctx: &AnalysisContext,
    label: &str,
    bar_idx: usize,
    rust_bi_opt: Option<&CBi>,
    truth_idx_opt: Option<usize>,
    truth_dir_opt: Option<&str>,
    truth_high_opt: Option<f64>,
    truth_low_opt: Option<f64>,
    truth_start_klc_idx_opt: Option<usize>,
    truth_end_klc_idx_opt: Option<usize>,
    truth_is_sure_opt: Option<&str>,
    truth_seg_idx_opt: Option<usize>, // 笔所在线段索引
    truth_next_idx_opt: Option<usize>,
    truth_parent_seg_idx_opt: Option<usize>,
    truth_sure_end_cnt_opt: Option<usize>,
) -> Result<(), String> {
    // --- 检查1: 存在性不匹配 ---
    if rust_bi_opt.is_none() {
        // 如果Rust没有笔，Python也不应该有笔
        if truth_idx_opt.is_some() {
            return Err(format!(
                "❌ 测试失败: [Bar {}] {}: Rust Bi 为空但Python有笔 ({:?})",
                bar_idx, label, truth_idx_opt
            ));
        }
        // 如果两者都为None，比较成功
        return Ok(());
    } else {
        // 如果Rust有笔，Python也必须有笔
        if truth_idx_opt.is_none() {
            return Err(format!(
                "❌ 测试失败: [Bar {}] {}: Rust有笔但Python没有",
                bar_idx, label
            ));
        }
        // 只有两者都存在时，才进行详细比较
    }

    // --- 检查2: 详细比较 (两者都存在) ---
    let rust_bi = rust_bi_opt.unwrap(); // 安全解包
    let truth_idx = truth_idx_opt.unwrap();

    // 索引比较
    if rust_bi.idx != truth_idx {
        return Err(format!(
            "❌ 测试失败: [Bar {}] {}: 笔索引不匹配: Rust={}, Python={}",
            bar_idx, label, rust_bi.idx, truth_idx
        ));
    }

    // 方向比较
    let truth_dir_enum_opt = truth_dir_opt.and_then(string_to_direction);
    if Some(rust_bi.direction) != truth_dir_enum_opt {
        return Err(format!(
            "❌ 测试失败: [Bar {}] {}: 笔方向不匹配: Rust={:?}, Python={:?}",
            bar_idx, label, rust_bi.direction, truth_dir_opt
        ));
    }

    // next_idx 比较
    if let Some(truth_next) = truth_next_idx_opt {
        let rust_next = rust_bi.next_idx();
        if rust_next != Some(truth_next) {
            return Err(format!(
                "❌ 测试失败: [Bar {}] {}: next_idx 不匹配: Rust={:?}, Python={}",
                bar_idx, label, rust_next, truth_next
            ));
        }
    }

    // 高点比较
    if let Some(truth_high) = truth_high_opt {
        let rust_high = rust_bi.high(ctx);
        if (rust_high - truth_high).abs() > 0.001 {
            return Err(format!(
                "❌ 测试失败: [Bar {}] {}: 笔高点不匹配: Rust={}, Python={}",
                bar_idx, label, rust_high, truth_high
            ));
        }
    }

    // 低点比较
    if let Some(truth_low) = truth_low_opt {
        let rust_low = rust_bi.low(ctx);
        if (rust_low - truth_low).abs() > 0.001 {
            return Err(format!(
                "❌ 测试失败: [Bar {}] {}: 笔低点不匹配: Rust={}, Python={}",
                bar_idx, label, rust_low, truth_low
            ));
        }
    }

    // 起始KLC索引比较
    if let Some(truth_start_klc_idx) = truth_start_klc_idx_opt {
        if rust_bi.begin_klc_idx != truth_start_klc_idx {
            return Err(format!(
                "❌ 测试失败: [Bar {}] {}: 笔起始KLC索引不匹配: Rust={}, Python={}",
                bar_idx, label, rust_bi.begin_klc_idx, truth_start_klc_idx
            ));
        }
    }

    // 结束KLC索引比较
    if let Some(truth_end_klc_idx) = truth_end_klc_idx_opt {
        if rust_bi.end_klc_idx != truth_end_klc_idx {
            return Err(format!(
                "❌ 测试失败: [Bar {}] {}: 笔结束KLC索引不匹配: Rust={}, Python={}",
                bar_idx, label, rust_bi.end_klc_idx, truth_end_klc_idx
            ));
        }
    }

    // 确定性比较
    if let Some(truth_is_sure_str) = truth_is_sure_opt {
        let truth_is_sure = parse_bool_from_str(truth_is_sure_str);
        if rust_bi.is_sure != truth_is_sure {
            return Err(format!(
                "❌ 测试失败: [Bar {}] {}: 笔确定性不匹配: Rust={}, Python={}",
                bar_idx, label, rust_bi.is_sure, truth_is_sure_str
            ));
        }
    }

    // 笔所在线段索引比较
    if let Some(truth_seg_idx) = truth_seg_idx_opt {
        if let Some(rust_seg_idx) = rust_bi.seg_idx {
            if rust_seg_idx != truth_seg_idx {
                return Err(format!(
                    "❌ 测试失败: [Bar {}] {}: 笔所在线段索引不匹配: Rust={}, Python={}",
                    bar_idx, label, rust_seg_idx, truth_seg_idx
                ));
            }
        } else {
            return Err(format!(
                "❌ 测试失败: [Bar {}] {}: Rust笔没有所在线段索引，但Python有 ({})",
                bar_idx, label, truth_seg_idx
            ));
        }
    }

    // 父线段索引比较
    if let Some(truth_parent_seg_idx) = truth_parent_seg_idx_opt {
        match rust_bi.parent_seg_idx {
            Some(rust_parent) => {
                if rust_parent != truth_parent_seg_idx {
                    return Err(format!(
                        "❌ 测试失败: [Bar {}] {}: 笔 parent_seg_idx 不匹配: Rust={}, Python={}",
                        bar_idx, label, rust_parent, truth_parent_seg_idx
                    ));
                }
            }
            None => {
                return Err(format!(
                    "❌ 测试失败: [Bar {}] {}: Rust笔缺少 parent_seg_idx, Python={}",
                    bar_idx, label, truth_parent_seg_idx
                ));
            }
        }
    }

    // sure_end 数量比较
    if let Some(truth_sure_end_cnt) = truth_sure_end_cnt_opt {
        let rust_cnt = rust_bi.sure_end.len();
        if rust_cnt != truth_sure_end_cnt {
            return Err(format!(
                "❌ 测试失败: [Bar {}] {}: 笔 sure_end 数量不匹配: Rust={}, Python={}",
                bar_idx, label, rust_cnt, truth_sure_end_cnt
            ));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::chan_core::domain::structs::{BspTypeSet, Features};

    fn info(element: usize, types: &[BSPointType], relate: Option<usize>) -> BspInfo {
        BspInfo {
            element,
            klu_idx: element,
            is_buy: true,
            is_segbsp: false,
            types: BspTypeSet::from_slice(types),
            relate_bsp1_element: relate,
            features: Features::default(),
            is_target: true,
        }
    }

    #[test]
    fn bsp_relation_guard_allows_non_t1_without_related_bsp1() {
        let target = info(10, &[BSPointType::T2], None);
        validate_bsp_related_bsp1_entries(42, "笔级买卖点", &[target], |_| None)
            .expect("Python 真值允许首段非 1 类 BSP 缺少 relate_bsp1");
    }

    #[test]
    fn bsp_relation_guard_rejects_unresolvable_related_bsp1() {
        let target = info(10, &[BSPointType::T2S], Some(3));
        let err = validate_bsp_related_bsp1_entries(42, "笔级买卖点", &[target], |_| None)
            .expect_err("relate_bsp1 无法解析为 1 类时必须失败");

        assert!(
            err.contains("无法解析为一类买卖点"),
            "错误信息应说明关联不可解析，实际: {err}"
        );
    }

    #[test]
    fn bsp_relation_guard_rejects_related_non_t1_point() {
        let target = info(10, &[BSPointType::T3A], Some(3));
        let related = info(3, &[BSPointType::T2], Some(1));
        let err = validate_bsp_related_bsp1_entries(42, "笔级买卖点", &[target], |_| {
            Some(related.clone())
        })
        .expect_err("relate_bsp1 解析结果不是 1 类时必须失败");

        assert!(
            err.contains("不是 1 类/1p"),
            "错误信息应说明关联结果类型错误，实际: {err}"
        );
    }

    #[test]
    fn bsp_relation_guard_accepts_related_t1_point() {
        let target = info(10, &[BSPointType::T2, BSPointType::T3B], Some(3));
        let related = info(3, &[BSPointType::T1], None);

        validate_bsp_related_bsp1_entries(42, "笔级买卖点", &[target], |_| {
            Some(related.clone())
        })
        .expect("非 1 类 BSP 可解析到 1 类/1p 时应通过");
    }

    #[test]
    fn bsp_relation_summary_signature_tracks_all_non_t1_relations() {
        let target_a = info(10, &[BSPointType::T2], Some(3));
        let target_b = info(12, &[BSPointType::T2, BSPointType::T3B], Some(5));
        let related_a = info(3, &[BSPointType::T1], None);
        let related_b = info(5, &[BSPointType::T1P], None);
        let infos = vec![related_a.clone(), target_a, related_b.clone(), target_b];

        let summary = bsp_relation_summary(&infos, |target| match target.element {
            10 => Some(related_a.clone()),
            12 => Some(related_b.clone()),
            _ => None,
        });

        assert_eq!(summary.non1_count, 2);
        assert_eq!(summary.resolved_count, 2);
        assert_eq!(summary.missing_count, 0);
        assert_eq!(summary.signature, "db6312e9d914dc14");
    }
}

#[allow(clippy::too_many_arguments)]
pub fn compare_seg_state_safe(
    ctx: &AnalysisContext,
    label: &str,
    bar_idx: usize,
    rust_seg_opt: Option<&CSeg<CBi>>,
    truth_idx_opt: Option<usize>,
    truth_dir_opt: Option<&str>,
    truth_high_opt: Option<f64>,
    truth_low_opt: Option<f64>,
    truth_start_bi_idx_opt: Option<usize>,
    truth_end_bi_idx_opt: Option<usize>,
    truth_is_sure_opt: Option<&str>,
    truth_start_k_idx_opt: Option<usize>,
    truth_end_k_idx_opt: Option<usize>,
    truth_seg_seg_idx_opt: Option<usize>, // 线段所在的线段索引
    truth_zs_lst_count_opt: Option<i64>,  // 新增：线段中的中枢列表数量
    truth_parent_seg_idx_opt: Option<usize>,
    _truth_next_idx_opt: Option<usize>,
    truth_eigen_dir_opt: Option<&str>,
    truth_eigen_lv_opt: Option<&str>,
    truth_eigen_ele0_opt: Option<&str>,
    truth_eigen_ele1_opt: Option<&str>,
    truth_eigen_ele1_gap_opt: Option<bool>,
    truth_eigen_ele2_opt: Option<&str>,
    truth_eigen_lst_opt: Option<&str>,
    truth_eigen_last_evidence_opt: Option<&str>,
) -> Result<(), String> {
    // --- 检查1: 存在性不匹配 ---
    if rust_seg_opt.is_none() {
        // 如果Rust没有线段，Python也不应该有线段
        if truth_idx_opt.is_some() {
            return Err(format!(
                "❌ 测试失败: [Bar {}] {}: Rust线段为空但Python有线段 ({:?})",
                bar_idx, label, truth_idx_opt
            ));
        }
        // 如果两者都为None，比较成功
        return Ok(());
    } else {
        // 如果Rust有线段，Python也必须有线段
        if truth_idx_opt.is_none() {
            return Err(format!(
                "❌ 测试失败: [Bar {}] {}: Rust有线段但Python没有",
                bar_idx, label
            ));
        }
        // 只有两者都存在时，才进行详细比较
    }

    // --- 检查2: 详细比较 (两者都存在) ---
    let rust_seg = rust_seg_opt.unwrap(); // 安全解包
    let truth_idx = truth_idx_opt.unwrap();

    // 索引比较
    if rust_seg.id != truth_idx as usize {
        return Err(format!(
            "❌ 测试失败: [Bar {}] {}: 线段索引不匹配: Rust={}, Python={}",
            bar_idx, label, rust_seg.id, truth_idx
        ));
    }

    // 方向比较
    let truth_dir_enum_opt = truth_dir_opt.and_then(string_to_direction);
    if Some(rust_seg.dir) != truth_dir_enum_opt {
        return Err(format!(
            "❌ 测试失败: [Bar {}] {}: 线段方向不匹配: Rust={:?}, Python={:?}",
            bar_idx, label, rust_seg.dir, truth_dir_opt
        ));
    }

    // 高点比较
    if let Some(truth_high) = truth_high_opt {
        let rust_high = rust_seg.high(ctx);
        if (rust_high - truth_high).abs() > 0.001 {
            let end_idx = rust_seg.end_element_id;
            let mut rust_end_desc = format!("end_idx={} active_len={}", end_idx, ctx.bis_len());
            if let Some(bi) = ctx.bis.get(end_idx) {
                rust_end_desc.push_str(&format!(
                    " active_end_klc={} active_end_high={}",
                    bi.end_klc_idx,
                    bi.high(ctx)
                ));
                if let Ok(klc) = ctx.get_kline(bi.end_klc_idx) {
                    rust_end_desc.push_str(&format!(" active_end_klc_high={}", klc.high));
                }
            } else {
                rust_end_desc.push_str(&format!(
                    " end_bi_not_active seg_start_element_id={} seg_end_element_id={} seg_dir={:?}",
                    rust_seg.start_element_id, rust_seg.end_element_id, rust_seg.dir
                ));
            }
            return Err(format!(
                "❌ 测试失败: [Bar {}] {}: 线段高点不匹配: Rust={}, Python={} ({})",
                bar_idx, label, rust_high, truth_high, rust_end_desc
            ));
        }
    }

    // 低点比较
    if let Some(truth_low) = truth_low_opt {
        let rust_low = rust_seg.low(ctx);
        if (rust_low - truth_low).abs() > 0.001 {
            return Err(format!(
                "❌ 测试失败: [Bar {}] {}: 线段低点不匹配: Rust={}, Python={}",
                bar_idx, label, rust_low, truth_low
            ));
        }
    }

    // 起始笔索引比较
    if let Some(truth_start_bi_idx) = truth_start_bi_idx_opt {
        if rust_seg.start_element_id != truth_start_bi_idx as usize {
            return Err(format!(
                "❌ 测试失败: [Bar {}] {}: 线段起始笔索引不匹配: Rust={}, Python={}",
                bar_idx, label, rust_seg.start_element_id, truth_start_bi_idx
            ));
        }
    }

    // 结束笔索引比较
    if let Some(truth_end_bi_idx) = truth_end_bi_idx_opt {
        if rust_seg.end_element_id != truth_end_bi_idx as usize {
            return Err(format!(
                "❌ 测试失败: [Bar {}] {}: 线段结束笔索引不匹配: Rust={}, Python={}",
                bar_idx, label, rust_seg.end_element_id, truth_end_bi_idx
            ));
        }
    }

    // 确定性比较
    if let Some(truth_is_sure_str) = truth_is_sure_opt {
        let truth_is_sure = parse_bool_from_str(truth_is_sure_str);
        if rust_seg.is_sure != truth_is_sure {
            return Err(format!(
                "❌ 测试失败: [Bar {}] {}: 线段确定性不匹配: Rust={}, Python={}",
                bar_idx, label, rust_seg.is_sure, truth_is_sure_str
            ));
        }
    }

    // K线索引比较
    if let Some(truth_start_k_idx) = truth_start_k_idx_opt {
        // 测试只使用正式笔列表；若线段端点引用的是内部尾笔缓存，不在测试层展开该实现细节。
        if let Some(start_element) = ctx.bis.get(rust_seg.start_element_id) {
            let rust_start_k_idx = start_element.begin_klc_idx;
            if rust_start_k_idx != truth_start_k_idx as usize {
                return Err(format!(
                    "❌ 测试失败: [Bar {}] {}: 线段起始K线索引不匹配: Rust={}, Python={}",
                    bar_idx, label, rust_start_k_idx, truth_start_k_idx
                ));
            }
        }
    }

    if let Some(truth_end_k_idx) = truth_end_k_idx_opt {
        // 测试只使用正式笔列表；若线段端点引用的是内部尾笔缓存，不在测试层展开该实现细节。
        if let Some(end_element) = ctx.bis.get(rust_seg.end_element_id) {
            let rust_end_k_idx = end_element.end_klc_idx;
            if rust_end_k_idx != truth_end_k_idx as usize {
                return Err(format!(
                    "❌ 测试失败: [Bar {}] {}: 线段结束K线索引不匹配: Rust={}, Python={}",
                    bar_idx, label, rust_end_k_idx, truth_end_k_idx
                ));
            }
        }
    }

    // 父线段索引比较（Python: parent_seg_idx）
    if let Some(truth_parent_seg_idx) = truth_parent_seg_idx_opt {
        match rust_seg.get_parent_seg_idx() {
            Some(rust_parent_idx) => {
                if rust_parent_idx != truth_parent_seg_idx {
                    return Err(format!(
                        "❌ 测试失败: [Bar {}] {}: parent_seg_idx 不匹配: Rust={}, Python={}",
                        bar_idx, label, rust_parent_idx, truth_parent_seg_idx
                    ));
                }
            }
            None => {
                return Err(format!(
                    "❌ 测试失败: [Bar {}] {}: Rust 缺少 parent_seg_idx，但 Python 为 {}",
                    bar_idx, label, truth_parent_seg_idx
                ));
            }
        }
    }

    // 线段所在的线段索引比较
    if let Some(truth_seg_seg_idx) = truth_seg_seg_idx_opt {
        if let Some(rust_seg_seg_idx) = rust_seg.seg_idx {
            if rust_seg_seg_idx != truth_seg_seg_idx {
                return Err(format!(
                    "❌ 测试失败: [Bar {}] {}: 线段所在的线段索引不匹配: Rust={}, Python={}",
                    bar_idx, label, rust_seg_seg_idx, truth_seg_seg_idx
                ));
            }
        } else {
            return Err(format!(
                "❌ 测试失败: [Bar {}] {}: Rust线段没有所在线段索引，但Python有 ({})",
                bar_idx, label, truth_seg_seg_idx
            ));
        }
    }

    // 中枢数量比较
    if let Some(truth_zs_count) = truth_zs_lst_count_opt {
        let rust_zs_count = rust_seg.zs_lst.len() as i64;
        if rust_zs_count != truth_zs_count {
            return Err(format!(
                "❌ 测试失败: [Bar {}] {}: 线段中枢数量不匹配: Rust={}, Python={}",
                bar_idx, label, rust_zs_count, truth_zs_count
            ));
        }
    }

    // 分形 (eigen_fx) 比对
    let need_eigen_compare = truth_eigen_dir_opt.is_some()
        || truth_eigen_lv_opt.is_some()
        || truth_eigen_ele0_opt.is_some()
        || truth_eigen_ele1_opt.is_some()
        || truth_eigen_ele1_gap_opt.is_some()
        || truth_eigen_ele2_opt.is_some()
        || truth_eigen_lst_opt.is_some()
        || truth_eigen_last_evidence_opt.is_some();

    if need_eigen_compare {
        let rust_fx = rust_seg.eigen_fx.as_ref().ok_or_else(|| {
            format!(
                "❌ 测试失败: [Bar {}] {}: Python 期望 eigen_fx，但 Rust 为空",
                bar_idx, label
            )
        })?;

        let rust_dir_str = match rust_fx.dir {
            Direction::Up => "UP",
            Direction::Down => "DOWN",
        };
        if let Some(py_dir) = truth_eigen_dir_opt {
            if rust_dir_str != py_dir {
                return Err(format!(
                    "❌ 测试失败: [Bar {}] {}: eigen_dir 不匹配: Rust={} Python={}",
                    bar_idx, label, rust_dir_str, py_dir
                ));
            }
        }

        let rust_lv_str = rust_fx.lv.to_string();
        if let Some(py_lv) = truth_eigen_lv_opt {
            if rust_lv_str != py_lv {
                return Err(format!(
                    "❌ 测试失败: [Bar {}] {}: eigen_lv 不匹配: Rust={} Python={}",
                    bar_idx, label, rust_lv_str, py_lv
                ));
            }
        }

        let ele_to_str = |ele_opt: &Option<CEigen<CBi>>| -> Option<String> {
            ele_opt.as_ref().map(|ele| {
                let v: Vec<_> = (ele.start_index..=ele.end_index).collect();
                format!("{:?}", v)
            })
        };

        let rust_ele0 = ele_to_str(&rust_fx.ele[0]);
        if let Some(py_ele0) = truth_eigen_ele0_opt {
            if rust_ele0.as_deref() != Some(py_ele0) {
                return Err(format!(
                    "❌ 测试失败: [Bar {}] {}: eigen_ele0_idx 不匹配: Rust={:?} Python={}",
                    bar_idx, label, rust_ele0, py_ele0
                ));
            }
        }

        let rust_ele1 = ele_to_str(&rust_fx.ele[1]);
        if let Some(py_ele1) = truth_eigen_ele1_opt {
            if rust_ele1.as_deref() != Some(py_ele1) {
                return Err(format!(
                    "❌ 测试失败: [Bar {}] {}: eigen_ele1_idx 不匹配: Rust={:?} Python={}",
                    bar_idx, label, rust_ele1, py_ele1
                ));
            }
        }

        let rust_ele1_gap = rust_fx.ele[1].as_ref().map(|e| e.gap);
        if let Some(py_gap) = truth_eigen_ele1_gap_opt {
            if rust_ele1_gap != Some(py_gap) {
                return Err(format!(
                    "❌ 测试失败: [Bar {}] {}: eigen_ele1_gap 不匹配: Rust={:?} Python={}",
                    bar_idx, label, rust_ele1_gap, py_gap
                ));
            }
        }

        let rust_ele2 = ele_to_str(&rust_fx.ele[2]);
        if let Some(py_ele2) = truth_eigen_ele2_opt {
            if rust_ele2.as_deref() != Some(py_ele2) {
                return Err(format!(
                    "❌ 测试失败: [Bar {}] {}: eigen_ele2_idx 不匹配: Rust={:?} Python={}",
                    bar_idx, label, rust_ele2, py_ele2
                ));
            }
        }

        let rust_lst_str = if rust_fx.lst.is_empty() {
            "[]".to_string()
        } else {
            format!("{:?}", rust_fx.lst)
        };
        if let Some(py_lst) = truth_eigen_lst_opt {
            if rust_lst_str != py_lst {
                return Err(format!(
                    "❌ 测试失败: [Bar {}] {}: eigen_lst_idx 不匹配: Rust={} Python={}",
                    bar_idx, label, rust_lst_str, py_lst
                ));
            }
        }

        let rust_last_evidence = rust_fx.last_evidence_bi.map(|v| v.to_string());
        if let Some(py_last) = truth_eigen_last_evidence_opt {
            if rust_last_evidence.as_deref() != Some(py_last) {
                return Err(format!(
                    "❌ 测试失败: [Bar {}] {}: eigen_last_evidence_idx 不匹配: Rust={:?} Python={}",
                    bar_idx, label, rust_last_evidence, py_last
                ));
            }
        }
    }

    Ok(())
}
