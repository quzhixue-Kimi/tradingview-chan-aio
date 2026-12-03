// 引擎快照访问器模块根：把标量字段与子快照访问拆开，根文件只保留比较入口。
use super::super::super::compare::compare_engine_snapshots;
use super::super::super::*;

mod child_snapshots;
mod meta;

impl EngineSnapshot {
    /// 生成两个引擎快照之间的差异描述。
    pub fn diff(&self, other: &Self) -> Option<String> {
        compare_engine_snapshots(self, other)
    }

    /// 判断两个引擎快照是否近似相等。
    pub fn approx_eq(&self, other: &Self) -> bool {
        self.diff(other).is_none()
    }
}
