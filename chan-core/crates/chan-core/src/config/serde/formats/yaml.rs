// YAML 格式加载与保存实现
//! YAML格式处理器

use crate::ConfigError;
use crate::config::types::ChanConfig;

/// YAML格式处理器
pub struct YamlHandler;

impl YamlHandler {
    /// 保存配置到YAML字符串 (层次化格式)
    pub fn save(config: &ChanConfig) -> Result<String, ConfigError> {
        let yaml_content = serde_yml::to_string(config)?;
        Ok(yaml_content)
    }

    /// 从YAML字符串加载配置 (层次化格式)
    pub fn load(content: &str) -> Result<ChanConfig, ConfigError> {
        let config: ChanConfig = serde_yml::from_str(content)?;
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_yaml_roundtrip() {
        let original = ChanConfig::default();
        let yaml_str = YamlHandler::save(&original).unwrap();
        let loaded = YamlHandler::load(&yaml_str).unwrap();
        assert_eq!(original, loaded);
    }
}
