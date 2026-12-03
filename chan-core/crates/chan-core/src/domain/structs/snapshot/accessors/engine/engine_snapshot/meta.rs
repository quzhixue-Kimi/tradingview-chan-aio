// 引擎快照标量访问器：集中顶层计数和最后确认位置等标量字段读取。
use super::super::super::super::*;

impl EngineSnapshot {
    /// 返回快照包含的基础 K 总数；若需要最后一根基础 K 的 id，可用 `last_bar_id()`。
    pub fn klu_len(&self) -> usize {
        self.klu_len
    }

    /// 返回快照中最后一根基础 K 的索引（`klu_len - 1`）；若快照为空则为 `None`。
    pub fn last_bar_id(&self) -> Option<usize> {
        if self.klu_len == 0 {
            None
        } else {
            Some(self.klu_len - 1)
        }
    }

    /// 返回最近确认线段的起始笔索引。
    pub fn last_sure_seg_start_bi_idx(&self) -> i32 {
        self.last_sure_seg_start_bi_idx
    }

    /// 返回最近确认线段的线段起始笔索引。
    pub fn last_sure_segseg_start_bi_idx(&self) -> i32 {
        self.last_sure_segseg_start_bi_idx
    }

    /// 返回笔买卖点最后确认位置。
    pub fn bbs_last_sure_pos(&self) -> i32 {
        self.bbs_last_sure_pos
    }

    /// 返回线段买卖点最后确认位置。
    pub fn sbs_last_sure_pos(&self) -> i32 {
        self.sbs_last_sure_pos
    }

    /// 返回笔买卖点最后确认线段索引。
    pub fn bbs_last_sure_seg_idx(&self) -> i32 {
        self.bbs_last_sure_seg_idx
    }

    /// 返回线段买卖点最后确认线段索引。
    pub fn sbs_last_sure_seg_idx(&self) -> i32 {
        self.sbs_last_sure_seg_idx
    }
}
