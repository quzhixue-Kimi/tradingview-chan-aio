// 配置加载入口，处理文件或字符串读取
//! 配置加载器实现

use super::{ConfigFormat, formats};
use crate::{ConfigError, config::types::ChanConfig};
use std::path::Path;

/// 配置加载器接口
pub trait ConfigLoader {
    /// 从文件路径加载配置
    fn load_from_path<P: AsRef<Path>>(path: P) -> Result<ChanConfig, ConfigError>;

    /// 从字符串加载配置
    fn load_from_str(content: &str, format: ConfigFormat) -> Result<ChanConfig, ConfigError>;
}

/// 默认配置加载器实现
pub struct DefaultConfigLoader;

impl ConfigLoader for DefaultConfigLoader {
    fn load_from_path<P: AsRef<Path>>(path: P) -> Result<ChanConfig, ConfigError> {
        let path = path.as_ref();
        let content = std::fs::read_to_string(path)?;
        let format = ConfigFormat::from_extension(path)?;
        Self::load_from_str(&content, format)
    }

    fn load_from_str(content: &str, format: ConfigFormat) -> Result<ChanConfig, ConfigError> {
        let mut cfg = match format {
            ConfigFormat::Toml => formats::TomlHandler::load(content),
            ConfigFormat::Json => formats::JsonHandler::load(content),
            ConfigFormat::Yaml => formats::YamlHandler::load(content),
        }?;
        cfg.apply_flat_bs_types()?;
        cfg.validate()?;
        Ok(cfg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::NamedTempFile;

    #[test]
    fn test_load_from_toml_string() {
        let toml_content = r#"
            trigger_step = true
            skip_step = 0
            kl_data_check = true
            max_kl_misalign_cnt = 0
            max_kl_inconsistent_cnt = 0
            auto_skip_illegal_sub_lv = false
            print_warning = true
            print_err_time = false
            mean_metrics = []
            trend_metrics = []
            
            [bi_config]
            bi_algo = "normal"
            is_strict = true
            bi_fx_check = "Strict"
            gap_as_kl = false
            bi_end_is_peak = true
            bi_allow_sub_peak = true
        "#;

        let config = DefaultConfigLoader::load_from_str(toml_content, ConfigFormat::Toml).unwrap();
        assert_eq!(
            config.bi_config.bi_algo,
            crate::config::types::BiAlgo::Normal
        );
        assert!(config.bi_config.is_strict);
    }

    #[test]
    fn test_load_from_json_string() {
        let json_content = r#"
        {
            "trigger_step": true,
            "skip_step": 0,
            "kl_data_check": true,
            "max_kl_misalign_cnt": 0,
            "max_kl_inconsistent_cnt": 0,
            "auto_skip_illegal_sub_lv": false,
            "print_warning": true,
            "print_err_time": false,
            "mean_metrics": [],
            "trend_metrics": [],
            "bi_config": {
                "bi_algo": "normal",
                "is_strict": true,
                "bi_fx_check": "Strict",
                "gap_as_kl": false,
                "bi_end_is_peak": true,
                "bi_allow_sub_peak": true
            }
        }
        "#;

        let config = DefaultConfigLoader::load_from_str(json_content, ConfigFormat::Json).unwrap();
        assert_eq!(
            config.bi_config.bi_algo,
            crate::config::types::BiAlgo::Normal
        );
    }

    #[test]
    fn test_load_from_file() {
        // 创建有扩展名的临时文件
        let temp_file = NamedTempFile::with_suffix(".toml").unwrap();
        let toml_content = r#"
            trigger_step = false
            skip_step = 1
            kl_data_check = true
            max_kl_misalign_cnt = 0
            max_kl_inconsistent_cnt = 0
            auto_skip_illegal_sub_lv = false
            print_warning = true
            print_err_time = false
            mean_metrics = []
            trend_metrics = []
            
            [bi_config]
            bi_algo = "fx"
            is_strict = false
            bi_fx_check = "Loose"
            gap_as_kl = false
            bi_end_is_peak = true
            bi_allow_sub_peak = true
        "#;

        fs::write(temp_file.path(), toml_content).unwrap();
        let config = DefaultConfigLoader::load_from_path(temp_file.path()).unwrap();
        assert_eq!(config.bi_config.bi_algo, crate::config::types::BiAlgo::Fx);
        assert!(!config.bi_config.is_strict);
    }

    #[test]
    fn test_invalid_format() {
        let invalid_toml = "invalid toml content [";
        let result = DefaultConfigLoader::load_from_str(invalid_toml, ConfigFormat::Toml);
        assert!(result.is_err());
    }
}
