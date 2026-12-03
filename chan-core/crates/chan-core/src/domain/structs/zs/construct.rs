// 中枢构造逻辑：集中创建、范围刷新、结束点刷新和复制初始化。
use super::CZS;
use crate::{
    AnalysisCore,
    common::{Direction, Result},
    domain::structs::element::{Element, ElementProvider},
};
use std::marker::PhantomData;

impl<T: Element + ElementProvider> CZS<T> {
    /// 创建新的中枢。
    ///
    /// 对齐 Python `CZS.__init__(lst, is_sure)`。
    pub fn new(ctx: &AnalysisCore, element_ids: Option<Vec<usize>>, is_sure: bool) -> Result<Self> {
        Self::new_from_slice(ctx, element_ids.as_deref(), is_sure)
    }

    /// 基于元素编号切片创建新的中枢，供热路径复用已有缓冲。
    pub(crate) fn new_from_slice(
        ctx: &AnalysisCore,
        element_ids: Option<&[usize]>,
        is_sure: bool,
    ) -> Result<Self> {
        let mut zs = Self::empty(is_sure);
        let Some(element_ids) = element_ids else {
            return Ok(zs);
        };
        if element_ids.is_empty() {
            return Ok(zs);
        }

        let elements = T::get_element_list(ctx);
        let first_element = &elements[element_ids[0]];
        let begin_klu = first_element.get_begin_klu(ctx)?;
        zs.begin_klu_id = begin_klu.idx;
        zs.begin_element_id = element_ids[0];
        zs.update_zs_range(ctx, element_ids)?;
        for &element_id in element_ids {
            zs.update_zs_end(ctx, element_id)?;
        }
        zs.dir = elements[*element_ids.last().expect("非空切片必须存在尾元素")].dir();
        Ok(zs)
    }

    /// 创建一个仅包含默认字段的空中枢。
    fn empty(is_sure: bool) -> Self {
        Self {
            is_sure,
            sub_zs_lst: Vec::new(),
            begin_klu_id: 0,
            begin_element_id: 0,
            low: 0.0,
            high: 0.0,
            mid: 0.0,
            end_klu_id: 0,
            end_element_id: 0,
            peak_high: f64::NEG_INFINITY,
            peak_low: f64::INFINITY,
            bi_in_id: None,
            bi_out_id: None,
            dir: Direction::Up,
            element_list: Vec::new(),
            _phantom: PhantomData,
        }
    }

    /// 更新中枢区间。
    ///
    /// 对齐 Python `update_zs_range(lst)`。
    pub fn update_zs_range(&mut self, ctx: &AnalysisCore, element_ids: &[usize]) -> Result<()> {
        let elements = T::get_element_list(ctx);
        self.low = element_ids
            .iter()
            .map(|&element_id| elements[element_id].low(ctx))
            .fold(f64::NEG_INFINITY, f64::max);
        self.high = element_ids
            .iter()
            .map(|&element_id| elements[element_id].high(ctx))
            .fold(f64::INFINITY, f64::min);
        self.mid = (self.low + self.high) / 2.0;
        Ok(())
    }

    /// 更新中枢结束信息。
    ///
    /// 对齐 Python `update_zs_end(item)`。
    pub fn update_zs_end(&mut self, ctx: &AnalysisCore, element_id: usize) -> Result<()> {
        let elements = T::get_element_list(ctx);
        let element = &elements[element_id];
        let end_klu = element.get_end_klu(ctx)?;

        self.end_klu_id = end_klu.idx;
        self.end_element_id = element_id;

        let item_low = element.low(ctx);
        if item_low < self.peak_low {
            self.peak_low = item_low;
        }

        let item_high = element.high(ctx);
        if item_high > self.peak_high {
            self.peak_high = item_high;
        }

        Ok(())
    }

    /// 用另一个中枢的正式字段覆盖当前中枢。
    ///
    /// 对齐 Python `init_from_zs(zs)`。
    pub fn init_from_zs(&mut self, zs: &CZS<T>) {
        self.begin_klu_id = zs.begin_klu_id;
        self.end_klu_id = zs.end_klu_id;
        self.low = zs.low;
        self.high = zs.high;
        self.peak_high = zs.peak_high;
        self.peak_low = zs.peak_low;
        self.begin_element_id = zs.begin_element_id;
        self.end_element_id = zs.end_element_id;
        self.bi_in_id = zs.bi_in_id;
        self.bi_out_id = zs.bi_out_id;
        self.mid = zs.mid;
        self.dir = zs.dir;
    }

    /// 创建中枢副本。
    ///
    /// 对齐 Python `make_copy()`：
    /// - 保留核心字段
    /// - 不复制内部 `element_list`
    #[inline]
    pub fn make_copy(&self) -> CZS<T> {
        CZS {
            is_sure: self.is_sure,
            sub_zs_lst: self.sub_zs_lst.clone(),
            begin_klu_id: self.begin_klu_id,
            begin_element_id: self.begin_element_id,
            low: self.low,
            high: self.high,
            mid: self.mid,
            end_klu_id: self.end_klu_id,
            end_element_id: self.end_element_id,
            peak_high: self.peak_high,
            peak_low: self.peak_low,
            bi_in_id: self.bi_in_id,
            bi_out_id: self.bi_out_id,
            dir: self.dir,
            element_list: Vec::new(),
            _phantom: PhantomData,
        }
    }
}
