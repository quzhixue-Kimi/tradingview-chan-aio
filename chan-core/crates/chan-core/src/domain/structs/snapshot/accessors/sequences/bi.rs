// 笔快照访问器：集中处理笔快照的只读辅助接口。
use super::super::super::*;

impl BiSnapshot {
    /// 返回最近处理到的结束 KLC 索引。
    pub fn last_end_klc_idx(&self) -> Option<usize> {
        self.state.last_end_klc_idx
    }

    /// 返回当前空闲 KLC 列表。
    pub fn free_klc_lst(&self) -> &[usize] {
        &self.state.free_klc_lst
    }

    /// 返回笔总长度。
    pub fn bis_len(&self) -> usize {
        self.bis_len
    }

    /// 返回尾部笔快照。
    pub fn tail(&self) -> &[crate::CBi] {
        &self.tail
    }
}
