// 引擎快照子对象访问器：集中笔、线段、中枢和买卖点等子快照读取。
use super::super::super::super::*;

impl EngineSnapshot {
    /// 返回笔快照。
    pub fn bi_snapshot(&self) -> Option<&BiSnapshot> {
        Some(&self.bi)
    }

    /// 返回线段快照。
    pub fn seg_snapshot(&self) -> Option<&SegSnapshot<crate::CBi>> {
        Some(&self.seg)
    }

    /// 返回线段的线段快照。
    pub fn segseg_snapshot(&self) -> Option<&SegSegSnapshot> {
        Some(&self.segseg)
    }

    /// 返回笔中枢快照。
    pub fn bzs_snapshot(&self) -> Option<&ZsSnapshot<crate::CBi>> {
        Some(&self.bzs)
    }

    /// 返回线段中枢快照。
    pub fn szs_snapshot(&self) -> Option<&ZsSnapshot<crate::CSeg<crate::CBi>>> {
        Some(&self.szs)
    }

    /// 返回笔买卖点快照。
    pub fn bbs_snapshot(&self) -> Option<&BspListSnapshot> {
        Some(&self.bbs_snapshot)
    }

    /// 返回线段买卖点快照。
    pub fn sbs_snapshot(&self) -> Option<&BspListSnapshot> {
        Some(&self.sbs_snapshot)
    }
}
