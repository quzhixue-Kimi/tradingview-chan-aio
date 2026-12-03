// 中枢查询逻辑：集中单笔判断、发散判断与进出中枢关系。
use super::CZS;
use crate::{
    AnalysisCore,
    common::{ChanError, ErrCode, Result},
    config::CPointConfig,
    domain::structs::element::{Element, ElementProvider},
};

impl<T: Element + ElementProvider> CZS<T> {
    /// 判断当前中枢是否只有一个元素。
    ///
    /// 对齐 Python `is_one_bi_zs()`。
    pub fn is_one_bi_zs(&self, _ctx: &AnalysisCore) -> bool {
        debug_assert!(
            self.begin_element_id <= self.end_element_id,
            "中枢没有结束元素"
        );
        self.begin_element_id == self.end_element_id
    }

    /// 不依赖上下文的单元素中枢快路径判断。
    #[inline(always)]
    pub fn is_one_bi_zs_fast(&self) -> bool {
        self.begin_element_id == self.end_element_id
    }

    /// 判断中枢是否发散。
    ///
    /// 对齐 Python `is_divergence(config, out_bi=None)`。
    pub fn is_divergence(
        &self,
        ctx: &AnalysisCore,
        config: &CPointConfig,
        out_bi_id: Option<usize>,
    ) -> Result<(bool, Option<f64>)> {
        if !self.end_bi_break(ctx, out_bi_id)? {
            return Ok((false, None));
        }

        let elements = T::get_element_list(ctx);
        let bi_in = &elements[self.get_bi_in()?];
        let in_metric = bi_in.cal_macd_metric(ctx, config.macd_algo, false)?;

        let out_metric = if let Some(id) = out_bi_id {
            elements[id].cal_macd_metric(ctx, config.macd_algo, true)?
        } else {
            elements[self.get_bi_out()?].cal_macd_metric(ctx, config.macd_algo, true)?
        };

        if config.divergence_rate > 100.0 {
            Ok((true, Some(out_metric / in_metric)))
        } else {
            Ok((
                out_metric <= config.divergence_rate * in_metric,
                Some(out_metric / in_metric),
            ))
        }
    }

    /// 判断离开中枢的元素是否已经突破中枢。
    ///
    /// 对齐 Python `end_bi_break(end_bi=None)`。
    pub fn end_bi_break(&self, ctx: &AnalysisCore, end_bi_id: Option<usize>) -> Result<bool> {
        let elements = T::get_element_list(ctx);
        let end_element_id = match end_bi_id {
            Some(id) => id,
            None => self.get_bi_out()?,
        };
        let end_element = &elements[end_element_id];
        Ok((end_element.is_down() && end_element.low(ctx) < self.low)
            || (end_element.is_up() && end_element.high(ctx) > self.high))
    }

    /// 判断离开中枢后的元素是否仍保持峰值优势。
    ///
    /// 对齐 Python `out_bi_is_peak(end_bi_idx)`。
    pub fn out_bi_is_peak(
        &self,
        ctx: &AnalysisCore,
        end_bi_idx: usize,
    ) -> Result<(bool, Option<f64>)> {
        debug_assert!(!self.element_list.is_empty(), "中枢元素列表为空");
        let Some(bi_out_id) = self.bi_out_id else {
            return Ok((false, None));
        };

        let elements = T::get_element_list(ctx);
        let bi_out = &elements[bi_out_id];
        let mut peak_rate = f64::INFINITY;

        for &bi_id in &self.element_list {
            if bi_id > end_bi_idx {
                break;
            }

            let bi = &elements[bi_id];
            if (bi_out.is_down() && bi.low(ctx) < bi_out.low(ctx))
                || (bi_out.is_up() && bi.high(ctx) > bi_out.high(ctx))
            {
                return Ok((false, None));
            }

            let rate =
                (bi.get_end_val(ctx) - bi_out.get_end_val(ctx)).abs() / bi_out.get_end_val(ctx);
            if rate < peak_rate {
                peak_rate = rate;
            }
        }

        Ok((true, Some(peak_rate)))
    }

    /// 获取进入中枢的元素编号。
    ///
    /// 对齐 Python `get_bi_in()`。
    pub fn get_bi_in(&self) -> Result<usize> {
        self.bi_in_id
            .ok_or_else(|| ChanError::Logic(ErrCode::CommonError, "中枢没有进入笔".to_string()))
    }

    /// 获取离开中枢的元素编号。
    ///
    /// 对齐 Python `get_bi_out()`。
    pub fn get_bi_out(&self) -> Result<usize> {
        self.bi_out_id
            .ok_or_else(|| ChanError::Logic(ErrCode::CommonError, "中枢没有离开笔".to_string()))
    }

    /// 设置进入中枢的元素编号。
    ///
    /// 对齐 Python `set_bi_in(bi)`。
    pub fn set_bi_in(&mut self, bi_id: usize) {
        self.bi_in_id = Some(bi_id);
    }

    /// 设置离开中枢的元素编号。
    ///
    /// 对齐 Python `set_bi_out(bi)`。
    pub fn set_bi_out(&mut self, bi_id: usize) {
        self.bi_out_id = Some(bi_id);
    }

    /// 覆盖中枢内部元素列表。
    ///
    /// 对齐 Python `set_bi_lst(bi_lst)`。
    pub fn set_bi_lst(&mut self, bi_lst: Vec<usize>) {
        self.element_list = bi_lst;
    }
}
