// 引擎级快照比较：把顶层字段、子快照与 K 线比较拆开，便于顺着层级阅读。
use super::*;

mod child_snapshots;
mod kline;
mod state_fields;

/// 比较两个引擎快照。
pub(crate) fn compare_engine_snapshots(
    lhs: &EngineSnapshot,
    rhs: &EngineSnapshot,
) -> Option<String> {
    try_compare!(state_fields::compare_engine_head(lhs, rhs));
    try_compare!(kline::compare_kline_snapshot(&lhs.klc, &rhs.klc));
    try_compare!(child_snapshots::compare_engine_child_snapshots(lhs, rhs));
    state_fields::compare_engine_tail(lhs, rhs)
}
