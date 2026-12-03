// trace 子模块根，封装调试/记录设施
pub mod trace_debug;
pub mod trace_flags;

/// 调试输出接口
pub use trace_debug::*;
/// 跟踪开关
pub use trace_flags::*;
