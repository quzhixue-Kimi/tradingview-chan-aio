// 多通道模块根，管理多频引擎协同运行
pub(crate) mod aligner;
mod builder;
pub(crate) mod manager;

/// 多周期引擎构建器
pub use builder::CMultiChanBuilder;
/// 多周期管理器与只读视图
pub use manager::{CMultiChan, EngineView};
