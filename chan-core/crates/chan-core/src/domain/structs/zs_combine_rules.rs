// 中枢合并规则中心：统一承载“两个中枢是否允许合并”的纯判定。

use crate::config::ZSCombineMode;

/// 中枢合并所需的只读输入。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ZSCombineDecisionInput {
    /// 待并入的后一个中枢是否为单笔中枢。
    pub incoming_is_one_bi_zs: bool,
    /// 两个中枢是否属于同一条线段。
    pub same_seg_index: bool,
    /// 前一个中枢区间低点。
    pub self_low: f64,
    /// 前一个中枢区间高点。
    pub self_high: f64,
    /// 后一个中枢区间低点。
    pub other_low: f64,
    /// 后一个中枢区间高点。
    pub other_high: f64,
    /// 前一个中枢峰值低点。
    pub self_peak_low: f64,
    /// 前一个中枢峰值高点。
    pub self_peak_high: f64,
    /// 后一个中枢峰值低点。
    pub other_peak_low: f64,
    /// 后一个中枢峰值高点。
    pub other_peak_high: f64,
}

/// 中枢合并纯判定结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ZSCombineDecision {
    /// 当前不允许合并。
    Reject,
    /// 当前允许合并，调用方可执行副作用写回。
    Combine,
}

/// 判断两段区间是否重叠。
#[inline]
fn ranges_overlap(low1: f64, high1: f64, low2: f64, high2: f64, equal: bool) -> bool {
    if equal {
        high1 >= low2 && high2 >= low1
    } else {
        high1 > low2 && high2 > low1
    }
}

/// 决定两个中枢在指定模式下是否允许合并。
pub(crate) fn decide_zs_combine(
    input: ZSCombineDecisionInput,
    combine_mode: ZSCombineMode,
) -> ZSCombineDecision {
    if input.incoming_is_one_bi_zs || !input.same_seg_index {
        return ZSCombineDecision::Reject;
    }

    match combine_mode {
        ZSCombineMode::ZS => {
            if ranges_overlap(
                input.self_low,
                input.self_high,
                input.other_low,
                input.other_high,
                true,
            ) {
                ZSCombineDecision::Combine
            } else {
                ZSCombineDecision::Reject
            }
        }
        ZSCombineMode::Peak => {
            if ranges_overlap(
                input.self_peak_low,
                input.self_peak_high,
                input.other_peak_low,
                input.other_peak_high,
                false,
            ) {
                ZSCombineDecision::Combine
            } else {
                ZSCombineDecision::Reject
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ZSCombineMode;

    /// 构造默认可合并样本，便于覆盖不同分支。
    fn sample_input() -> ZSCombineDecisionInput {
        ZSCombineDecisionInput {
            incoming_is_one_bi_zs: false,
            same_seg_index: true,
            self_low: 10.0,
            self_high: 20.0,
            other_low: 15.0,
            other_high: 22.0,
            self_peak_low: 8.0,
            self_peak_high: 24.0,
            other_peak_low: 12.0,
            other_peak_high: 25.0,
        }
    }

    /// 单笔中枢不能作为待并入对象。
    #[test]
    fn decide_zs_combine_rejects_one_bi_incoming() {
        let mut input = sample_input();
        input.incoming_is_one_bi_zs = true;

        assert_eq!(
            decide_zs_combine(input, ZSCombineMode::ZS),
            ZSCombineDecision::Reject
        );
    }

    /// 不同线段上的中枢不能合并。
    #[test]
    fn decide_zs_combine_rejects_different_seg() {
        let mut input = sample_input();
        input.same_seg_index = false;

        assert_eq!(
            decide_zs_combine(input, ZSCombineMode::ZS),
            ZSCombineDecision::Reject
        );
    }

    /// zs 模式按中枢区间重叠判定。
    #[test]
    fn decide_zs_combine_accepts_zs_overlap() {
        assert_eq!(
            decide_zs_combine(sample_input(), ZSCombineMode::ZS),
            ZSCombineDecision::Combine
        );
    }

    /// peak 模式按峰值区间重叠判定。
    #[test]
    fn decide_zs_combine_accepts_peak_overlap() {
        assert_eq!(
            decide_zs_combine(sample_input(), ZSCombineMode::Peak),
            ZSCombineDecision::Combine
        );
    }

    /// 区间不重叠时，zs 模式必须拒绝。
    #[test]
    fn decide_zs_combine_rejects_non_overlap() {
        let mut input = sample_input();
        input.other_low = 25.0;
        input.other_high = 26.0;

        assert_eq!(
            decide_zs_combine(input, ZSCombineMode::ZS),
            ZSCombineDecision::Reject
        );
    }
}
