// 线段 Element 实现：集中对象行为、端点访问与度量接口。
use std::cell::RefCell;

use super::super::*;

impl<T: Element + ElementProvider> Element for CSeg<T> {
    /// 返回线段编号，对齐 Python `self.idx`。
    fn idx(&self) -> i32 {
        self.id as i32
    }

    /// 返回线段方向，对齐 Python `self.dir`。
    fn dir(&self) -> Direction {
        self.dir
    }

    fn is_used_to_be_sure(&self) -> bool {
        self.is_sure || self.used_to_be_sure
    }

    /// 返回线段是否确定，对齐 Python `self.is_sure`。
    fn is_sure(&self) -> bool {
        self.is_sure
    }

    /// 返回线段最低点，对齐 Python `_low()`。
    #[inline(always)]
    fn low(&self, ctx: &AnalysisCore) -> f64 {
        if self.is_down() {
            self.end_endpoint
                .end_klu(ctx)
                .unwrap_or_else(|err| panic!("CSeg({})读取终点低点失败: {}", self.id, err))
                .low
        } else {
            self.start_endpoint
                .begin_klu(ctx)
                .unwrap_or_else(|err| panic!("CSeg({})读取起点低点失败: {}", self.id, err))
                .low
        }
    }

    /// 返回线段最高点，对齐 Python `_high()`。
    #[inline(always)]
    fn high(&self, ctx: &AnalysisCore) -> f64 {
        if self.is_up() {
            self.end_endpoint
                .end_klu(ctx)
                .unwrap_or_else(|err| panic!("CSeg({})读取终点高点失败: {}", self.id, err))
                .high
        } else {
            self.start_endpoint
                .begin_klu(ctx)
                .unwrap_or_else(|err| panic!("CSeg({})读取起点高点失败: {}", self.id, err))
                .high
        }
    }

    /// 线段端点快照直接读取构段时保存的端点事实。
    #[inline(always)]
    fn endpoint_snapshot(
        &self,
        ctx: &AnalysisCore,
    ) -> crate::common::Result<crate::domain::structs::element::ElementEndpointSnapshot> {
        let begin_klu = self.start_endpoint.begin_klu(ctx)?;
        let end_klu = self.end_endpoint.end_klu(ctx)?;
        let (high, low) = if self.is_up() {
            (end_klu.high, begin_klu.low)
        } else {
            (begin_klu.high, end_klu.low)
        };
        Ok(crate::domain::structs::element::ElementEndpointSnapshot {
            begin_klu_idx: begin_klu.idx,
            end_klu_idx: end_klu.idx,
            high,
            low,
        })
    }

    /// 判断线段是否向下，对齐 Python `is_down()`。
    fn is_down(&self) -> bool {
        self.dir == Direction::Down
    }

    /// 判断线段是否向上，对齐 Python `is_up()`。
    fn is_up(&self) -> bool {
        self.dir == Direction::Up
    }

    /// 获取终点值，对齐 Python `get_end_val()`。
    #[inline(always)]
    fn get_end_val(&self, _ctx: &AnalysisCore) -> f64 {
        self.end_endpoint.end_val
    }

    /// 获取起点值，对齐 Python `get_begin_val()`。
    #[inline(always)]
    fn get_begin_val(&self, _ctx: &AnalysisCore) -> f64 {
        self.start_endpoint.begin_val
    }

    /// 计算绝对振幅，对齐 Python `amp()`。
    fn amp(&self, ctx: &AnalysisCore) -> f64 {
        (self.get_end_val(ctx) - self.get_begin_val(ctx)).abs()
    }

    /// 获取终点 K 线单元，对齐 Python `get_end_klu()`。
    #[inline(always)]
    fn get_end_klu<'ctx_lifetime>(
        &self,
        ctx: &'ctx_lifetime AnalysisCore,
    ) -> crate::common::Result<&'ctx_lifetime KLineUnit> {
        self.end_endpoint.end_klu(ctx)
    }

    /// 获取起点 K 线单元，对齐 Python `get_begin_klu()`。
    #[inline(always)]
    fn get_begin_klu<'ctx_lifetime>(
        &self,
        ctx: &'ctx_lifetime AnalysisCore,
    ) -> crate::common::Result<&'ctx_lifetime KLineUnit> {
        self.start_endpoint.begin_klu(ctx)
    }

    /// 获取跨度内 K 线单元数量，对齐 Python `get_klu_cnt()`。
    fn get_klu_cnt(&self, _ctx: &AnalysisCore) -> i32 {
        let begin_idx = self.start_endpoint.begin_klu_idx;
        let end_idx = self.end_endpoint.end_klu_idx;
        if end_idx < begin_idx {
            0
        } else {
            (end_idx - begin_idx + 1) as i32
        }
    }

    /// 写入所属线段索引。
    fn set_seg_idx(&mut self, idx: Option<usize>) {
        self.seg_idx = idx;
    }

    /// 写入父线段索引，对齐 Python `self.parent_seg = seg`。
    fn set_parent_seg_idx(&mut self, idx: Option<usize>) {
        self.parent_seg_idx = idx;
    }

    /// 返回后继索引。
    fn next_idx(&self) -> Option<usize> {
        self.next_idx
    }

    /// 写入后继索引。
    fn set_next_idx(&mut self, idx: Option<usize>) {
        self.next_idx = idx;
    }

    /// 计算 MACD 度量，对齐 Python `cal_macd_metric()`。
    fn cal_macd_metric(
        &self,
        ctx: &AnalysisCore,
        macd_algo: MACDAlgo,
        _is_reverse: bool,
    ) -> Result<f64> {
        match macd_algo {
            MACDAlgo::Slope => Ok(self.cal_macd_slope(ctx)),
            MACDAlgo::Amp => Ok(self.cal_macd_amp(ctx)),
            _ => Err(crate::common::ChanError::Logic(
                ErrCode::ParaError,
                format!("不支持的macd_algo={:?}，应为slope/amp中的一个", macd_algo),
            )),
        }
    }

    /// 返回所属线段索引。
    fn get_seg_idx(&self) -> Option<usize> {
        self.seg_idx
    }

    /// 返回父线段索引。
    fn get_parent_seg_idx(&self) -> Option<usize> {
        self.parent_seg_idx
    }

    /// 写入对应的买卖点。
    fn set_bsp(&mut self, bsp: Option<Rc<RefCell<CBSPoint<Self>>>>) {
        self.bsp = bsp;
    }

    /// 返回对应的买卖点。
    fn get_bsp(&self) -> Option<Rc<RefCell<CBSPoint<Self>>>> {
        self.bsp.clone()
    }
}
