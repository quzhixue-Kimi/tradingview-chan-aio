// 配置类型集合入口
//! 配置数据类型模块
//!
//! 本模块包含所有配置相关的数据类型定义，按功能域进行分离

pub mod bi;
pub mod bs_point;
pub mod global;
pub mod indicators;
pub mod main_config;
pub mod seg;
pub mod zs;

// 重新导出主要类型
/// 笔配置
pub use bi::{BiAlgo, BiConfig};
/// 买卖点配置
pub use bs_point::{BSPointConfig, BSPointTypeSet, CPointConfig};
/// 全局配置
pub use global::GlobalConfig;
/// 指标配置组
pub use indicators::{BollConfig, IndicatorConfigs, KDJConfig, MACDConfig, RsiConfig};
/// 主配置结构
pub use main_config::{ChanConfig, ChanCoreConfig};
/// 线段配置
pub use seg::{CSegConfig, LeftSegMethod, SegAlgo};
/// 中枢配置
pub use zs::{ZSAlgo, ZSCombineMode, ZSConfig};
