// 配置保存器，输出为多种格式
//! 配置保存器实现

use super::{ConfigFormat, formats};
use crate::{ConfigError, config::types::ChanConfig};
use std::path::Path;

/// 配置保存器接口
pub trait ConfigSaver {
    /// 保存配置到文件路径
    fn save_to_path<P: AsRef<Path>>(&self, path: P) -> Result<(), ConfigError>;

    /// 保存配置到字符串
    fn save_to_str(&self, format: ConfigFormat) -> Result<String, ConfigError>;
}

/// 默认配置保存器实现
pub struct DefaultConfigSaver;

impl ConfigSaver for ChanConfig {
    fn save_to_path<P: AsRef<Path>>(&self, path: P) -> Result<(), ConfigError> {
        let path = path.as_ref();
        let format = ConfigFormat::from_extension(path)?;
        let content = self.save_to_str(format)?;
        std::fs::write(path, content)?;
        Ok(())
    }

    fn save_to_str(&self, format: ConfigFormat) -> Result<String, ConfigError> {
        match format {
            ConfigFormat::Toml => formats::TomlHandler::save(self),
            ConfigFormat::Json => formats::JsonHandler::save(self),
            ConfigFormat::Yaml => formats::YamlHandler::save(self),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::serde::ConfigLoader;
    use std::fs;
    use tempfile::NamedTempFile;

    #[test]
    fn test_save_to_json_string() {
        let config = ChanConfig::default();
        let json_content = config.save_to_str(ConfigFormat::Json).unwrap();

        // 验证生成的JSON是有效的
        let parsed: serde_json::Value = serde_json::from_str(&json_content).unwrap();
        assert!(parsed.is_object());
    }

    #[test]
    fn test_save_to_toml_string() {
        let config = ChanConfig::default();
        let toml_content = config.save_to_str(ConfigFormat::Toml).unwrap();

        // 验证生成的TOML是有效的
        let parsed: toml::Value = toml::from_str(&toml_content).unwrap();
        assert!(parsed.is_table());
    }

    #[test]
    fn test_save_to_file() {
        let config = ChanConfig::default();

        // 创建有扩展名的临时文件
        let temp_file = NamedTempFile::with_suffix(".toml").unwrap();

        config.save_to_path(temp_file.path()).unwrap();

        // 验证文件被成功写入
        let content = fs::read_to_string(temp_file.path()).unwrap();
        assert!(!content.is_empty());

        // 验证内容可以被重新解析
        let _loaded_config: ChanConfig = toml::from_str(&content).unwrap();
    }

    #[test]
    fn test_round_trip() {
        let original_config = ChanConfig::default();

        // 保存为JSON
        let json_content = original_config.save_to_str(ConfigFormat::Json).unwrap();

        // 重新加载
        let loaded_config = crate::config::serde::DefaultConfigLoader::load_from_str(
            &json_content,
            ConfigFormat::Json,
        )
        .unwrap();

        // 验证配置相等
        assert_eq!(original_config, loaded_config);
    }
}
