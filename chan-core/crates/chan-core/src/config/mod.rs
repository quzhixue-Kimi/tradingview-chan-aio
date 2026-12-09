// 配置模块根，负责加载、校验与序列化
//! 配置系统模块
//!
//! 重构后的配置系统，提供完全层次化的配置管理功能

pub mod presets;
pub mod serde;
pub mod types;
pub mod validation;

/// 共享分析配置预设（离线分析 / 实时 API 共用）
pub use presets::analyze_config;

// 重导出主要类型和接口
/// 核心配置类型
pub use types::{
    BSPointConfig, BSPointTypeSet, BiAlgo, BiConfig, BollConfig, CPointConfig, CSegConfig,
    ChanConfig, ChanCoreConfig, GlobalConfig, IndicatorConfigs, KDJConfig, LeftSegMethod,
    MACDConfig, RsiConfig, SegAlgo, ZSAlgo, ZSCombineMode, ZSConfig,
};

/// 平台类型（跨市场适配）
pub use types::global::PlatformType;

/// 配置序列化/反序列化接口
pub use serde::{ConfigFormat, ConfigLoader, ConfigSaver, DefaultConfigLoader, DefaultConfigSaver};

/// 配置校验接口
pub use validation::{ConfigValidator, DefaultValidator, ValidationError};
