// 线段快照访问器：集中处理线段快照的只读辅助接口。
use serde::de::DeserializeOwned;

use super::super::super::*;

impl<T> SegSnapshot<T>
where
    T: crate::Element + crate::ElementProvider + Clone + DeserializeOwned,
{
    /// 返回已确认长度。
    pub fn confirmed_len(&self) -> usize {
        self.confirmed_len
    }

    /// 返回尾部线段快照。
    pub fn tail(&self) -> &[crate::CSeg<T>] {
        &self.tail
    }

    /// 返回最后一条确认线段。
    pub fn last_confirmed(&self) -> Option<&crate::CSeg<T>> {
        if self.confirmed_len == 0 {
            None
        } else {
            self.tail.first()
        }
    }

    /// 返回不可变前缀长度。
    pub fn immutable_len(&self) -> usize {
        self.confirmed_len.saturating_sub(1)
    }
}
