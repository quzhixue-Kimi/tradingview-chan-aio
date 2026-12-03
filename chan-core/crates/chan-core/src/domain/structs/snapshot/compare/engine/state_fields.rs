// 引擎快照标量字段比较：集中处理顶层计数与最后确认位置字段。
use super::super::*;

/// 比较引擎快照前置标量字段。
pub(super) fn compare_engine_head(lhs: &EngineSnapshot, rhs: &EngineSnapshot) -> Option<String> {
    check_eq!(
        lhs.klu_len == rhs.klu_len,
        "klu_len {} vs {}",
        lhs.klu_len,
        rhs.klu_len
    );
    None
}

/// 比较引擎快照尾部确认位置字段。
pub(super) fn compare_engine_tail(lhs: &EngineSnapshot, rhs: &EngineSnapshot) -> Option<String> {
    check_eq!(
        lhs.last_sure_seg_start_bi_idx == rhs.last_sure_seg_start_bi_idx,
        "last_sure_seg_start_bi_idx {} vs {}",
        lhs.last_sure_seg_start_bi_idx,
        rhs.last_sure_seg_start_bi_idx
    );
    check_eq!(
        lhs.last_sure_segseg_start_bi_idx == rhs.last_sure_segseg_start_bi_idx,
        "last_sure_segseg_start_bi_idx {} vs {}",
        lhs.last_sure_segseg_start_bi_idx,
        rhs.last_sure_segseg_start_bi_idx
    );
    check_eq!(
        lhs.bbs_last_sure_pos == rhs.bbs_last_sure_pos,
        "bbs_last_sure_pos {} vs {}",
        lhs.bbs_last_sure_pos,
        rhs.bbs_last_sure_pos
    );
    check_eq!(
        lhs.bbs_last_sure_seg_idx == rhs.bbs_last_sure_seg_idx,
        "bbs_last_sure_seg_idx {} vs {}",
        lhs.bbs_last_sure_seg_idx,
        rhs.bbs_last_sure_seg_idx
    );
    check_eq!(
        lhs.sbs_last_sure_pos == rhs.sbs_last_sure_pos,
        "sbs_last_sure_pos {} vs {}",
        lhs.sbs_last_sure_pos,
        rhs.sbs_last_sure_pos
    );
    check_eq!(
        lhs.sbs_last_sure_seg_idx == rhs.sbs_last_sure_seg_idx,
        "sbs_last_sure_seg_idx {} vs {}",
        lhs.sbs_last_sure_seg_idx,
        rhs.sbs_last_sure_seg_idx
    );
    None
}
