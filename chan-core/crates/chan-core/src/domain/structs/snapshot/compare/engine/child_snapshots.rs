// 引擎快照子对象比较：集中处理笔、线段、中枢、指标与买卖点快照。
use super::super::*;
use crate::domain::structs::snapshot::compare::{bi_seg, metrics_bsp, zs};

/// 比较引擎快照中挂载的各类子快照。
pub(super) fn compare_engine_child_snapshots(
    lhs: &EngineSnapshot,
    rhs: &EngineSnapshot,
) -> Option<String> {
    try_compare!(compare_option(
        "bi_snapshot",
        lhs.bi_snapshot(),
        rhs.bi_snapshot(),
        bi_seg::compare_bi_snapshot,
    ));
    try_compare!(compare_option(
        "seg_snapshot",
        lhs.seg_snapshot(),
        rhs.seg_snapshot(),
        bi_seg::compare_seg_snapshot_bi,
    ));
    try_compare!(compare_option(
        "segseg_snapshot",
        lhs.segseg_snapshot(),
        rhs.segseg_snapshot(),
        bi_seg::compare_seg_snapshot_seg,
    ));
    try_compare!(compare_option(
        "bzs_snapshot",
        lhs.bzs_snapshot(),
        rhs.bzs_snapshot(),
        zs::compare_zs_snapshot,
    ));
    try_compare!(compare_option(
        "szs_snapshot",
        lhs.szs_snapshot(),
        rhs.szs_snapshot(),
        zs::compare_zs_snapshot,
    ));
    try_compare!(metrics_bsp::compare_metric_snapshot(
        &lhs.metric,
        &rhs.metric
    ));
    try_compare!(compare_option(
        "bbs_snapshot",
        lhs.bbs_snapshot(),
        rhs.bbs_snapshot(),
        metrics_bsp::compare_bsp_snapshot,
    ));
    compare_option(
        "sbs_snapshot",
        lhs.sbs_snapshot(),
        rhs.sbs_snapshot(),
        metrics_bsp::compare_bsp_snapshot,
    )
}
