// 指标快照比较：集中处理 MACD/BOLL/趋势尾/RSI/KDJ 的结构比对。
use super::super::*;

/// 比较指标快照。
pub(super) fn compare_metric_snapshot(
    lhs: &MetricSnapshot,
    rhs: &MetricSnapshot,
) -> Option<String> {
    try_compare!(compare_option(
        "metric.macd_tail",
        lhs.macd_tail.as_ref(),
        rhs.macd_tail.as_ref(),
        |a, b| {
            check_eq!(a.len == b.len, "MACD tail len mismatch");
            None
        },
    ));
    try_compare!(compare_option(
        "metric.boll_tail",
        lhs.boll_tail.as_ref(),
        rhs.boll_tail.as_ref(),
        |a, b| {
            check_eq!(
                a.window == b.window && a.len_before == b.len_before,
                "BOLL tail meta mismatch"
            );
            None
        },
    ));
    check_eq!(
        lhs.trend_tails.len() == rhs.trend_tails.len(),
        "Trend tail count mismatch"
    );
    for (a, b) in lhs.trend_tails.iter().zip(rhs.trend_tails.iter()) {
        check_eq!(
            a.trend_type == b.trend_type
                && a.t == b.t
                && a.len_before == b.len_before
                && a.dropped_head == b.dropped_head,
            "Trend tail entry mismatch"
        );
    }
    try_compare!(compare_option(
        "metric.rsi_tail",
        lhs.rsi_tail.as_ref(),
        rhs.rsi_tail.as_ref(),
        |a, b| {
            check_eq!(a.len == b.len, "RSI tail len mismatch");
            None
        },
    ));
    try_compare!(compare_option(
        "metric.kdj_tail",
        lhs.kdj_tail.as_ref(),
        rhs.kdj_tail.as_ref(),
        |a, b| {
            check_eq!(
                a.period == b.period && a.len_before == b.len_before,
                "KDJ tail meta mismatch"
            );
            check_eq!(
                float_eq(a.pre_kdj.k, b.pre_kdj.k)
                    && float_eq(a.pre_kdj.d, b.pre_kdj.d)
                    && float_eq(a.pre_kdj.j, b.pre_kdj.j),
                "KDJ pre_kdj mismatch"
            );
            None
        },
    ));
    None
}
