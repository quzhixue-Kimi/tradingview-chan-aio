// 线段元素写回：集中纳入元素、父线段索引和趋势线刷新。
use super::super::*;

impl<T: Element + ElementProvider> CSeg<T> {
    /// 更新线段内部元素列表，对齐 Python `update_bi_list`。
    pub fn update_element_list(
        &mut self,
        ctx: &mut AnalysisCore,
        element_idx1: usize,
        element_idx2: usize,
    ) {
        self.element_list.clear();
        self.attach_parent_seg_to_elements(ctx, element_idx1, element_idx2);
        self.rebuild_element_index_list(ctx, element_idx1, element_idx2);
        self.refresh_trend_lines(ctx);
    }

    /// 给构段范围内的元素写入父线段索引。
    fn attach_parent_seg_to_elements(
        &self,
        ctx: &mut AnalysisCore,
        element_idx1: usize,
        element_idx2: usize,
    ) {
        let element_list = T::get_element_list_mut(ctx);
        for element_idx in element_idx1..=element_idx2 {
            if element_idx < element_list.len() {
                // 对齐 Python：构段时只建立“父线段引用”语义；
                // `seg_idx` 统一由 `KLine_List.cal_seg(...)` 阶段物化。
                element_list[element_idx].set_parent_seg_idx(Some(self.id));
            }
        }
    }

    /// 重建线段内部元素索引列表。
    fn rebuild_element_index_list(
        &mut self,
        ctx: &AnalysisCore,
        element_idx1: usize,
        element_idx2: usize,
    ) {
        let element_list = T::get_element_list(ctx);
        for element_idx in element_idx1..=element_idx2 {
            if element_idx < element_list.len() {
                self.element_list.push(element_idx);
            }
        }
    }

    /// 根据当前元素列表刷新支撑/阻力趋势线。
    fn refresh_trend_lines(&mut self, ctx: &AnalysisCore) {
        if self.element_list.len() >= 3 {
            self.support_trend_line = Some(CTrendLine::new::<T>(
                &self.element_list,
                TrendLineSide::Inside,
                ctx,
            ));
            self.resistance_trend_line = Some(CTrendLine::new::<T>(
                &self.element_list,
                TrendLineSide::Outside,
                ctx,
            ));
        }
    }
}
