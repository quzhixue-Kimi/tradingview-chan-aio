// 分析上下文模块根：只保留结构定义、序列化边界与对外导出。
mod bsp_access;
mod core_ops;

use super::math::MetricModelList;
use super::{CBi, CKLine, CSeg, CZS, KLineUnit};
use crate::BSPointConfig;
use crate::pipeline::CBSPointList;
use serde::{Deserialize, Serialize};
use std::ops::{Deref, DerefMut};

/// 分析主链路的核心只读/可写数据。
///
/// 这里不包含 BSP 存储，目的是把“算法输入”与“BSP 结果状态”在结构上拆开，
/// 让 BSP 计算可以安全地以 `&AnalysisCore + &mut CBSPointList<_>` 方式运行。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AnalysisCore {
    /// K 线单位列表。
    pub klus: Vec<KLineUnit>,
    /// 合并 K 线列表。
    pub klcs: Vec<CKLine>,
    /// 笔列表。
    pub bis: Vec<CBi>,
    /// 线段列表。
    pub segs: Vec<CSeg<CBi>>,
    /// 线段的线段列表。
    pub segs_seg: Vec<CSeg<CSeg<CBi>>>,
    /// 笔中枢列表。
    pub bzs: Vec<CZS<CBi>>,
    /// 线段中枢列表。
    pub szs: Vec<CZS<CSeg<CBi>>>,
    /// 指标模型列表。
    pub metric_models: Option<MetricModelList>,
}

/// 运行期分析上下文，承载核心序列数据与 BSP 存储。
#[derive(Debug, Clone)]
pub struct AnalysisContext {
    /// 核心分析数据，供笔/线段/中枢/BSP 共同读取。
    pub core: AnalysisCore,
    /// 笔级买卖点真实存储。
    pub bbs_point_list: CBSPointList<CBi>,
    /// 线段级买卖点真实存储。
    pub sbs_point_list: CBSPointList<CSeg<CBi>>,
}

/// 创建笔级买卖点列表的默认实例，供上下文初始化与反序列化回填使用。
fn default_bi_bsp_list() -> CBSPointList<CBi> {
    CBSPointList::new(BSPointConfig::default())
}

/// 创建线段级买卖点列表的默认实例，供上下文初始化与反序列化回填使用。
fn default_seg_bsp_list() -> CBSPointList<CSeg<CBi>> {
    CBSPointList::new_for_seg(BSPointConfig::default_for_seg())
}

impl Default for AnalysisContext {
    /// 创建空分析上下文，并初始化默认的笔级/线段级买卖点存储。
    fn default() -> Self {
        Self {
            core: AnalysisCore::default(),
            bbs_point_list: default_bi_bsp_list(),
            sbs_point_list: default_seg_bsp_list(),
        }
    }
}

impl Deref for AnalysisContext {
    type Target = AnalysisCore;

    /// 将 `AnalysisContext` 透明暴露为 `AnalysisCore`，保持既有调用路径稳定。
    fn deref(&self) -> &Self::Target {
        &self.core
    }
}

impl DerefMut for AnalysisContext {
    /// 将 `AnalysisContext` 的可变访问透明转发到 `AnalysisCore`。
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.core
    }
}

impl Serialize for AnalysisContext {
    /// `AnalysisContext` 的持久化形状与 `AnalysisCore` 保持一致，避免 BSP 存储影响外部格式。
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.core.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for AnalysisContext {
    /// 反序列化时只恢复核心分析数据，BSP 存储使用默认实例回填，再由快照单独恢复。
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let core = AnalysisCore::deserialize(deserializer)?;
        Ok(Self {
            core,
            bbs_point_list: default_bi_bsp_list(),
            sbs_point_list: default_seg_bsp_list(),
        })
    }
}
