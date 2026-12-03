// 中枢快照比较：集中处理中枢尾部、自由元素和确认元数据的结构比对。
use super::super::*;

/// 比较中枢快照。
pub(super) fn compare_zs_snapshot<T>(lhs: &ZsSnapshot<T>, rhs: &ZsSnapshot<T>) -> Option<String>
where
    T: Element + ElementProvider + SegProvider + ZSProvider,
{
    check_eq!(
        lhs.confirmed_len == rhs.confirmed_len,
        "ZS confirmed_len mismatch"
    );
    check_eq!(
        lhs.immutable_len == rhs.immutable_len,
        "ZS immutable_len mismatch"
    );
    check_eq!(lhs.tail.len() == rhs.tail.len(), "ZS tail len mismatch");
    for (a, b) in lhs.tail.iter().zip(rhs.tail.iter()) {
        try_compare!(super::model::compare_czs(a, b));
    }
    check_eq!(
        lhs.free_item_lst == rhs.free_item_lst,
        "ZS free_item_lst mismatch"
    );
    check_eq!(
        lhs.last_sure_pos == rhs.last_sure_pos && lhs.last_seg_idx == rhs.last_seg_idx,
        "ZS last metadata mismatch"
    );
    None
}
