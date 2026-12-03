// 中枢合并逻辑：集中合并纯判断与正式写回。
use super::CZS;
use crate::{
    config::ZSCombineMode,
    domain::structs::{
        element::{Element, ElementProvider},
        zs_combine_rules::{ZSCombineDecision, ZSCombineDecisionInput, decide_zs_combine},
    },
};

impl<T: Element + ElementProvider> CZS<T> {
    /// 在给定同段事实下尝试合并两个中枢。
    ///
    /// 对齐 Python `combine(zs2, combine_mode)` 的“判定 + 写回”流程。
    #[inline]
    pub fn combine_with_same_seg_index(
        &mut self,
        zs2: &CZS<T>,
        same_seg_index: bool,
        combine_mode: ZSCombineMode,
    ) -> bool {
        if self.should_combine_with_same_seg_index(zs2, same_seg_index, combine_mode) {
            self.apply_combine(zs2);
            true
        } else {
            false
        }
    }

    /// 纯判断两个中枢在当前上下文事实下是否允许合并。
    #[inline]
    pub fn should_combine_with_same_seg_index(
        &self,
        zs2: &CZS<T>,
        same_seg_index: bool,
        combine_mode: ZSCombineMode,
    ) -> bool {
        let decision = decide_zs_combine(
            ZSCombineDecisionInput {
                incoming_is_one_bi_zs: zs2.begin_element_id == zs2.end_element_id,
                same_seg_index,
                self_low: self.low,
                self_high: self.high,
                other_low: zs2.low,
                other_high: zs2.high,
                self_peak_low: self.peak_low,
                self_peak_high: self.peak_high,
                other_peak_low: zs2.peak_low,
                other_peak_high: zs2.peak_high,
            },
            combine_mode,
        );
        decision == ZSCombineDecision::Combine
    }

    /// 执行中枢合并的正式写回。
    ///
    /// 对齐 Python `do_combine(zs2)`。
    #[inline]
    pub fn apply_combine(&mut self, zs2: &CZS<T>) {
        if self.sub_zs_lst.is_empty() {
            self.sub_zs_lst.push(self.make_copy());
        }

        self.sub_zs_lst.push(zs2.make_copy());
        self.low = self.low.min(zs2.low);
        self.high = self.high.max(zs2.high);
        self.peak_low = self.peak_low.min(zs2.peak_low);
        self.peak_high = self.peak_high.max(zs2.peak_high);
        self.end_klu_id = zs2.end_klu_id;
        self.bi_out_id = zs2.bi_out_id;
        self.end_element_id = zs2.end_element_id;
    }
}
