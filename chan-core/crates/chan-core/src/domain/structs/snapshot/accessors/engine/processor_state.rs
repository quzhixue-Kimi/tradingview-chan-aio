// K 线处理器状态访问器：集中处理逐 Bar 运行时的只读游标。
use super::super::super::*;

impl KLineProcessorState {
    /// 获取最近处理的基础 K 索引。
    pub fn last_klu_vec_idx(&self) -> Option<usize> {
        self.last_klu_vec_idx
    }

    /// 获取上一次确认的合并 K 索引。
    pub fn prev_confirmed_klc_idx(&self) -> Option<usize> {
        self.prev_confirmed_klc_idx
    }
}
