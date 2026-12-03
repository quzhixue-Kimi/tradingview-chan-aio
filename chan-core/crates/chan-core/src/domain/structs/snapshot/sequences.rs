// 序列快照：集中 K 线、笔、线段、中枢与指标的尾部快照载体。
use serde::{Deserialize, Serialize};

use crate::CKLine;
use crate::common::FxType;

/// KLC 序列的尾部快照。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct KLineSnapshot {
    /// 合并 K 线总数。
    pub(crate) klcs_len: usize,
    /// 最后一根合并 K 线。
    pub(crate) last_klc: Option<CKLine>,
    /// 上一个确认分型类型。
    pub(crate) prev_fx_type: Option<FxType>,
}

/// 笔快照：长度 + 尾部笔 + Finder 状态。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BiSnapshot {
    /// 笔列表总长度。
    pub(crate) bis_len: usize,
    /// 尾部笔快照。
    pub(crate) tail: Vec<crate::CBi>,
    /// 笔查找器状态。
    pub(crate) state: BiFinderState,
}

/// 笔查找器自身的尾部状态。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BiFinderState {
    /// 最近处理到的结束 KLC 索引。
    pub(crate) last_end_klc_idx: Option<usize>,
    /// 当前空闲 KLC 列表。
    pub(crate) free_klc_lst: Vec<usize>,
}

/// 线段快照：确认区长度 + “最后一条确认段 + 所有未确认段”。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(bound(
    serialize = "T: crate::Element + crate::ElementProvider + Serialize",
    deserialize = "T: crate::Element + crate::ElementProvider + serde::de::DeserializeOwned + Clone"
))]
pub struct SegSnapshot<T>
where
    T: crate::Element + crate::ElementProvider,
{
    /// 快照对应的正式线段状态版本号。
    pub(crate) version: u64,
    /// 不可变前缀长度。
    pub(crate) immutable_len: usize,
    /// 已确认长度。
    pub(crate) confirmed_len: usize,
    /// 尾部线段快照，顺序为 `[last_confirmed, unconfirmed...]`。
    pub(crate) tail: Vec<crate::CSeg<T>>,
}

/// 线段的线段快照。
pub type SegSegSnapshot = SegSnapshot<crate::CSeg<crate::CBi>>;

/// 中枢快照：确认区长度 + 尾部中枢 + Finder 状态。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(bound(deserialize = ""))]
pub struct ZsSnapshot<T>
where
    T: crate::Element + crate::ElementProvider + crate::SegProvider + crate::ZSProvider,
{
    /// 已确认长度。
    pub(crate) confirmed_len: usize,
    /// 不可变前缀长度。
    pub(crate) immutable_len: usize,
    /// 尾部中枢快照，保持正式顺序。
    pub(crate) tail: Vec<crate::CZS<T>>,
    /// 当前 free item 列表。
    pub(crate) free_item_lst: Vec<usize>,
    /// 最近确认位置。
    pub(crate) last_sure_pos: isize,
    /// 最近确认线段索引。
    pub(crate) last_seg_idx: usize,
}

/// 指标模型尾部快照。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MetricSnapshot {
    /// MACD 尾部状态。
    pub(crate) macd_tail: Option<super::super::math::MacdTail>,
    /// BOLL 尾部状态。
    pub(crate) boll_tail: Option<super::super::math::BollTail>,
    /// 趋势线尾部状态。
    pub(crate) trend_tails: Vec<super::super::math::TrendTail>,
    /// RSI 尾部状态。
    pub(crate) rsi_tail: Option<super::super::math::RsiTail>,
    /// KDJ 尾部状态。
    pub(crate) kdj_tail: Option<super::super::math::KdjTail>,
}
