// BSP 快照比较：集中处理尾部买卖点快照及单条条目比对。
use super::super::*;

/// 比较 BSP 列表快照。
pub(super) fn compare_bsp_snapshot(lhs: &BspListSnapshot, rhs: &BspListSnapshot) -> Option<String> {
    check_eq!(
        lhs.last_sure_pos == rhs.last_sure_pos && lhs.last_sure_seg_idx == rhs.last_sure_seg_idx,
        "BSP last metadata mismatch"
    );
    check_eq!(
        lhs.confirmed_visible_entry.is_some() == rhs.confirmed_visible_entry.is_some(),
        "BSP confirmed prefix presence mismatch"
    );
    if let (Some(lhs_entry), Some(rhs_entry)) = (
        lhs.confirmed_visible_entry.as_ref(),
        rhs.confirmed_visible_entry.as_ref(),
    ) {
        try_compare!(compare_bsp_entry(lhs_entry, rhs_entry));
    }
    check_eq!(
        lhs.mutable_tail.len() == rhs.mutable_tail.len(),
        "BSP tail count mismatch"
    );
    for (a, b) in lhs.mutable_tail.iter().zip(rhs.mutable_tail.iter()) {
        try_compare!(compare_bsp_entry(a, b));
    }
    None
}

/// 比较单条 BSP 条目。
fn compare_bsp_entry(lhs: &BspEntrySnapshot, rhs: &BspEntrySnapshot) -> Option<String> {
    check_eq!(
        lhs.element == rhs.element
            && lhs.is_buy == rhs.is_buy
            && lhs.is_segbsp == rhs.is_segbsp
            && lhs.klu_idx == rhs.klu_idx
            && lhs.types == rhs.types
            && lhs.relate_bsp1_element == rhs.relate_bsp1_element
            && lhs.is_target == rhs.is_target
            && lhs.features == rhs.features,
        "BSP entry metadata mismatch"
    );
    None
}
