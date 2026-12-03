// 定义可持久化的引擎状态结构。
//
// 这里描述的是当前正式落盘模型，而不是某种兼容层：
// - `EngineState` 表示“恢复到尾部完整状态”所需的单周期事实；
// - `TimelineCp` 表示“恢复到历史锚点后继续回放”所需的最小多周期事实；
// - `MultiStateBlob` 负责把两类事实组织成唯一正式持久化格式。
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::common::CFreq;
use crate::pipeline::bar_generator::BarGeneratorState;
use crate::{
    AnalysisContext, BspListSnapshot, CBi, CSeg, ChanConfig, EngineSnapshot,
    pipeline::{BiFinder, CSegListChan, KLineProcessor, ZSList},
};

/// 版本号：每次持久化格式调整都需要显式递增。
/// v6: 笔状态新增脱离后继端点事实，用于恢复 Python `next` 对象引用语义。
/// v5: 对齐器状态改为父级聚合器最小状态表示，移除完整生成器元数据。
/// v4: 时间线锚点与对齐器状态改为顺序紧凑表示，移除重复频率元数据。
/// v3: 按天时间线快照，新增 timeline_stride/timeline。
/// v2: KLineUnit/CKLine 序列化新增 freq 字段并输出派生 kl_type。
// v7 adds extreme KLC/Eigen state and configuration fields.
// v9 preserves virtual-end and recursive fractal confirmation evidence.
pub const STATE_VERSION: u32 = 9;

