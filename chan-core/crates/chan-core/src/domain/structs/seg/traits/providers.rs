// 线段 Provider 实现：集中不同线段层级在 AnalysisCore 中的正式映射。
use super::super::*;

/// `CSeg<CBi>` 直接映射到笔级线段列表。
impl ElementProvider for CSeg<CBi> {
    fn get_element_list(ctx: &AnalysisCore) -> &[Self] {
        &ctx.segs
    }

    fn get_element_list_mut(ctx: &mut AnalysisCore) -> &mut Vec<Self> {
        &mut ctx.segs
    }
}

/// `CSeg<CBi>` 的父级线段列表映射到 `segs_seg`。
impl SegProvider for CSeg<CBi> {
    fn get_seg_list(ctx: &AnalysisCore) -> &[CSeg<Self>] {
        &ctx.segs_seg
    }

    fn get_seg_list_mut(ctx: &mut AnalysisCore) -> &mut Vec<CSeg<Self>> {
        &mut ctx.segs_seg
    }
}

/// `CSeg<CBi>` 的中枢列表映射到 `szs`。
impl ZSProvider for CSeg<CBi> {
    fn get_zs_list(ctx: &AnalysisCore) -> &[CZS<Self>] {
        &ctx.szs
    }

    fn get_zs_list_mut(ctx: &mut AnalysisCore) -> &mut Vec<CZS<Self>> {
        &mut ctx.szs
    }
}

/// `CSeg<CSeg<CBi>>` 直接映射到线段的线段列表。
impl ElementProvider for CSeg<CSeg<CBi>> {
    fn get_element_list(ctx: &AnalysisCore) -> &[Self] {
        &ctx.segs_seg
    }

    fn get_element_list_mut(ctx: &mut AnalysisCore) -> &mut Vec<Self> {
        &mut ctx.segs_seg
    }
}
