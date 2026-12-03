// 引擎模块根，组织核心行情处理流程（K线处理、笔/线段/中枢、快照等）
mod apply;
mod core;
mod metrics;
mod snapshot;

pub use core::*;

/// 频率到 KLineType 的便捷转换
pub use core::freq_to_kl_type;
