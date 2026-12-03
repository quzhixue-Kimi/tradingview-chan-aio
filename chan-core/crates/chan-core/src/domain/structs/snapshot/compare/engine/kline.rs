// K 线快照比较：集中处理合并 K 快照与最后一根合并 K 的结构比对。
use super::super::*;

/// 比较 K 线快照。
pub(super) fn compare_kline_snapshot(lhs: &KLineSnapshot, rhs: &KLineSnapshot) -> Option<String> {
    check_eq!(
        lhs.klcs_len == rhs.klcs_len,
        "kline_snapshot len {} vs {}",
        lhs.klcs_len,
        rhs.klcs_len
    );
    check_eq!(
        lhs.prev_fx_type == rhs.prev_fx_type,
        "kline_snapshot prev_fx mismatch"
    );
    compare_option(
        "kline_snapshot.last",
        lhs.last_klc.as_ref(),
        rhs.last_klc.as_ref(),
        compare_ckline,
    )
}

/// 比较单条合并 K 线。
fn compare_ckline(lhs: &CKLine, rhs: &CKLine) -> Option<String> {
    check_eq!(
        lhs.is_extreme == rhs.is_extreme,
        "ckline extreme flag mismatch"
    );
    check_eq!(lhs.idx == rhs.idx, "ckline idx {} vs {}", lhs.idx, rhs.idx);
    check_eq!(
        lhs.freq.to_kl_type() == rhs.freq.to_kl_type(),
        "ckline kl_type mismatch"
    );
    check_eq!(
        lhs.time_begin == rhs.time_begin && lhs.time_end == rhs.time_end,
        "ckline time mismatch"
    );
    check_eq!(
        float_eq(lhs.high, rhs.high) && float_eq(lhs.low, rhs.low),
        "ckline price mismatch"
    );
    check_eq!(
        lhs.direction == rhs.direction && lhs.fx_type == rhs.fx_type,
        "ckline direction/fx mismatch"
    );
    check_eq!(
        lhs.klu_start_idx == rhs.klu_start_idx && lhs.klu_end_idx == rhs.klu_end_idx,
        "ckline klu range mismatch"
    );
    None
}
