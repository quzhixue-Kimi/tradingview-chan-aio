// 公共 trait 与类型别名，规范引擎与管线接口
use std::collections::HashMap;

use crate::{AnalysisContext, CBi, domain::structs::{CKLine, KLineUnit}};

use super::Direction;
use super::Result;

/// 元素特征 - 定义不同层级元素的统一访问接口
pub trait Element<L: Level>: Sized {
    // 基本属性
    /// 唯一标识（通常对应元素在列表中的索引）
    fn id(&self) -> usize;
    /// 元素方向（上/下）
    fn direction(&self) -> Direction;
    /// 是否为“已确认”的元素（非临时态）
    fn is_sure(&self) -> bool;
    
    // 值计算 - 使用AnalysisContext而不是Level
    /// 该元素的最高值
    fn high(&self, ctx: &AnalysisContext) -> Result<f64>;
    /// 该元素的最低值
    fn low(&self, ctx: &AnalysisContext) -> Result<f64>;
    /// 元素起点对应的价格/数值
    fn start_val(&self, ctx: &AnalysisContext) -> Result<f64>;
    /// 元素终点对应的价格/数值
    fn end_val(&self, ctx: &AnalysisContext) -> Result<f64>;
    
    // 时间和索引
    /// 起点时间（或序号）
    fn time_begin(&self, ctx: &AnalysisContext) -> Result<usize>;
    /// 终点时间（或序号）
    fn time_end(&self, ctx: &AnalysisContext) -> Result<usize>;
    /// 起点 K 线索引
    fn start_k_idx(&self, ctx: &AnalysisContext) -> Result<usize>;
    /// 终点 K 线索引
    fn end_k_idx(&self, ctx: &AnalysisContext) -> Result<usize>;
    
    // 父线段关系
    /// 设置父线段索引（用于归属关系）
    fn set_parent_seg_idx(&mut self, seg_idx: usize);
    /// 获取父线段方向（没有则为 None）
    fn parent_seg_dir(&self, ctx: &AnalysisContext) -> Result<Option<Direction>>;
    
    // 线段索引
    /// 设置所属线段索引
    fn set_seg_idx(&mut self, idx: usize);
    /// 获取所属线段索引
    fn get_seg_idx(&self) -> Option<usize>;
    
    // 振幅计算默认实现
    /// 计算元素振幅（高低点差的绝对值）
    fn amp(&self, ctx: &AnalysisContext) -> Result<f64> {
        Ok((self.high(ctx)? - self.low(ctx)?).abs())
    }
}

/// 层次特征 - 定义不同层次的数据访问约定
pub trait Level {
    // 关联类型 - 放松约束
    /// 基础元素类型（K 线、笔等）
    type BaseElement;
    /// 线段类型
    type SegmentType;
    /// 中枢类型
    type ZSType;
    /// 买卖点类型
    type BSPointType;
    
    // 基础数据访问方法 - 所有层次共享
    /// 获取 K 线单元列表
    fn get_klus(ctx: &AnalysisContext) -> &[KLineUnit];
    /// 获取合并后的 K 线列表
    fn get_klcs(ctx: &AnalysisContext) -> &[CKLine];
    /// 获取笔列表
    fn get_bis(ctx: &AnalysisContext) -> &[CBi];
    
    // 本层次的基础元素
    /// 获取基础元素列表（不可变）
    fn get_base_elements(ctx: &AnalysisContext) -> &[Self::BaseElement];
    /// 获取基础元素列表（可变）
    fn get_base_elements_mut(ctx: &mut AnalysisContext) -> &mut Vec<Self::BaseElement>;
    
    // 本层次的派生结果
    /// 获取线段列表（不可变）
    fn get_segments(ctx: &AnalysisContext) -> &[Self::SegmentType];
    /// 获取线段列表（可变）
    fn get_segments_mut(ctx: &mut AnalysisContext) -> &mut Vec<Self::SegmentType>;
    
    /// 获取中枢列表（不可变）
    fn get_zs_list(ctx: &AnalysisContext) -> &[Self::ZSType];
    /// 获取中枢列表（可变）
    fn get_zs_list_mut(ctx: &mut AnalysisContext) -> &mut Vec<Self::ZSType>;
    
    /// 获取买卖点列表（不可变）
    fn get_bsp_list(ctx: &AnalysisContext) -> &[Self::BSPointType];
    /// 获取买卖点列表（可变）
    fn get_bsp_list_mut(ctx: &mut AnalysisContext) -> &mut Vec<Self::BSPointType>;
    
    // 新增：获取基础元素数量
    /// 获取基础元素数量
    fn get_element_list_len(ctx: &AnalysisContext) -> Result<usize> {
        Ok(Self::get_base_elements(ctx).len())
    }
    
    // 新增：通过索引获取基础元素
    /// 通过索引获取基础元素（带越界检查）
    fn get_element_by_index<'a>(ctx: &'a AnalysisContext, idx: usize) -> Result<&'a Self::BaseElement> {
        let elements = Self::get_base_elements(ctx);
        if idx >= elements.len() {
            return Err(crate::common::ChanError::Parameter(
                crate::common::ErrCode::ParaError,
                format!("基础元素索引无效: {}", idx)
            ));
        }
        Ok(&elements[idx])
    }
    
    // 新增：通过索引获取可变基础元素
    /// 通过索引获取可变基础元素（带越界检查）
    fn get_mut_element_by_index<'a>(ctx: &'a mut AnalysisContext, idx: usize) -> Result<&'a mut Self::BaseElement> {
        let elements = Self::get_base_elements_mut(ctx);
        if idx >= elements.len() {
            return Err(crate::common::ChanError::Parameter(
                crate::common::ErrCode::ParaError,
                format!("基础元素索引无效: {}", idx)
            ));
        }
        Ok(&mut elements[idx])
    }
    
    // 各种索引字典
    /// 买卖点索引映射
    fn get_bsp_dict(ctx: &AnalysisContext) -> &HashMap<usize, usize>;
    /// 买卖点索引映射（可变）
    fn get_bsp_dict_mut(ctx: &mut AnalysisContext) -> &mut HashMap<usize, usize>;
    
    /// 一类买卖点索引映射
    fn get_bsp1_dict(ctx: &AnalysisContext) -> &HashMap<usize, usize>;
    /// 一类买卖点索引映射（可变）
    fn get_bsp1_dict_mut(ctx: &mut AnalysisContext) -> &mut HashMap<usize, usize>;
    
    /// 一类买卖点索引列表
    fn get_bsp1_list(ctx: &AnalysisContext) -> &Vec<usize>;
    /// 一类买卖点索引列表（可变）
    fn get_bsp1_list_mut(ctx: &mut AnalysisContext) -> &mut Vec<usize>;
    
    /// 买卖点存储索引（按字符串 key 组织）
    fn get_bsp_store_dict(ctx: &AnalysisContext) -> &HashMap<String, (Vec<usize>, Vec<usize>)>;
    /// 买卖点存储索引（按字符串 key 组织，可变）
    fn get_bsp_store_dict_mut(ctx: &mut AnalysisContext) -> &mut HashMap<String, (Vec<usize>, Vec<usize>)>;
}
