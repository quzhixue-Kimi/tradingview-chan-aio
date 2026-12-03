// 中枢扩展逻辑：集中末尾续接与区间命中判断。
use super::{CZS, has_overlap};
use crate::{
    AnalysisCore,
    common::Result,
    domain::structs::{
        element::{Element, ElementProvider},
        zs_extend_rules::{ZSExtendInput, ZSExtendProjection, ZSExtendResult, decide_zs_extend},
    },
};

impl<T: Element + ElementProvider> CZS<T> {
    /// 尝试把指定元素扩展到当前中枢末尾。
    ///
    /// 对齐 Python `try_add_to_end(item)`。
    pub fn try_add_to_end(&mut self, ctx: &mut AnalysisCore, element_id: usize) -> Result<bool> {
        let element = match T::get_element_list(ctx).get(element_id) {
            Some(element) => element,
            None => return Ok(false),
        };
        let element_end_klu = element.get_end_klu(ctx)?;
        let (begin_element_low, begin_element_high) = if self.is_one_bi_zs(ctx) {
            let begin_element = &T::get_element_list(ctx)[self.begin_element_id];
            (Some(begin_element.low(ctx)), Some(begin_element.high(ctx)))
        } else {
            (None, None)
        };

        Ok(self.try_add_to_end_with_data(
            element.low(ctx),
            element.high(ctx),
            element_end_klu.idx,
            element_id,
            begin_element_low,
            begin_element_high,
        ))
    }

    /// 用纯数据输入判断并执行末尾扩展。
    ///
    /// 该入口用于热路径复用已投影好的事实，避免重复回查上下文。
    pub fn try_add_to_end_with_data(
        &mut self,
        element_low: f64,
        element_high: f64,
        element_end_klu_id: usize,
        element_id: usize,
        element_begin_low: Option<f64>,
        element_begin_high: Option<f64>,
    ) -> bool {
        match decide_zs_extend(ZSExtendInput {
            zs_low: self.low,
            zs_high: self.high,
            zs_peak_low: self.peak_low,
            zs_peak_high: self.peak_high,
            begin_element_id: self.begin_element_id,
            end_element_id: self.end_element_id,
            element_low,
            element_high,
            element_end_klu_id,
            element_id,
            begin_element_low: element_begin_low,
            begin_element_high: element_begin_high,
        }) {
            ZSExtendResult::Reject => false,
            ZSExtendResult::Extend(projection) => {
                self.apply_try_add_to_end_projection(projection);
                true
            }
        }
    }

    /// 判断元素是否落在当前中枢区间内。
    ///
    /// 对齐 Python `in_range(item)`。
    pub fn in_range(&self, ctx: &AnalysisCore, element_id: usize) -> Result<bool> {
        let element = match T::get_element_list(ctx).get(element_id) {
            Some(element) => element,
            None => return Ok(false),
        };
        Ok(has_overlap(
            self.low,
            self.high,
            element.low(ctx),
            element.high(ctx),
            false,
        ))
    }

    /// 把纯扩展申请写回到当前中枢。
    fn apply_try_add_to_end_projection(&mut self, projection: ZSExtendProjection) {
        if let Some(range) = projection.range {
            self.low = range.low;
            self.high = range.high;
            self.mid = range.mid;
        }

        self.end_klu_id = projection.end_klu_id;
        self.end_element_id = projection.end_element_id;
        self.peak_low = projection.peak_low;
        self.peak_high = projection.peak_high;
    }
}

impl<T: Element + ElementProvider> CZS<T> {
    /// 判断当前中枢是否位于给定线段区间内部。
    ///
    /// 对齐 Python `is_inside(seg)`。
    pub fn is_inside(&self, seg_begin_idx: i32, seg_end_idx: i32) -> bool {
        let begin_idx = self.begin_element_id as i32;
        seg_begin_idx <= begin_idx && begin_idx <= seg_end_idx
    }
}
