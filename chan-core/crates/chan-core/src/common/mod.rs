//! 通用类型模块。
//!
//! 面向外部调用方暴露频率、错误与公共枚举。

mod enums;
mod error;
mod freq;
mod path;
mod vec_restore;

/// 数据字段常量集合
pub use enums::fields;
/// 基础枚举（方向、分型、买卖点等）
pub use enums::*;
/// 统一错误与结果类型
pub use error::{ChanError, ErrCode, Result};
/// 频率类型与解析工具
pub use freq::*;
/// 运行时路径解析工具
pub use path::resolve_runtime_path;
/// 原地恢复尾部 `Vec` 的通用 helper
pub use vec_restore::restore_vec_tail_in_place;

/// trace 模块仅供内部计算链路使用。
pub(crate) use crate::infra::trace::{trace_debug, trace_flags};
