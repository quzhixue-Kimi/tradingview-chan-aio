// 校验调度器，汇总规则执行
//! 配置验证器实现

use super::errors::ValidationError;
use crate::config::types::ChanConfig;

/// 配置验证器接口
pub trait ConfigValidator {
    /// 验证配置
    fn validate(&self, config: &ChanConfig) -> Result<(), Vec<ValidationError>>;
}

/// 默认验证器实现
pub struct DefaultValidator;

impl ConfigValidator for DefaultValidator {
    fn validate(&self, config: &ChanConfig) -> Result<(), Vec<ValidationError>> {
        let mut errors = Vec::new();

        // 验证各个子配置
        if let Err(e) = config.bi_config.validate() {
            errors.push(ValidationError::new("bi_config", &e.to_string()));
        }

        if let Err(e) = config.seg_config.validate() {
            errors.push(ValidationError::new("seg_config", &e.to_string()));
        }

        if let Err(e) = config.zs_config.validate() {
            errors.push(ValidationError::new("zs_config", &e.to_string()));
        }

        if let Err(e) = config.bs_point_config.validate() {
            errors.push(ValidationError::new("bs_point_config", &e.to_string()));
        }

        if let Err(e) = config.seg_bs_point_config.validate_for_seg() {
            errors.push(ValidationError::new("seg_bs_point_config", &e.to_string()));
        }

        if let Err(e) = config.global_config.validate() {
            errors.push(ValidationError::new("global_config", &e.to_string()));
        }

        if let Err(e) = config.indicators.macd.validate() {
            errors.push(ValidationError::new("indicators.macd", &e.to_string()));
        }

        if let Err(e) = config.indicators.boll.validate() {
            errors.push(ValidationError::new("indicators.boll", &e.to_string()));
        }

        if let Err(e) = config.indicators.rsi.validate() {
            errors.push(ValidationError::new("indicators.rsi", &e.to_string()));
        }

        if let Err(e) = config.indicators.kdj.validate() {
            errors.push(ValidationError::new("indicators.kdj", &e.to_string()));
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_valid_config() {
        let config = ChanConfig::default();
        let validator = DefaultValidator;
        assert!(validator.validate(&config).is_ok());
    }

    #[test]
    fn test_invalid_config() {
        let mut config = ChanConfig::default();
        config.bs_point_config.b_conf.max_bs2_rate = 1.5; // 无效值

        let validator = DefaultValidator;
        let result = validator.validate(&config);
        assert!(result.is_err());

        let errors = result.unwrap_err();
        assert!(!errors.is_empty());
    }

    #[test]
    fn rejects_invalid_seg_bsp_macd_algo() {
        let mut config = ChanConfig::default();
        config.seg_bs_point_config.b_conf.macd_algo = crate::MACDAlgo::Peak;

        let validator = DefaultValidator;
        let errors = validator
            .validate(&config)
            .expect_err("线段买卖点 MACD 非 slope/amp 必须被配置入口拦截");

        assert!(
            errors.iter().any(|e| e.field == "seg_bs_point_config"),
            "应包含线段买卖点配置错误，实际: {:?}",
            errors
        );
    }

    #[test]
    fn aggregates_multiple_invalid_fields() {
        let mut config = ChanConfig::default();
        // 指标 fast >= slow 触发 MACD 校验错误
        config.indicators.macd.fast = 30;
        config.indicators.macd.slow = 20;
        // 均值指标包含 0 触发 global_config 校验错误
        config.global_config.mean_metrics = vec![0, 3];

        let validator = DefaultValidator;
        let result = validator
            .validate(&config)
            .expect_err("应收集到多处校验错误");

        assert!(
            result.iter().any(|e| e.field == "indicators.macd"),
            "应包含指标配置错误"
        );
        assert!(
            result.iter().any(|e| e.field == "global_config"),
            "应包含全局均值指标错误"
        );
        // 至少包含两个独立错误，不应短路
        assert!(
            result.len() >= 2,
            "期望聚合多个错误，实际仅有 {}",
            result.len()
        );
    }
}
