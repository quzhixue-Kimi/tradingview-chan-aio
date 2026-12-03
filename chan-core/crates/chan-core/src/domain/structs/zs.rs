// 中枢模块入口：保留结构定义与通用工具，把业务动作拆到独立子模块。
use crate::{
    common::Direction,
    domain::structs::element::{Element, ElementProvider},
};
use serde::{Deserialize, Serialize};
use std::marker::PhantomData;

mod combine;
mod construct;
mod extend;
mod query;
#[cfg(test)]
mod tests;

/// 中枢结构，对应 Python 的 `CZS`。
///
/// 当前文件只保留：
/// - 结构定义
/// - 复制语义
/// - 通用区间工具
///
/// 具体业务动作按职责拆到子模块：
/// - `construct`：构造、范围更新、复制初始化
/// - `query`：查询、发散判断、进出中枢关系
/// - `combine`：合并判定与合并写回
/// - `extend`：末尾扩展与区间命中
#[derive(Debug, Serialize, Deserialize)]
#[serde(bound(deserialize = ""))]
pub struct CZS<T: Element + ElementProvider> {
    /// 中枢是否确定，对应 Python `__is_sure`。
    pub is_sure: bool,
    /// 子中枢列表，对应 Python `__sub_zs_lst`。
    pub sub_zs_lst: Vec<CZS<T>>,
    /// 中枢起始 K 线单元编号，对应 Python `__begin`。
    pub begin_klu_id: usize,
    /// 中枢起始元素编号，对应 Python `__begin_bi`。
    pub begin_element_id: usize,
    /// 中枢区间下沿，对应 Python `__low`。
    pub low: f64,
    /// 中枢区间上沿，对应 Python `__high`。
    pub high: f64,
    /// 中枢区间中点，对应 Python `__mid`。
    pub mid: f64,
    /// 中枢结束 K 线单元编号，对应 Python `__end`。
    pub end_klu_id: usize,
    /// 中枢结束元素编号，对应 Python `__end_bi`。
    pub end_element_id: usize,
    /// 中枢覆盖元素里的最高点，对应 Python `__peak_high`。
    pub peak_high: f64,
    /// 中枢覆盖元素里的最低点，对应 Python `__peak_low`。
    pub peak_low: f64,
    /// 进入中枢的元素编号，对应 Python `__bi_in`。
    pub bi_in_id: Option<usize>,
    /// 离开中枢的元素编号，对应 Python `__bi_out`。
    pub bi_out_id: Option<usize>,
    /// 当前中枢方向。
    pub dir: Direction,
    /// 中枢内部元素编号列表，对应 Python `__bi_lst`。
    pub element_list: Vec<usize>,
    /// 元素类型标记，不参与业务语义。
    #[serde(skip)]
    pub _phantom: PhantomData<T>,
}

impl<T: Element + ElementProvider> Clone for CZS<T> {
    fn clone(&self) -> Self {
        Self {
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
            element_list: self.element_list.clone(),
            _phantom: PhantomData,
        }
    }
}

/// 判断两个价格区间是否重叠。
///
/// 该函数同时服务中枢命中判断与 `BSP T2` 逻辑。
#[inline]
pub fn has_overlap(low1: f64, high1: f64, low2: f64, high2: f64, equal: bool) -> bool {
    if equal {
        high1 >= low2 && high2 >= low1
    } else {
        high1 > low2 && high2 > low1
    }
}
