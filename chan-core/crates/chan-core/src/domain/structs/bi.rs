// 笔模块入口：集中笔对象定义，并把构造、端点缓存、虚尾更新与指标计算拆到子模块。
pub(super) use std::cell::{Cell, RefCell};
pub(super) use std::rc::Rc;

pub(super) use crate::common::{
    BiType, ChanError, DataField, Direction, ErrCode, FxType, MACDAlgo, Result,
};
pub(super) use serde::{Deserialize, Serialize};

pub(super) use super::bsp::CBSPoint;
pub(super) use super::context::AnalysisCore;
pub(super) use super::element::{
    Element, ElementEndpointSnapshot, ElementProvider, SegProvider, ZSProvider,
};
pub(super) use super::kline::{CKLine, KLineUnit};
pub(super) use super::{CSeg, CZS};

use self::caches::{BiEndpointCache, BiMetricCache};

mod caches;
mod construction;
mod endpoints;
mod metrics;
mod traits;
mod virtual_end;

/// 已脱离活跃列表、但仍被前一笔 `next` 语义引用的后继端点事实。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(crate) struct DetachedBiNextEndpoint {
    /// 后继笔编号。
    pub(crate) idx: usize,
    /// 后继笔端点事实。
    pub(crate) endpoint: ElementEndpointSnapshot,
}

/// 笔结构，记录起止、方向、确认状态与衍生关联。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CBi {
    /// 笔索引。
    pub idx: usize,
    /// 起始合并 K 线索引。
    pub begin_klc_idx: usize,
    /// 结束合并 K 线索引。
    pub end_klc_idx: usize,
    /// 笔方向。
    pub direction: Direction,
    /// 笔类型（算法标识）。
    pub typ: BiType,
    /// 是否为确定笔。
    pub is_sure: bool,
    pub(crate) used_to_be_sure: bool,
    /// 记录虚拟结束点序列（用于回退/恢复）。
    pub sure_end: Vec<usize>,
    /// 所属线段索引。
    pub seg_idx: Option<usize>,
    /// 父线段索引。
    pub parent_seg_idx: Option<usize>,
    #[serde(default)]
    /// 链式 next 索引。
    pub next_idx: Option<usize>,
    /// `next_idx` 指向的虚尾被移出活跃列表时保留的端点事实。
    #[serde(default)]
    pub(crate) detached_next_endpoint: Option<DetachedBiNextEndpoint>,
    #[serde(skip, default)]
    /// 关联买卖点。
    pub bsp: Option<Rc<RefCell<CBSPoint<Self>>>>,
    /// 末端峰值 K 线单元索引缓存。
    pub cached_end_klu_idx: Option<usize>,
    /// 冻结后的末端峰值 K 线单元索引。
    pub frozen_end_klu_idx: Option<usize>,
    #[serde(skip, default)]
    /// 笔级端点热缓存，避免热路径反复回查端点与方向值。
    endpoint_cache: BiEndpointCache,
    #[serde(skip, default)]
    /// 笔级指标缓存，避免热路径重复扫描同一笔覆盖的 KLU 区间。
    ///
    /// 这里使用 `Cell` 承载 `Copy` 缓存快照，避免 `RefCell` 动态借用检查
    /// 在热路径里带来的额外开销。
    metric_cache: Cell<BiMetricCache>,
}
