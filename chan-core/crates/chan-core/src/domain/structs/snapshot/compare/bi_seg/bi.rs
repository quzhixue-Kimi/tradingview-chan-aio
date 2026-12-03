// 笔快照比较：集中处理尾部笔、被移除笔与笔查找器状态的结构对比。
use super::super::*;

/// 比较笔快照。
pub(super) fn compare_bi_snapshot(lhs: &BiSnapshot, rhs: &BiSnapshot) -> Option<String> {
    check_eq!(
        lhs.bis_len == rhs.bis_len,
        "bi_snapshot len {} vs {}",
        lhs.bis_len,
        rhs.bis_len
    );
    check_eq!(
        lhs.tail.len() == rhs.tail.len(),
        "bi_snapshot tail len mismatch"
    );
    for (idx, (a, b)) in lhs.tail.iter().zip(rhs.tail.iter()).enumerate() {
        try_compare!(compare_bi(idx, a, b));
    }
    compare_bi_state(&lhs.state, &rhs.state)
}

/// 比较单条笔。
fn compare_bi(idx: usize, lhs: &CBi, rhs: &CBi) -> Option<String> {
    check_eq!(
        lhs.idx == rhs.idx
            && lhs.begin_klc_idx == rhs.begin_klc_idx
            && lhs.end_klc_idx == rhs.end_klc_idx,
        "bi[{}] range mismatch",
        idx
    );
    check_eq!(
        lhs.direction == rhs.direction && lhs.typ == rhs.typ && lhs.is_sure == rhs.is_sure
            && lhs.used_to_be_sure == rhs.used_to_be_sure,
        "bi[{}] direction/type mismatch",
        idx
    );
    check_eq!(
        lhs.sure_end == rhs.sure_end,
        "bi[{}] sure_end mismatch",
        idx
    );
    check_eq!(
        lhs.seg_idx == rhs.seg_idx && lhs.parent_seg_idx == rhs.parent_seg_idx,
        "bi[{}] seg ref mismatch",
        idx
    );
    None
}

/// 比较笔查找器状态。
fn compare_bi_state(lhs: &BiFinderState, rhs: &BiFinderState) -> Option<String> {
    check_eq!(
        lhs.last_end_klc_idx == rhs.last_end_klc_idx,
        "bi_finder last_end_klc_idx mismatch"
    );
    check_eq!(
        lhs.free_klc_lst == rhs.free_klc_lst,
        "bi_finder free_klc_lst mismatch"
    );
    None
}
