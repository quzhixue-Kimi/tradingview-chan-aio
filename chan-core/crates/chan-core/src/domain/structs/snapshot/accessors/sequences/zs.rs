// 中枢快照访问器：集中处理中枢快照的只读辅助接口。
use serde::de::DeserializeOwned;

use super::super::super::*;

impl<T> ZsSnapshot<T>
where
    T: crate::Element
        + crate::ElementProvider
        + crate::SegProvider
        + crate::ZSProvider
        + Clone
        + DeserializeOwned,
{
    /// 返回已确认长度。
    pub fn confirmed_len(&self) -> usize {
        self.confirmed_len
    }

    /// 返回确认尾部中枢切片。
    pub fn confirmed_tail(&self) -> &[crate::CZS<T>] {
        let len = self.confirmed_tail_len();
        &self.tail[..len]
    }

    /// 返回未确认尾部中枢切片。
    pub fn pending_tail(&self) -> &[crate::CZS<T>] {
        let len = self.confirmed_tail_len();
        &self.tail[len..]
    }

    /// 返回全部尾部中枢快照。
    pub fn tail(&self) -> &[crate::CZS<T>] {
        &self.tail
    }

    /// 返回最后一条确认中枢。
    pub fn last_confirmed(&self) -> Option<&crate::CZS<T>> {
        self.confirmed_tail().last()
    }

    /// 返回不可变前缀长度。
    pub fn immutable_len(&self) -> usize {
        self.immutable_len
    }

    /// 返回当前 `free item` 列表。
    pub fn free_item_lst(&self) -> &[usize] {
        &self.free_item_lst
    }

    /// 返回最近确认位置。
    pub fn last_sure_pos(&self) -> isize {
        self.last_sure_pos
    }

    /// 返回最近确认线段索引。
    pub fn last_seg_idx(&self) -> usize {
        self.last_seg_idx
    }

    /// 计算尾部中确认部分的长度。
    fn confirmed_tail_len(&self) -> usize {
        self.confirmed_len
            .saturating_sub(self.immutable_len)
            .min(self.tail.len())
    }
}
