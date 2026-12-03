// 笔对象行为入口：集中模块接线，把端点读取、基础属性与指标派发拆开。
pub(super) use super::*;

mod endpoint_access;
mod identity;
mod metric_dispatch;

impl Element for CBi {
    fn has_extreme_klc(&self, ctx: &AnalysisCore) -> bool {
        [self.begin_klc_idx, self.end_klc_idx]
            .into_iter()
            .any(|idx| ctx.klcs.get(idx).is_some_and(|klc| klc.is_extreme))
    }

    /// 对应 Python `property self.idx`。
    fn idx(&self) -> i32 {
        self.element_idx()
    }

    /// 对应 Python `property self.dir`。
    fn dir(&self) -> Direction {
        self.element_dir()
    }

    fn is_used_to_be_sure(&self) -> bool {
        self.is_sure || self.used_to_be_sure
    }

    /// 对应 Python `property self.is_sure`。
    fn is_sure(&self) -> bool {
        self.element_is_sure()
    }

    /// 对应 Python `def get_begin_val(self)`。
    #[inline(always)]
    fn get_begin_val(&self, ctx: &AnalysisCore) -> f64 {
        self.element_get_begin_val(ctx)
    }

    /// 对应 Python `def get_end_val(self)`。
    #[inline(always)]
    fn get_end_val(&self, ctx: &AnalysisCore) -> f64 {
        self.element_get_end_val(ctx)
    }

    /// 对应 Python `def get_begin_klu(self)`。
    #[inline(always)]
    fn get_begin_klu<'ctx_lifetime>(
        &self,
        ctx: &'ctx_lifetime AnalysisCore,
    ) -> crate::common::Result<&'ctx_lifetime KLineUnit> {
        self.element_get_begin_klu(ctx)
    }

    /// 直接返回笔级端点快照，优先复用笔内热缓存。
    #[inline(always)]
    fn endpoint_snapshot(
        &self,
        ctx: &AnalysisCore,
    ) -> crate::common::Result<crate::domain::structs::element::ElementEndpointSnapshot> {
        self.element_endpoint_snapshot(ctx)
    }

    /// 对应 Python `def get_end_klu(self)`。
    #[inline(always)]
    fn get_end_klu<'ctx_lifetime>(
        &self,
        ctx: &'ctx_lifetime AnalysisCore,
    ) -> crate::common::Result<&'ctx_lifetime KLineUnit> {
        self.element_get_end_klu(ctx)
    }

    /// 对应 Python `def _high(self)`。
    #[inline(always)]
    fn high(&self, ctx: &AnalysisCore) -> f64 {
        self.element_high(ctx)
    }

    /// 对应 Python `def _low(self)`。
    #[inline(always)]
    fn low(&self, ctx: &AnalysisCore) -> f64 {
        self.element_low(ctx)
    }

    /// 对应 Python `def is_down(self)`。
    fn is_down(&self) -> bool {
        self.element_is_down()
    }

    /// 对应 Python `def is_up(self)`。
    fn is_up(&self) -> bool {
        self.element_is_up()
    }

    /// 对应 Python `property self.seg_idx / def set_seg_idx(self, idx)`。
    fn set_seg_idx(&mut self, idx: Option<usize>) {
        self.element_set_seg_idx(idx);
    }

    /// 对应 Python `self.parent_seg = seg`。
    fn set_parent_seg_idx(&mut self, idx: Option<usize>) {
        self.element_set_parent_seg_idx(idx);
    }

    /// 对应 Python `def amp(self)`。
    fn amp(&self, ctx: &AnalysisCore) -> f64 {
        self.element_amp(ctx)
    }

    /// 对应 Python `def get_klu_cnt(self)`。
    fn get_klu_cnt(&self, ctx: &AnalysisCore) -> i32 {
        self.element_get_klu_cnt(ctx)
    }

    /// 对应 Python `CBi.cal_macd_metric()`。
    /// 统一派发 MACD、RSI 与交易类指标。
    fn cal_macd_metric(
        &self,
        ctx: &AnalysisCore,
        macd_algo: MACDAlgo,
        is_reverse: bool,
    ) -> Result<f64> {
        self.element_cal_macd_metric(ctx, macd_algo, is_reverse)
    }

    /// 返回当前所属线段索引。
    fn get_seg_idx(&self) -> Option<usize> {
        self.element_seg_idx()
    }

    /// 返回当前所属父线段索引。
    fn get_parent_seg_idx(&self) -> Option<usize> {
        self.element_parent_seg_idx()
    }

    /// 返回链表中下一条笔的索引。
    fn next_idx(&self) -> Option<usize> {
        self.element_next_idx()
    }

    /// 设置链表中下一条笔的索引。
    fn set_next_idx(&mut self, idx: Option<usize>) {
        self.element_set_next_idx(idx);
    }

    /// 设置关联的买卖点对象。
    fn set_bsp(&mut self, bsp: Option<Rc<RefCell<CBSPoint<Self>>>>) {
        self.element_set_bsp(bsp);
    }

    /// 读取关联的买卖点对象。
    fn get_bsp(&self) -> Option<Rc<RefCell<CBSPoint<Self>>>> {
        self.element_bsp()
    }
}
