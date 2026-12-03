// 元素端点快照：集中承载热路径里最常重复读取的只读事实。
use serde::{Deserialize, Serialize};

/// 元素端点快照：集中承载热路径里最常重复读取的端点事实。
///
/// 该快照只表达当前正式元素的只读数值，不改变任何业务语义；
/// 目的是减少 `CEigen/CEigenFX` 在热路径上对同一元素反复调用
/// `get_begin_klu/get_end_klu/high/low` 的成本。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ElementEndpointSnapshot {
    /// 起点 KLU 索引。
    pub begin_klu_idx: usize,
    /// 终点 KLU 索引。
    pub end_klu_idx: usize,
    /// 元素高点。
    pub high: f64,
    /// 元素低点。
    pub low: f64,
}