#[derive(Debug, thiserror::Error)]
pub enum PersistError {
    #[error("序列化失败: {0}")]
    Serialize(#[from] bincode::Error),
    #[error("写入失败: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, thiserror::Error)]
pub enum RestoreError {
    #[error("读取失败: {0}")]
    Io(#[from] std::io::Error),
    #[error("反序列化失败: {0}")]
    Deserialize(#[from] bincode::Error),
    #[error("反序列化失败: {friendly_path} ({path}): {source}")]
    DeserializePath {
        path: String,
        friendly_path: String,
        #[source]
        source: bincode::Error,
    },
    #[error("版本不匹配: snapshot={snapshot_version}, 当前={current_version}")]
    VersionMismatch {
        snapshot_version: u32,
        current_version: u32,
    },
    #[error(
        "start_override({override_target}) 超过快照最后位置({snapshot_last_bar})，当前实现不支持向前跳跃恢复"
    )]
    StartOverrideBeyondSnapshot {
        override_target: usize,
        snapshot_last_bar: usize,
    },
    #[error("时间线缺失或无法覆盖目标位置 {target}")]
    MissingTimelineCp { target: usize },
    #[error("回退需要基础行情数据，但未提供数据源")]
    MissingReplayData,
    #[error("回放区间数据缺失或乱序: start={start}, end={end}")]
    ReplayBarGap { start: usize, end: usize },
    #[error("时间线步长无效: {0}")]
    InvalidTimelineStride(usize),
    #[error("回放过程中应用 bar 失败: {0}")]
    ReplayApply(String),
    #[error("目标时间戳({target_ts}) 早于基础起始时间({base_start_ts})")]
    TimestampBeforeStart { target_ts: i64, base_start_ts: i64 },
    #[error("目标时间戳({target_ts}) 超过持久化尾部({tail_ts})")]
    TimestampBeyondSnapshot { target_ts: i64, tail_ts: i64 },
    #[error("时间戳({target_ts}) 对应的基础 K 未在回放数据中找到")]
    TimestampNotFound { target_ts: i64 },
    #[error("multi_chan 恢复缺少基础周期 {0}")]
    MissingBaseFreq(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StateMeta {
    /// 持久化版本号
    pub version: u32,
    /// 最后一根基础 bar 的索引
    pub last_bar_id: usize,
    /// 是否启用自动快照
    pub auto_snapshot_enabled: bool,
    /// 时间线快照步长（基础周期 bar 数），>0。默认 1440（按日）。
    pub timeline_stride: usize,
    /// 基础周期第一根 bar 的 UTC 秒时间戳，用于将时间戳转换为 bar_id。
    ///
    /// 这个字段是“按时间戳恢复”路径的唯一基准起点，不能由各锚点重复定义。
    pub base_start_ts: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlignerState {
    /// 顶层持久化时使用的完整父级聚合器状态。
    ///
    /// 顺序约束：
    /// - 与 `lv_list` 过滤掉基础周期后的降序严格一致；
    /// - 恢复时不再保存额外频率元数据，而是要求调用方按这个顺序解释。
    pub parent_generators_desc: Vec<BarGeneratorState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineState {
    /// 对应周期
    pub freq: CFreq,
    /// 引擎配置
    pub config: ChanConfig,
    /// 引擎上下文（K 线、笔、线段等）
    pub ctx: AnalysisContext,
    /// 笔查找器状态
    pub bi_finder: BiFinder,
    /// 笔线段列表
    pub seg_list: CSegListChan<CBi>,
    /// 线段的线段列表
    pub segseg_list: CSegListChan<CSeg<CBi>>,
    /// 笔中枢列表
    pub bzs_list: ZSList<CBi>,
    /// 线段中枢列表
    pub szs_list: ZSList<CSeg<CBi>>,
    /// K 线处理器状态
    pub kline_processor: KLineProcessor,
    /// 笔买卖点快照
    pub bbs_snapshot: BspListSnapshot,
    /// 线段买卖点快照
    pub sbs_snapshot: BspListSnapshot,
    /// 最后确认线段起始笔索引
    pub last_sure_seg_start_bi_idx: i32,
    /// 最后确认线段的线段起始笔索引
    pub last_sure_segseg_start_bi_idx: i32,
    /// 是否逐步计算
    pub step_calculation: bool,
    /// 自动快照的最近提交态
    pub last_committed_state: Option<crate::EngineSnapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimelineCp {
    /// 对齐到的 bar_id
    pub bar_id: usize,
    /// 合并 K 线偏移（保留字段）
    pub klc_offset: usize,
    /// 对应基础周期 bar 的 UTC 秒时间戳
    pub bar_ts: i64,
    /// 恢复时间点需要的对齐器状态。
    ///
    /// 这里仅保存父级生成器序列；基础周期和周期顺序由 `MultiStateBlob`
    /// 的 `base_freq/lv_list` 统一提供，避免每个锚点重复携带同样的频率元数据。
    pub aligner: AlignerState,
    /// 各周期快照，严格按 `lv_list` 顺序保存。
    ///
    /// 时间线恢复时只允许按 `lv_list` 顺序读取，不再为每个锚点重复记录 `(freq, snapshot)`
    /// 这类可由外层唯一确定的元数据。
    ///
    /// 这里保存的是“恢复到锚点时各周期的 committed 视图”，
    /// 不是完整 `EngineState`。真正需要 replay 时，仍要结合 `engines` 里的正式尾部状态。
    pub snapshots: Vec<EngineSnapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MultiStateBlob {
    /// 元数据（版本/尾部索引/时间线等）
    pub meta: StateMeta,
    /// 基础周期
    pub base_freq: CFreq,
    /// 周期列表
    pub lv_list: Vec<CFreq>,
    /// 各周期配置
    pub configs: HashMap<CFreq, ChanConfig>,
    /// 对齐器状态
    pub aligner: AlignerState,
    /// 各周期引擎状态。
    ///
    /// 这是“恢复到持久化尾部”时的完整单周期事实，必须按 `lv_list` 一一对应。
    pub engines: Vec<EngineState>,
    /// 时间线快照。
    ///
    /// 这部分只服务于“恢复到历史锚点并继续回放”的路径。
    pub timeline: Vec<TimelineCp>,
}

#[allow(dead_code)]
pub trait Persistable {
    type Persisted: Serialize + for<'de> Deserialize<'de>;

    /// 导出当前对象的正式持久化表示。
    fn persist_state(&self) -> Self::Persisted;
    /// 从正式持久化表示恢复对象。
    fn restore_state(snapshot: &Self::Persisted) -> Result<Self, RestoreError>
    where
        Self: Sized;
}
