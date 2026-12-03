// 元素统一接口：严格对齐 Python 中笔/线段公共语义。
use std::cell::RefCell;
use std::rc::Rc;

use crate::common::Direction;
use crate::{AnalysisCore, CBSPoint, KLineUnit, MACDAlgo, Result};

use super::ElementEndpointSnapshot;

// 来自 pychan/Seg/Seg.py 和 pychan/Bi/Bi.py 的公共接口
// 以及 pychan/Seg/Eigen.py, pychan/Seg/EigenFX.py, pychan/Seg/SegListComm.py 等对 LINE_TYPE 的要求
/// 笔/线段等序列元素的统一抽象，严格对齐 Python 侧接口。
pub trait Element: Sized + std::fmt::Debug {
    // pychan/Bi/Bi.py: property self.idx
    // pychan/Seg/Seg.py: self.idx
    /// 元素索引（与 Python 中 idx 一致）。
    fn idx(&self) -> i32;

    // pychan/Bi/Bi.py: property self.dir
    // pychan/Seg/Seg.py: self.dir
    /// 元素方向。
    fn dir(&self) -> Direction;

    // pychan/Bi/Bi.py: property self.is_sure
    // pychan/Seg/Seg.py: self.is_sure
    /// 是否为确定态。
    fn is_sure(&self) -> bool;

    /// Effective confirmation consumed by the feature sequence (Python is_used_to_be_sure).
    fn is_used_to_be_sure(&self) -> bool {
        self.is_sure()
    }

    /// Only raw BI endpoints participate in the extreme-KLC extension.
    /// Segment-level elements deliberately retain their original rules.
    fn has_extreme_klc(&self, _ctx: &AnalysisCore) -> bool {
        false
    }

    // pychan/Bi/Bi.py: def get_begin_val(self)
    // pychan/Seg/Seg.py: def get_begin_val(self)
    /// 起点值（价格）。
    fn get_begin_val(&self, ctx: &AnalysisCore) -> f64;

    // pychan/Bi/Bi.py: def get_end_val(self)
    // pychan/Seg/Seg.py: def get_end_val(self)
    /// 终点值（价格）。
    fn get_end_val(&self, ctx: &AnalysisCore) -> f64;

    // pychan/Bi/Bi.py: def get_begin_klu(self) -> CKLine_Unit
    // pychan/Seg/Seg.py: def get_begin_klu(self) -> CKLine_Unit
    /// 起点 K 线单元。
    fn get_begin_klu<'ctx>(
        &self,
        ctx: &'ctx AnalysisCore,
    ) -> crate::common::Result<&'ctx KLineUnit>;

    // pychan/Bi/Bi.py: def get_end_klu(self) -> CKLine_Unit
    // pychan/Seg/Seg.py: def get_end_klu(self) -> CKLine_Unit
    /// 终点 K 线单元。
    fn get_end_klu<'ctx>(&self, ctx: &'ctx AnalysisCore) -> crate::common::Result<&'ctx KLineUnit>;

    // pychan/Bi/Bi.py: def _high(self)
    // pychan/Seg/Seg.py: def _high(self)
    /// 最高值。
    fn high(&self, ctx: &AnalysisCore) -> f64;

    // pychan/Bi/Bi.py: def _low(self)
    // pychan/Seg/Seg.py: def _low(self)
    /// 最低值。
    fn low(&self, ctx: &AnalysisCore) -> f64;

    /// 获取元素端点快照。
    ///
    /// 默认实现直接复用当前正式接口，确保所有实现先保持语义一致；
    /// 热路径类型可按需覆写，直接走自身缓存或稳定字段。
    #[inline]
    fn endpoint_snapshot(
        &self,
        ctx: &AnalysisCore,
    ) -> crate::common::Result<ElementEndpointSnapshot> {
        let begin_klu = self.get_begin_klu(ctx)?;
        let end_klu = self.get_end_klu(ctx)?;
        Ok(ElementEndpointSnapshot {
            begin_klu_idx: begin_klu.idx,
            end_klu_idx: end_klu.idx,
            high: self.high(ctx),
            low: self.low(ctx),
        })
    }

    // pychan/Bi/Bi.py: def is_down(self)
    // pychan/Seg/Seg.py: def is_down(self)
    /// 是否向下。
    fn is_down(&self) -> bool;

    // pychan/Bi/Bi.py: def is_up(self)
    // pychan/Seg/Seg.py: def is_up(self)
    /// 是否向上。
    fn is_up(&self) -> bool;

    // pychan/Bi/Bi.py: property self.seg_idx / def set_seg_idx(self, idx)
    // pychan/Seg/Seg.py: self.seg_idx / def set_seg_idx(self, idx)
    /// 设置所属线段索引。
    fn set_seg_idx(&mut self, idx: Option<usize>);

    /// 获取所属线段索引。
    fn get_seg_idx(&self) -> Option<usize>;

    // pychan/Bi/Bi.py & pychan/Seg/Seg.py: self.parent_seg = seg
    /// 设置父线段索引。
    fn set_parent_seg_idx(&mut self, idx: Option<usize>);

    /// 获取父线段索引。
    fn get_parent_seg_idx(&self) -> Option<usize>;

    // pychan/Bi/Bi.py & pychan/Seg/Seg.py: self.next
    /// 获取链式 next 指针索引。
    fn next_idx(&self) -> Option<usize>;

    /// 设置链式 next 指针索引。
    fn set_next_idx(&mut self, idx: Option<usize>);

    // pychan/Bi/Bi.py: def amp(self)
    // pychan/Seg/Seg.py: def amp(self)
    /// 振幅（高低差）。
    fn amp(&self, ctx: &AnalysisCore) -> f64;

    // pychan/Bi/Bi.py: def get_klu_cnt(self)
    // pychan/Seg/Seg.py: def get_klu_cnt(self)
    /// 覆盖的 K 线单元数量。
    fn get_klu_cnt(&self, ctx: &AnalysisCore) -> i32;

    // check() 方法在 Python 的 CBi 和 CSeg 中实现差异较大，不适合放入通用 trait。
    /// 根据算法计算 MACD 派生指标。
    fn cal_macd_metric(
        &self,
        ctx: &AnalysisCore,
        macd_algo: MACDAlgo,
        is_reverse: bool,
    ) -> Result<f64>;

    // 设置对应的买卖点，对应 Python 中的 self.bsp = bsp
    /// 设置关联买卖点。
    fn set_bsp(&mut self, bsp: Option<Rc<RefCell<CBSPoint<Self>>>>);

    /// 获取关联买卖点。
    fn get_bsp(&self) -> Option<Rc<RefCell<CBSPoint<Self>>>>;
}
