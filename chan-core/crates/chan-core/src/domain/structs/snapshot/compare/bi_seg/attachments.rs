// 线段附属对象比较：集中处理特征序列与趋势线等挂载对象的结构对比。
use super::super::*;

/// 比较特征序列状态。
pub(super) fn compare_eigen_fx<T>(lhs: &CEigenFX<T>, rhs: &CEigenFX<T>) -> Option<String>
where
    T: Element + ElementProvider,
{
    check_eq!(
        lhs.dir == rhs.dir
            && lhs.exclude_included == rhs.exclude_included
            && lhs.kl_dir == rhs.kl_dir
            && lhs.actual_break_flag == rhs.actual_break_flag
            && lhs.last_evidence_bi_is_sure == rhs.last_evidence_bi_is_sure
            && lhs.last_evidence_bi == rhs.last_evidence_bi
            && lhs.lv == rhs.lv
            && lhs.lst == rhs.lst,
        "eigen_fx metadata mismatch"
    );
    check_eq!(lhs.ele.len() == rhs.ele.len(), "eigen_fx ele len mismatch");
    for (idx, (a, b)) in lhs.ele.iter().zip(rhs.ele.iter()).enumerate() {
        match (a.as_ref(), b.as_ref()) {
            (Some(left), Some(right)) => {
                try_compare!(compare_eigen(left, right));
            }
            (None, None) => {}
            _ => {
                return Some(format!("eigen_fx ele[{idx}] presence mismatch"));
            }
        }
    }
    None
}

/// 比较单个特征元素。
fn compare_eigen<T>(lhs: &CEigen<T>, rhs: &CEigen<T>) -> Option<String>
where
    T: Element,
{
    check_eq!(
        lhs.time_begin == rhs.time_begin && lhs.time_end == rhs.time_end,
        "eigen time mismatch"
    );
    check_eq!(
        float_eq(lhs.high, rhs.high) && float_eq(lhs.low, rhs.low),
        "eigen price mismatch"
    );
    check_eq!(
        lhs.is_extreme == rhs.is_extreme
            && lhs.gap == rhs.gap
            && lhs.fx == rhs.fx
            && lhs.direction == rhs.direction
            && lhs.start_index == rhs.start_index
            && lhs.end_index == rhs.end_index,
        "eigen meta mismatch"
    );
    None
}

/// 比较趋势线对象。
pub(super) fn compare_trend_line(lhs: &CTrendLine, rhs: &CTrendLine) -> Option<String> {
    check_eq!(lhs.side == rhs.side, "trend_line side mismatch");
    compare_option(
        "trend_line.line",
        lhs.line.as_ref(),
        rhs.line.as_ref(),
        compare_line,
    )
}

/// 比较趋势线几何直线。
fn compare_line(lhs: &Line, rhs: &Line) -> Option<String> {
    check_eq!(lhs.p.x == rhs.p.x, "trend_line point.x mismatch");
    check_eq!(float_eq(lhs.p.y, rhs.p.y), "trend_line point.y mismatch");
    check_eq!(float_eq(lhs.slope, rhs.slope), "trend_line slope mismatch");
    None
}
