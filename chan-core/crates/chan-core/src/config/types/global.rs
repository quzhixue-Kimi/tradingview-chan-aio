// 全局配置项定义
//! 全局配置相关类型定义

use serde::{Deserialize, Serialize};

/// 平台类型枚举
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PlatformType {
    #[serde(rename = "crypto")]
    Crypto,
    #[serde(rename = "stock")]
    #[default]
    Stock,
    #[serde(rename = "futures")]
    Futures,
}

/// 全局配置结构体
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GlobalConfig {
    /// Extreme KLC range ratio; zero disables the Appleman extension.
    #[serde(default)]
    pub max_klc_range_ratio: f64,
    /// 是否触发步骤
    pub trigger_step: bool,
    /// 跳过步骤数
    pub skip_step: usize,
    /// K线数据检查
    pub kl_data_check: bool,
    /// 最大K线不对齐数量
    pub max_kl_misalign_cnt: usize,
    /// 最大K线不一致数量
    pub max_kl_inconsistent_cnt: usize,
    /// 自动跳过非法子级别
    pub auto_skip_illegal_sub_lv: bool,
    /// 打印警告
    pub print_warning: bool,
    /// 打印错误时间
    pub print_err_time: bool,
    /// 均值指标
    pub mean_metrics: Vec<usize>,
    /// 趋势指标
    pub trend_metrics: Vec<usize>,
}

impl Default for GlobalConfig {
    fn default() -> Self {
        Self {
            max_klc_range_ratio: 0.0,
            trigger_step: false,
            skip_step: 0,
            kl_data_check: true,
            max_kl_misalign_cnt: 2,
            max_kl_inconsistent_cnt: 5,
            auto_skip_illegal_sub_lv: false,
            print_warning: true,
            print_err_time: true,
            mean_metrics: Vec::new(),
            trend_metrics: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::GlobalConfig;

    #[test]
    fn default_matches_pychan_cchan_config_defaults() {
        let config = GlobalConfig::default();
        assert!(!config.trigger_step);
        assert_eq!(config.skip_step, 0);
        assert!(config.kl_data_check);
        assert_eq!(config.max_kl_misalign_cnt, 2);
        assert_eq!(config.max_kl_inconsistent_cnt, 5);
        assert!(!config.auto_skip_illegal_sub_lv);
        assert!(config.print_warning);
        assert!(config.print_err_time);
    }
}

impl GlobalConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn validate(&self) -> Result<(), crate::ConfigError> {
        if !self.max_klc_range_ratio.is_finite() || self.max_klc_range_ratio < 0.0 {
            return Err(crate::ConfigError::LogicError(
                "max_klc_range_ratio must be finite and >= 0".into(),
            ));
        }
        // 验证均值指标和趋势指标的有效性
        for &metric in &self.mean_metrics {
            if metric == 0 {
                return Err(crate::ConfigError::LogicError(
                    "Mean metric periods must be greater than 0".to_string(),
                ));
            }
        }

        for &metric in &self.trend_metrics {
            if metric == 0 {
                return Err(crate::ConfigError::LogicError(
                    "Trend metric periods must be greater than 0".to_string(),
                ));
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod extreme_config_tests {
    use super::*;
    #[test]
    fn invalid_ratios_are_rejected() {
        for value in [-1.0, f64::INFINITY, f64::NAN] {
            let mut c = GlobalConfig::default();
            c.max_klc_range_ratio = value;
            assert!(c.validate().is_err());
        }
    }
    #[test]
    fn old_json_configuration_defaults_to_disabled() {
        let mut v = serde_json::to_value(GlobalConfig::default()).unwrap();
        v.as_object_mut().unwrap().remove("max_klc_range_ratio");
        let c: GlobalConfig = serde_json::from_value(v).unwrap();
        assert_eq!(c.max_klc_range_ratio, 0.0);
    }
}
