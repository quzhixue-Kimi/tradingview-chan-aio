// 指标参数配置定义
//! 技术指标配置相关类型定义

use serde::{Deserialize, Serialize};

/// 技术指标配置组合
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct IndicatorConfigs {
    /// MACD配置
    #[serde(default)]
    pub macd: MACDConfig,
    /// 布林带配置
    #[serde(default)]
    pub boll: BollConfig,
    /// RSI配置
    #[serde(default)]
    pub rsi: RsiConfig,
    /// KDJ配置
    #[serde(default)]
    pub kdj: KDJConfig,
}

impl IndicatorConfigs {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn validate(&self) -> Result<(), crate::ConfigError> {
        self.macd.validate()?;
        self.boll.validate()?;
        self.rsi.validate()?;
        self.kdj.validate()?;
        Ok(())
    }

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// MACD技术指标配置
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MACDConfig {
    /// 快线周期
    pub fast: usize,
    /// 慢线周期
    pub slow: usize,
    /// 信号线周期
    pub signal: usize,
}

impl Default for MACDConfig {
    fn default() -> Self {
        Self {
            fast: 12,
            slow: 26,
            signal: 9,
        }
    }
}

impl MACDConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn validate(&self) -> Result<(), crate::ConfigError> {
        if self.fast == 0 || self.slow == 0 || self.signal == 0 {
            return Err(crate::ConfigError::LogicError(
                "MACD periods must be greater than 0".to_string(),
            ));
        }

        if self.fast >= self.slow {
            return Err(crate::ConfigError::LogicError(
                "MACD fast period must be less than slow period".to_string(),
            ));
        }

        Ok(())
    }
}

/// 布林带指标配置
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BollConfig {
    /// 周期
    pub period: usize,
    /// 标准差倍数
    pub std_dev: f64,
}

impl Default for BollConfig {
    fn default() -> Self {
        Self {
            period: 20,
            std_dev: 2.0,
        }
    }
}

impl BollConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn validate(&self) -> Result<(), crate::ConfigError> {
        if self.period == 0 {
            return Err(crate::ConfigError::LogicError(
                "BOLL period must be greater than 0".to_string(),
            ));
        }

        if self.std_dev <= 0.0 {
            return Err(crate::ConfigError::LogicError(
                "BOLL standard deviation must be greater than 0".to_string(),
            ));
        }

        Ok(())
    }
}

/// RSI指标配置
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RsiConfig {
    /// 周期
    pub period: usize,
}

impl Default for RsiConfig {
    fn default() -> Self {
        Self { period: 14 }
    }
}

impl RsiConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn validate(&self) -> Result<(), crate::ConfigError> {
        if self.period == 0 {
            return Err(crate::ConfigError::LogicError(
                "RSI period must be greater than 0".to_string(),
            ));
        }

        Ok(())
    }
}

/// KDJ指标配置
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KDJConfig {
    /// 周期
    #[serde(rename = "n")]
    pub period: usize,
}

impl Default for KDJConfig {
    fn default() -> Self {
        Self { period: 9 }
    }
}

impl KDJConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn validate(&self) -> Result<(), crate::ConfigError> {
        if self.period == 0 {
            return Err(crate::ConfigError::LogicError(
                "KDJ period must be greater than 0".to_string(),
            ));
        }

        Ok(())
    }
}
