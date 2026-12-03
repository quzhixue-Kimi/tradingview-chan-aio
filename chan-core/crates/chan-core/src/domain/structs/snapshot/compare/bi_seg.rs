// 笔/线段快照比较模块根：按“笔快照 / 线段快照 / 线段附属对象”拆开。
mod attachments;
mod bi;
mod seg;

/// 比较笔快照。
pub(super) fn compare_bi_snapshot(
    lhs: &crate::domain::structs::snapshot::BiSnapshot,
    rhs: &crate::domain::structs::snapshot::BiSnapshot,
) -> Option<String> {
    bi::compare_bi_snapshot(lhs, rhs)
}

/// 比较笔级线段快照。
pub(super) fn compare_seg_snapshot_bi(
    lhs: &crate::domain::structs::snapshot::SegSnapshot<crate::CBi>,
    rhs: &crate::domain::structs::snapshot::SegSnapshot<crate::CBi>,
) -> Option<String> {
    seg::compare_seg_snapshot_bi(lhs, rhs)
}

/// 比较线段级线段快照。
pub(super) fn compare_seg_snapshot_seg(
    lhs: &crate::domain::structs::snapshot::SegSegSnapshot,
    rhs: &crate::domain::structs::snapshot::SegSegSnapshot,
) -> Option<String> {
    seg::compare_seg_snapshot_seg(lhs, rhs)
}
