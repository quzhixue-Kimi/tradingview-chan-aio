// TOML 格式加载与保存实现
//! TOML格式处理器

use crate::ConfigError;
use crate::config::types::ChanConfig;

/// TOML格式处理器
pub struct TomlHandler;

impl TomlHandler {
    /// 保存配置到TOML字符串 (层次化格式)
    pub fn save(config: &ChanConfig) -> Result<String, ConfigError> {
        let toml_content = toml::to_string_pretty(config)?;
        Ok(toml_content)
    }

    /// 从TOML字符串加载配置 (层次化格式)
    pub fn load(content: &str) -> Result<ChanConfig, ConfigError> {
        let config: ChanConfig = toml::from_str(content)?;
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_toml_roundtrip() {
        let original = ChanConfig::default();
        let toml_str = TomlHandler::save(&original).unwrap();
        let loaded = TomlHandler::load(&toml_str).unwrap();
        assert_eq!(original, loaded);
    }
}
