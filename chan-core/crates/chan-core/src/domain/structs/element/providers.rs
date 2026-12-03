// 元素 provider 接口：集中描述上下文中的元素/线段/中枢列表访问边界。
use crate::{AnalysisCore, CSeg, CZS};

use super::Element;

/// 提供元素列表访问的 trait（用于上下文读取/写入）。
pub trait ElementProvider
where
    Self: Element,
{
    /// 获取元素列表（不可变）。
    fn get_element_list(ctx: &AnalysisCore) -> &[Self];

    /// 获取可变元素列表。
    fn get_element_list_mut(ctx: &mut AnalysisCore) -> &mut Vec<Self>;
}

/// 提供线段列表访问的 trait。
pub trait SegProvider
where
    Self: Element + ElementProvider,
{
    /// 获取线段列表（不可变）。
    fn get_seg_list(ctx: &AnalysisCore) -> &[CSeg<Self>];

    /// 获取线段列表（可变）。
    fn get_seg_list_mut(ctx: &mut AnalysisCore) -> &mut Vec<CSeg<Self>>;
}

/// 提供中枢列表访问的 trait。
pub trait ZSProvider
where
    Self: Element + ElementProvider,
{
    /// 获取中枢列表（不可变）。
    fn get_zs_list(ctx: &AnalysisCore) -> &[CZS<Self>];

    /// 获取中枢列表（可变）。
    fn get_zs_list_mut(ctx: &mut AnalysisCore) -> &mut Vec<CZS<Self>>;
}
