// 结构体子模块入口，汇总各领域对象
pub mod bi;
pub mod bsp;
pub mod context;
pub mod element;
pub mod error;
pub mod kline;
pub mod math;
pub mod seg;
pub mod snapshot;
pub mod zs;
pub(crate) mod zs_combine_rules;
mod zs_extend_rules;

/// 笔相关结构
pub use bi::*;
/// 买卖点结构
pub use bsp::*;
/// 分析上下文
pub use context::*;
/// 统一元素接口与访问
pub use element::*;
/// 配置错误类型
pub use error::ConfigError;
/// K 线结构与工具
pub use kline::*;
/// 指标与数学模型
pub use math::*;
/// 线段结构
pub use seg::*;
/// 快照结构
pub use snapshot::*;
/// 中枢结构
pub use zs::*;
