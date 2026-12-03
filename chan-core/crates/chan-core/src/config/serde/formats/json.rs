// JSON 格式加载与保存实现
//! JSON格式处理器

use crate::ConfigError;
use crate::config::types::ChanConfig;

/// JSON格式处理器
pub struct JsonHandler;

impl JsonHandler {
    /// 保存配置到JSON字符串 (层次化格式)
    pub fn save(config: &ChanConfig) -> Result<String, ConfigError> {
        let json_content = serde_json::to_string_pretty(config)?;
        Ok(json_content)
    }

    /// 从JSON字符串加载配置 (层次化格式)
    pub fn load(content: &str) -> Result<ChanConfig, ConfigError> {
        let config: ChanConfig = serde_json::from_str(content)?;
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_json_roundtrip() {
        let original = ChanConfig::default();
        let json_str = JsonHandler::save(&original).unwrap();
        let loaded = JsonHandler::load(&json_str).unwrap();
        assert_eq!(original, loaded);
    }
}
