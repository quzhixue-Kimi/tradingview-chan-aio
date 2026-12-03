// 笔端点入口：集中模块接线，把峰值索引、热缓存和指标缓存接口拆开。
pub(super) use super::*;

mod hot_cache;
mod metric_cache;
mod peak_indices;
