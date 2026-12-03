// 引擎总快照：集中顶层载体与 K 线处理器状态。
use serde::{Deserialize, Serialize};

use super::{
    BiSnapshot, BspListSnapshot, KLineSnapshot, MetricSnapshot, SegSegSnapshot, SegSnapshot,
    ZsSnapshot,
};

/// 缠论引擎快照的顶层载体。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineSnapshot {
    /// 基础 K 线总数。
    pub(crate) klu_len: usize,
    /// 合并 K 线快照。
    pub(crate) klc: KLineSnapshot,
    /// K 线处理器状态。
    ///
    /// 当前正式快照要求完整记录处理器状态，不再保留缺字段 fallback。
    pub(crate) kline_processor: KLineProcessorState,
    /// 笔快照。
    ///
    /// 当前正式快照要求完整保存笔尾部与 Finder 状态。
    pub(crate) bi: BiSnapshot,
    /// 线段快照。
    ///
    /// 当前正式快照要求完整保存线段尾部。
    pub(crate) seg: SegSnapshot<crate::CBi>,
    /// 线段的线段快照。
    ///
    /// 当前正式快照要求完整保存线段的线段尾部。
    pub(crate) segseg: SegSegSnapshot,
    /// 笔中枢快照。
    ///
    /// 当前正式快照要求完整保存笔中枢尾部。
    pub(crate) bzs: ZsSnapshot<crate::CBi>,
    /// 线段中枢快照。
    ///
    /// 当前正式快照要求完整保存线段中枢尾部。
    pub(crate) szs: ZsSnapshot<crate::CSeg<crate::CBi>>,
    /// 指标快照。
    ///
    /// 当前正式快照要求完整保存指标尾部状态。
    pub(crate) metric: MetricSnapshot,
    /// 最近确认线段的起始笔索引。
    pub(crate) last_sure_seg_start_bi_idx: i32,
    /// 最近确认线段的线段起始笔索引。
    pub(crate) last_sure_segseg_start_bi_idx: i32,
    /// 笔买卖点序列的最后确认位置。
    pub(crate) bbs_last_sure_pos: i32,
    /// 笔买卖点序列的最后确认线段索引。
    pub(crate) bbs_last_sure_seg_idx: i32,
    /// 线段买卖点序列的最后确认位置。
    pub(crate) sbs_last_sure_pos: i32,
    /// 线段买卖点序列的最后确认线段索引。
    pub(crate) sbs_last_sure_seg_idx: i32,
    /// 笔买卖点快照。
    ///
    /// 当前正式快照要求完整保存笔买卖点尾部。
    pub(crate) bbs_snapshot: BspListSnapshot,
    /// 线段买卖点快照。
    ///
    /// 当前正式快照要求完整保存线段买卖点尾部。
    pub(crate) sbs_snapshot: BspListSnapshot,
}

/// K 线处理器状态快照。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct KLineProcessorState {
    /// 最近处理的基础 K 索引。
    pub(crate) last_klu_vec_idx: Option<usize>,
    /// 上一次确认的合并 K 索引。
    pub(crate) prev_confirmed_klc_idx: Option<usize>,
}

impl Default for EngineSnapshot {
    fn default() -> Self {
        Self {
            klu_len: 0,
            klc: KLineSnapshot::default(),
            kline_processor: KLineProcessorState::default(),
            bi: BiSnapshot::default(),
            seg: SegSnapshot {
                version: 0,
                immutable_len: 0,
                confirmed_len: 0,
                tail: Vec::new(),
            },
            segseg: SegSegSnapshot {
                version: 0,
                immutable_len: 0,
                confirmed_len: 0,
                tail: Vec::new(),
            },
            bzs: ZsSnapshot {
                confirmed_len: 0,
                immutable_len: 0,
                tail: Vec::new(),
                free_item_lst: Vec::new(),
                last_sure_pos: -1,
                last_seg_idx: 0,
            },
            szs: ZsSnapshot {
                confirmed_len: 0,
                immutable_len: 0,
                tail: Vec::new(),
                free_item_lst: Vec::new(),
                last_sure_pos: -1,
                last_seg_idx: 0,
            },
            metric: MetricSnapshot::default(),
            last_sure_seg_start_bi_idx: -1,
            last_sure_segseg_start_bi_idx: -1,
            bbs_last_sure_pos: -1,
            bbs_last_sure_seg_idx: -1,
            sbs_last_sure_pos: -1,
            sbs_last_sure_seg_idx: -1,
            bbs_snapshot: BspListSnapshot::default(),
            sbs_snapshot: BspListSnapshot::default(),
        }
    }
}
