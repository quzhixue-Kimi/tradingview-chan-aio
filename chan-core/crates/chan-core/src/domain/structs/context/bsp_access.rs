// AnalysisContext 的 BSP 访问：集中承载读写视图、快照与重算入口。
use super::{AnalysisContext, AnalysisCore};
use crate::common::Result;
use crate::pipeline::CBSPointList;
use crate::{BSPointConfig, BspInfo, BspListSnapshot, CBi, CSeg};

impl AnalysisContext {
    /// 返回笔级 BSP 的统一只读视图，明确算法输入与结果存储的读取边界。
    #[inline(always)]
    fn bi_bsp_view(&self) -> (&AnalysisCore, &CBSPointList<CBi>) {
        (&self.core, &self.bbs_point_list)
    }

    /// 返回线段级 BSP 的统一只读视图，明确算法输入与结果存储的读取边界。
    #[inline(always)]
    fn seg_bsp_view(&self) -> (&AnalysisCore, &CBSPointList<CSeg<CBi>>) {
        (&self.core, &self.sbs_point_list)
    }

    /// 返回笔级 BSP 的统一可变视图，保证只读输入与可写结果由上下文一次性拆借出来。
    #[inline(always)]
    fn bi_bsp_parts(&mut self) -> (&mut AnalysisCore, &mut CBSPointList<CBi>) {
        let core = &mut self.core;
        let bsp_list = &mut self.bbs_point_list;
        (core, bsp_list)
    }

    /// 返回线段级 BSP 的统一可变视图，保证只读输入与可写结果由上下文一次性拆借出来。
    #[inline(always)]
    fn seg_bsp_parts(&mut self) -> (&mut AnalysisCore, &mut CBSPointList<CSeg<CBi>>) {
        let core = &mut self.core;
        let bsp_list = &mut self.sbs_point_list;
        (core, bsp_list)
    }

    /// 以只读方式访问笔级 BSP 列表，统一收口借用范围。
    #[inline(always)]
    pub fn with_bi_bsp<R>(&self, f: impl FnOnce(&CBSPointList<CBi>) -> R) -> R {
        let (_, bsp_list) = self.bi_bsp_view();
        f(bsp_list)
    }

    /// 以可变方式访问笔级 BSP 列表，统一收口借用范围。
    #[inline(always)]
    pub fn with_bi_bsp_mut<R>(&mut self, f: impl FnOnce(&mut CBSPointList<CBi>) -> R) -> R {
        f(&mut self.bbs_point_list)
    }

    /// 以只读方式访问线段级 BSP 列表，统一收口借用范围。
    #[inline(always)]
    pub fn with_seg_bsp<R>(&self, f: impl FnOnce(&CBSPointList<CSeg<CBi>>) -> R) -> R {
        let (_, bsp_list) = self.seg_bsp_view();
        f(bsp_list)
    }

    /// 以可变方式访问线段级 BSP 列表，统一收口借用范围。
    #[inline(always)]
    pub fn with_seg_bsp_mut<R>(&mut self, f: impl FnOnce(&mut CBSPointList<CSeg<CBi>>) -> R) -> R {
        f(&mut self.sbs_point_list)
    }

    /// 使用新的配置重新初始化 BSP 存储，常用于引擎构造与持久化恢复前的清空。
    pub fn reset_bsp_lists(&mut self, bi_config: BSPointConfig, seg_config: BSPointConfig) {
        self.bbs_point_list = CBSPointList::new(bi_config);
        self.sbs_point_list = CBSPointList::new_for_seg(seg_config);
    }

    /// 返回当前快照下全部笔买卖点，顺序为从旧到新。
    pub fn bi_bsp_infos(&self) -> Vec<BspInfo> {
        let (core, bsp_list) = self.bi_bsp_view();
        bsp_list.iter_stored_infos(core).collect()
    }

    /// 返回当前快照下全部线段买卖点，顺序为从旧到新。
    pub fn seg_bsp_infos(&self) -> Vec<BspInfo> {
        let (core, bsp_list) = self.seg_bsp_view();
        bsp_list.iter_stored_infos(core).collect()
    }

    /// Export main points plus all T1/T1P anchors, including distinct slots
    /// sharing an element. The main point APIs retain their original meaning.
    pub fn bi_bsp_infos_with_t1_anchors(&self) -> Vec<BspInfo> {
        self.bbs_point_list.iter_ordered_infos_with_t1_anchors().collect()
    }

    /// Segment-level export with hidden T1/T1P anchors.
    pub fn seg_bsp_infos_with_t1_anchors(&self) -> Vec<BspInfo> {
        self.sbs_point_list.iter_ordered_infos_with_t1_anchors().collect()
    }

    /// 返回当前有效的笔买卖点数量。
    pub fn bi_bsp_count(&self) -> usize {
        let (_, bsp_list) = self.bi_bsp_view();
        bsp_list.len()
    }

    /// 返回当前有效的线段买卖点数量。
    pub fn seg_bsp_count(&self) -> usize {
        let (_, bsp_list) = self.seg_bsp_view();
        bsp_list.len()
    }

    /// 返回最新一条笔买卖点；若当前没有结果，则返回 `None`。
    pub fn latest_bi_bsp_info(&self) -> Option<BspInfo> {
        let (_, bsp_list) = self.bi_bsp_view();
        bsp_list.latest_info()
    }

    /// 返回最新一条线段买卖点；若当前没有结果，则返回 `None`。
    pub fn latest_seg_bsp_info(&self) -> Option<BspInfo> {
        let (_, bsp_list) = self.seg_bsp_view();
        bsp_list.latest_info()
    }

