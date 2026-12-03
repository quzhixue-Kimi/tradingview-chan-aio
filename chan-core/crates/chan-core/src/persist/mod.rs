//! 持久化模块。
//!
//! 负责状态导出、恢复、时间线锚点和序列化格式定义。

mod serde;
mod state;

/// 序列化/反序列化工具。
pub use serde::*;
/// 持久化状态数据结构。
pub use state::*;
