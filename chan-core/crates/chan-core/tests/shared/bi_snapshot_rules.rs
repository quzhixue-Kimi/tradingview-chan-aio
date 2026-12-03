#![allow(dead_code)]

// 笔快照断言规则：集中最小快照与恢复等价性的共享断言语义。
// 该文件会被不同测试目标按路径直接引入；单个目标往往只使用其中一部分规则，
// 因此这里显式关闭 `dead_code` 告警，避免共享断言中心反向制造噪音。

/// 笔快照最小化断言所需的原始事实。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BiSnapshotMinimalFacts {
    /// 当前配置下允许的尾部最大保留长度。
    pub expected_max_tail_len: usize,
    /// 快照实际保留的尾部长度。
    pub snapshot_tail_len: usize,
    /// 快照记录的笔总数。
    pub snapshot_bis_len: usize,
    /// 当前上下文中的活跃笔总数。
    pub actual_bis_len: usize,
    /// 快照尾部笔的业务索引。
    pub snapshot_tail_indices: Vec<usize>,
    /// 当前上下文尾部笔的业务索引。
    pub expected_tail_indices: Vec<usize>,
}

/// 笔快照恢复等价断言所需的原始事实。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BiSnapshotRestoreFacts {
    /// restore 后上下文中的活跃笔总数。
    pub actual_bis_len: usize,
    /// 期望的活跃笔总数。
    pub expected_bis_len: usize,
    /// restore 后再次捕获的笔快照总数。
    pub restored_snapshot_bis_len: usize,
    /// restore 后再次捕获的尾部笔业务索引。
    pub restored_tail_indices: Vec<usize>,
    /// 期望快照中的尾部笔业务索引。
    pub expected_tail_indices: Vec<usize>,
    /// restore 后再次捕获的最后结束 KLC 索引。
    pub restored_last_end_klc_idx: Option<usize>,
    /// 期望快照中的最后结束 KLC 索引。
    pub expected_last_end_klc_idx: Option<usize>,
    /// restore 后再次捕获的 free KLC 列表。
    pub restored_free_klc_lst: Vec<usize>,
    /// 期望快照中的 free KLC 列表。
    pub expected_free_klc_lst: Vec<usize>,
}

/// 断言笔快照满足当前正式最小化规则。
pub fn assert_bi_snapshot_minimal_facts(facts: &BiSnapshotMinimalFacts) {
    assert!(
        facts.snapshot_tail_len <= facts.expected_max_tail_len,
        "BiSnapshot tail 超过设计上限"
    );
    assert_eq!(
        facts.snapshot_bis_len, facts.actual_bis_len,
        "BiSnapshot bis_len 与当前笔数量不一致"
    );
    assert_eq!(
        facts.snapshot_tail_indices, facts.expected_tail_indices,
        "BiSnapshot tail 与实际尾部笔不一致"
    );
}

/// 断言 restore 后的笔快照仍与期望快照保持等价。
pub fn assert_bi_snapshot_restore_facts(facts: &BiSnapshotRestoreFacts) {
    assert_eq!(
        facts.actual_bis_len, facts.expected_bis_len,
        "restore 后活跃笔数量与快照不一致"
    );
    assert_eq!(
        facts.restored_snapshot_bis_len, facts.expected_bis_len,
        "restore 后 BiSnapshot bis_len 不一致"
    );
    assert_eq!(
        facts.restored_tail_indices, facts.expected_tail_indices,
        "restore 后 BiSnapshot tail 不一致"
    );
    assert_eq!(
        facts.restored_last_end_klc_idx, facts.expected_last_end_klc_idx,
        "restore 后 last_end_klc_idx 不一致"
    );
    assert_eq!(
        facts.restored_free_klc_lst, facts.expected_free_klc_lst,
        "restore 后 free_klc_lst 不一致"
    );
}
