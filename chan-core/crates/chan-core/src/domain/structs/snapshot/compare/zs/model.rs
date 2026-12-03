// 中枢对象比较：集中处理单个中枢对象及其子中枢树的结构比对。
use super::super::*;

/// 比较单个中枢对象。
pub(super) fn compare_czs<T>(lhs: &CZS<T>, rhs: &CZS<T>) -> Option<String>
where
    T: Element + ElementProvider,
{
    check_eq!(
        lhs.is_sure == rhs.is_sure
            && lhs.begin_klu_id == rhs.begin_klu_id
            && lhs.begin_element_id == rhs.begin_element_id
            && lhs.end_klu_id == rhs.end_klu_id
            && lhs.end_element_id == rhs.end_element_id,
        "ZS boundary mismatch"
    );
    check_eq!(
        float_eq(lhs.low, rhs.low)
            && float_eq(lhs.high, rhs.high)
            && float_eq(lhs.mid, rhs.mid)
            && float_eq(lhs.peak_high, rhs.peak_high)
            && float_eq(lhs.peak_low, rhs.peak_low),
        "ZS value mismatch"
    );
    check_eq!(
        lhs.bi_in_id == rhs.bi_in_id
            && lhs.bi_out_id == rhs.bi_out_id
            && lhs.dir == rhs.dir
            && lhs.element_list == rhs.element_list,
        "ZS refs mismatch"
    );
    check_eq!(
        lhs.sub_zs_lst.len() == rhs.sub_zs_lst.len(),
        "ZS sub count mismatch"
    );
    for (a, b) in lhs.sub_zs_lst.iter().zip(rhs.sub_zs_lst.iter()) {
        try_compare!(compare_czs(a, b));
    }
    None
}