    /// 从笔级 2/3 类买卖点快照直接读取关联的一类买卖点。
    ///
    /// 业务语义：读取这条非一类笔级买卖点当前挂接的一类锚点。
    /// Python 对应：`bsp.relate_bsp1`。
    pub fn bi_bsp_related_bsp1_info(&self, info: &BspInfo) -> Option<BspInfo> {
        let (_, bsp_list) = self.bi_bsp_view();
        bsp_list.related_bsp1_info(info)
    }

    /// 从线段级 2/3 类买卖点快照直接读取关联的一类买卖点。
    ///
    /// 业务语义：读取这条非一类线段级买卖点当前挂接的一类锚点。
    /// Python 对应：`bsp.relate_bsp1`。
    pub fn seg_bsp_related_bsp1_info(&self, info: &BspInfo) -> Option<BspInfo> {
        let (_, bsp_list) = self.seg_bsp_view();
        bsp_list.related_bsp1_info(info)
    }

    /// 返回笔买卖点最后稳定的 KLU 索引。
    pub fn bi_bsp_last_stable_klu_index(&self) -> i32 {
        let (_, bsp_list) = self.bi_bsp_view();
        bsp_list.last_sure_pos()
    }

    /// 返回笔买卖点最后稳定的位置。
    pub fn bi_bsp_last_sure_pos(&self) -> i32 {
        let (_, bsp_list) = self.bi_bsp_view();
        bsp_list.last_sure_pos()
    }

    /// 返回笔买卖点最后稳定的线段索引。
    pub fn bi_bsp_last_sure_seg_idx(&self) -> i32 {
        let (_, bsp_list) = self.bi_bsp_view();
        bsp_list.last_sure_seg_idx()
    }

    /// 返回笔买卖点当前正式状态版本。
    #[inline(always)]
    pub fn bi_bsp_state_version(&self) -> u64 {
        let (_, bsp_list) = self.bi_bsp_view();
        bsp_list.state_version()
    }

    /// 返回线段买卖点最后稳定的位置。
    pub fn seg_bsp_last_sure_pos(&self) -> i32 {
        let (_, bsp_list) = self.seg_bsp_view();
        bsp_list.last_sure_pos()
    }

    /// 返回线段买卖点最后稳定的线段索引。
    pub fn seg_bsp_last_sure_seg_idx(&self) -> i32 {
        let (_, bsp_list) = self.seg_bsp_view();
        bsp_list.last_sure_seg_idx()
    }

    /// 返回线段买卖点当前正式状态版本。
    #[inline(always)]
    pub fn seg_bsp_state_version(&self) -> u64 {
        let (_, bsp_list) = self.seg_bsp_view();
        bsp_list.state_version()
    }

    /// 返回最新笔买卖点对应的源元素索引。
    pub fn latest_bi_bsp_source_index(&self) -> Option<usize> {
        let (core, bsp_list) = self.bi_bsp_view();
        bsp_list
            .iter_stored_infos(core)
            .last()
            .map(|info| info.element)
    }

    /// 捕获笔级买卖点快照。
    pub fn capture_bi_bsp_snapshot(&self) -> BspListSnapshot {
        let (core, bsp_list) = self.bi_bsp_view();
        bsp_list.capture_snapshot(core)
    }

    /// 原地刷新笔级买卖点快照，复用 committed 快照里的尾部缓冲。
    pub fn capture_bi_bsp_snapshot_into(&mut self, snapshot: &mut BspListSnapshot) {
        let (core, bsp_list) = self.bi_bsp_parts();
        bsp_list.capture_snapshot_into(core, snapshot);
    }

    /// 捕获线段级买卖点快照。
    pub fn capture_seg_bsp_snapshot(&self) -> BspListSnapshot {
        let (core, bsp_list) = self.seg_bsp_view();
        bsp_list.capture_snapshot(core)
    }

    /// 原地刷新线段级买卖点快照，复用 committed 快照里的尾部缓冲。
    pub fn capture_seg_bsp_snapshot_into(&mut self, snapshot: &mut BspListSnapshot) {
        let (core, bsp_list) = self.seg_bsp_parts();
        bsp_list.capture_snapshot_into(core, snapshot);
    }

    /// 重算笔级买卖点列表。
    ///
    /// 通过 `AnalysisCore + &mut CBSPointList<_>` 的结构性拆借直接原地计算，
    /// 避免 `unsafe`、`RefCell` 和临时搬运。
    #[inline(always)]
    pub fn recalc_bi_bsp(&mut self) -> Result<()> {
        let (core, bsp_list) = self.bi_bsp_parts();
        bsp_list.cal(core)
    }

    /// 重算线段级买卖点列表。
    ///
    /// 通过 `AnalysisCore + &mut CBSPointList<_>` 的结构性拆借直接原地计算，
    /// 避免 `unsafe`、`RefCell` 和临时搬运。
    #[inline(always)]
    pub fn recalc_seg_bsp(&mut self) -> Result<()> {
        let (core, bsp_list) = self.seg_bsp_parts();
        bsp_list.cal(core)
    }

    /// 根据快照恢复笔级买卖点列表。
    pub fn restore_bi_bsp_snapshot(&mut self, snapshot: &BspListSnapshot) {
        let (core, bsp_list) = self.bi_bsp_parts();
        bsp_list.restore_snapshot(core, snapshot);
    }

    /// 根据快照恢复线段级买卖点列表。
    pub fn restore_seg_bsp_snapshot(&mut self, snapshot: &BspListSnapshot) {
        let (core, bsp_list) = self.seg_bsp_parts();
        bsp_list.restore_snapshot(core, snapshot);
    }
}
