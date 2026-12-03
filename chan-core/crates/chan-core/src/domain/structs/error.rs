// 领域错误定义
use thiserror::Error;

/// 配置相关错误类型
#[derive(Error, Debug)]
pub enum ConfigError {
    /// 读写配置文件的 I/O 错误
    #[error("I/O error")]
    Io(#[from] std::io::Error),

    /// TOML 反序列化错误
    #[error("TOML deserialization error")]
    TomlDeserialize(#[from] toml::de::Error),

    /// TOML 序列化错误
    #[error("TOML serialization error")]
    TomlSerialize(#[from] toml::ser::Error),

    /// JSON 序列化/反序列化错误
    #[error("JSON error")]
    Json(#[from] serde_json::Error),

    /// YAML 序列化/反序列化错误
    #[error("YAML error")]
    Yaml(#[from] serde_yml::Error),

    /// 不支持的配置文件格式
    #[error("Unsupported config file format: {0}")]
    UnsupportedFormat(String),

    /// 配置逻辑错误
    #[error("Configuration logic error: {0}")]
    LogicError(String),
}
