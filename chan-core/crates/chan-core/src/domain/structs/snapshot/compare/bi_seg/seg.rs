// 线段快照比较：集中处理线段尾部和线段本体的结构对比。
use super::super::*;

/// 比较笔级线段快照。
pub(super) fn compare_seg_snapshot_bi(
    lhs: &SegSnapshot<CBi>,
    rhs: &SegSnapshot<CBi>,
) -> Option<String> {
    compare_seg_snapshot(lhs, rhs, compare_cseg_bi)
}

/// 比较线段级线段快照。
pub(super) fn compare_seg_snapshot_seg(
    lhs: &SegSegSnapshot,
    rhs: &SegSegSnapshot,
) -> Option<String> {
    compare_seg_snapshot(lhs, rhs, compare_cseg_seg)
}

/// 比较线段快照。
fn compare_seg_snapshot<T, F>(
    lhs: &SegSnapshot<T>,
    rhs: &SegSnapshot<T>,
    mut cmp: F,
) -> Option<String>
where
    T: Element + ElementProvider,
    F: FnMut(&CSeg<T>, &CSeg<T>) -> Option<String>,
{
    check_eq!(
        lhs.confirmed_len == rhs.confirmed_len,
        "seg confirmed_len mismatch"
    );
    check_eq!(lhs.tail.len() == rhs.tail.len(), "seg tail len mismatch");
    for (a, b) in lhs.tail.iter().zip(rhs.tail.iter()) {
        try_compare!(cmp(a, b));
    }
    None
}

/// 比较以笔为元素的线段。
fn compare_cseg_bi(lhs: &CSeg<CBi>, rhs: &CSeg<CBi>) -> Option<String> {
    compare_cseg_common(lhs, rhs)
}

/// 比较以线段为元素的线段。
fn compare_cseg_seg(lhs: &CSeg<CSeg<CBi>>, rhs: &CSeg<CSeg<CBi>>) -> Option<String> {
    compare_cseg_common(lhs, rhs)
}

/// 比较线段共有字段。
fn compare_cseg_common<T>(lhs: &CSeg<T>, rhs: &CSeg<T>) -> Option<String>
where
    T: Element + ElementProvider,
{
    check_eq!(
        lhs.id == rhs.id
            && lhs.start_element_id == rhs.start_element_id
            && lhs.end_element_id == rhs.end_element_id,
        "seg element id mismatch"
    );
    check_eq!(
        lhs.is_sure == rhs.is_sure
            && lhs.used_to_be_sure == rhs.used_to_be_sure && lhs.dir == rhs.dir,
        "seg status mismatch"
    );
    check_eq!(lhs.zs_lst == rhs.zs_lst, "seg zs_lst mismatch");
    check_eq!(
        lhs.seg_idx == rhs.seg_idx && lhs.parent_seg_idx == rhs.parent_seg_idx,
        "seg ref mismatch"
    );
    check_eq!(
        lhs.element_list == rhs.element_list,
        "seg element_list mismatch"
    );
    check_eq!(lhs.reason == rhs.reason, "seg reason mismatch");
    check_eq!(
        lhs.ele_inside_is_sure == rhs.ele_inside_is_sure
            && lhs.last_eigen_third_element_idx == rhs.last_eigen_third_element_idx
            && lhs.last_eigen_third_was_sure == rhs.last_eigen_third_was_sure,
        "seg eigen metadata mismatch"
    );
    try_compare!(compare_option(
        "seg.eigen_fx",
        lhs.eigen_fx.as_ref(),
        rhs.eigen_fx.as_ref(),
        super::attachments::compare_eigen_fx,
    ));
    try_compare!(compare_option(
        "seg.support_trend_line",
        lhs.support_trend_line.as_ref(),
        rhs.support_trend_line.as_ref(),
        super::attachments::compare_trend_line,
    ));
    try_compare!(compare_option(
        "seg.resistance_trend_line",
        lhs.resistance_trend_line.as_ref(),
        rhs.resistance_trend_line.as_ref(),
        super::attachments::compare_trend_line,
    ));
    None
}
