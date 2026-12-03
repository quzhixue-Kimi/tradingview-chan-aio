// 配置序列化/反序列化模块根
//! 序列化引擎模块
//!
//! 提供统一的配置序列化和反序列化功能

pub mod formats;
pub mod loader;
pub mod saver;

use crate::ConfigError;
use std::path::Path;

/// 配置文件格式枚举
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigFormat {
    Toml,
    Json,
    Yaml,
}

impl ConfigFormat {
    /// 从文件扩展名检测格式
    pub fn from_extension<P: AsRef<Path>>(path: P) -> Result<Self, ConfigError> {
        let path = path.as_ref();
        let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");

        match extension.to_lowercase().as_str() {
            "toml" => Ok(Self::Toml),
            "json" => Ok(Self::Json),
            "yaml" | "yml" => Ok(Self::Yaml),
            _ => Err(ConfigError::UnsupportedFormat(extension.to_string())),
        }
    }

    /// 获取格式的默认文件扩展名
    pub fn default_extension(&self) -> &'static str {
        match self {
            Self::Toml => "toml",
            Self::Json => "json",
            Self::Yaml => "yaml",
        }
    }
}

// 重导出主要接口
/// 各格式处理器
pub use formats::{JsonHandler, TomlHandler, YamlHandler};
/// 统一加载接口
pub use loader::{ConfigLoader, DefaultConfigLoader};
/// 统一保存接口
pub use saver::{ConfigSaver, DefaultConfigSaver};
