// 笔上下文映射：集中 ElementProvider、SegProvider、ZSProvider 的实现。
use super::*;

impl ElementProvider for CBi {
    /// 返回上下文中的笔列表。
    fn get_element_list(ctx: &AnalysisCore) -> &[Self] {
        &ctx.bis
    }

    /// 返回上下文中的可变笔列表。
    fn get_element_list_mut(ctx: &mut AnalysisCore) -> &mut Vec<Self> {
        &mut ctx.bis
    }
}

impl SegProvider for CBi {
    /// 返回笔级线段列表。
    fn get_seg_list(ctx: &AnalysisCore) -> &[CSeg<Self>] {
        &ctx.segs
    }

    /// 返回可变笔级线段列表。
    fn get_seg_list_mut(ctx: &mut AnalysisCore) -> &mut Vec<CSeg<Self>> {
        &mut ctx.segs
    }
}

impl ZSProvider for CBi {
    /// 返回笔级中枢列表。
    fn get_zs_list(ctx: &AnalysisCore) -> &[CZS<Self>] {
        &ctx.bzs
    }

    /// 返回可变笔级中枢列表。
    fn get_zs_list_mut(ctx: &mut AnalysisCore) -> &mut Vec<CZS<Self>> {
        &mut ctx.bzs
    }
}
