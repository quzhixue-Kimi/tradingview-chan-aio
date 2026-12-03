// 指标与 BSP 快照比较模块根：把指标尾部与买卖点快照拆开，便于按对象查找。
mod bsp;
mod metric;

/// 比较指标快照。
pub(super) fn compare_metric_snapshot(
    lhs: &crate::domain::structs::snapshot::MetricSnapshot,
    rhs: &crate::domain::structs::snapshot::MetricSnapshot,
) -> Option<String> {
    metric::compare_metric_snapshot(lhs, rhs)
}

/// 比较 BSP 列表快照。
pub(super) fn compare_bsp_snapshot(
    lhs: &crate::domain::structs::snapshot::BspListSnapshot,
    rhs: &crate::domain::structs::snapshot::BspListSnapshot,
) -> Option<String> {
    bsp::compare_bsp_snapshot(lhs, rhs)
}
