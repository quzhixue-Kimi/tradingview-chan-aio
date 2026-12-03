// 中枢快照比较模块根：把快照元数据比较与中枢对象比较拆开，便于顺着层级阅读。

mod model;
mod snapshot;

/// 比较中枢快照。
pub(super) fn compare_zs_snapshot<T>(
    lhs: &crate::domain::structs::snapshot::ZsSnapshot<T>,
    rhs: &crate::domain::structs::snapshot::ZsSnapshot<T>,
) -> Option<String>
where
    T: crate::Element + crate::ElementProvider + crate::SegProvider + crate::ZSProvider,
{
    snapshot::compare_zs_snapshot(lhs, rhs)
}
