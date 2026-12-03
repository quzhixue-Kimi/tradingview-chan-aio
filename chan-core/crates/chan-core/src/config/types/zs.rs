// 中枢相关配置结构
//! 中枢配置相关类型定义

use crate::common::{ChanError, ErrCode};
use serde::{Deserialize, Serialize};
use std::fmt;

/// 中枢合并模式枚举
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ZSCombineMode {
    #[serde(alias = "zs", alias = "ZS")]
    #[default]
    ZS,
    #[serde(alias = "peak", alias = "Peak")]
    Peak,
}

impl fmt::Display for ZSCombineMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZS => write!(f, "zs"),
            Self::Peak => write!(f, "peak"),
        }
    }
}

/// 中枢算法枚举
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ZSAlgo {
    #[serde(alias = "normal", alias = "Normal")]
    #[default]
    Normal,
    #[serde(alias = "over_seg", alias = "OverSeg", alias = "overSeg")]
    OverSeg,
    #[serde(alias = "auto", alias = "Auto")]
    Auto,
}

impl fmt::Display for ZSAlgo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Normal => write!(f, "normal"),
            Self::OverSeg => write!(f, "over_seg"),
            Self::Auto => write!(f, "auto"),
        }
    }
}

impl ZSAlgo {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::OverSeg => "over_seg",
            Self::Auto => "auto",
        }
    }
}

/// 中枢配置结构体
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZSConfig {
    /// 是否需要合并中枢
    pub need_combine: bool,
    /// 中枢合并模式
    pub zs_combine_mode: ZSCombineMode,
    /// 是否允许单笔中枢
    pub one_bi_zs: bool,
    /// 中枢计算算法
    pub zs_algo: ZSAlgo,
}

impl Default for ZSConfig {
    fn default() -> Self {
        Self {
            need_combine: true,
            zs_combine_mode: ZSCombineMode::ZS,
            one_bi_zs: false,
            zs_algo: ZSAlgo::Normal,
        }
    }
}

impl ZSConfig {
    pub fn new() -> Self {
        Self::default()
    }

    /// 校验中枢配置的静态约束，作为配置规则的唯一真源。
    pub fn validate(&self) -> Result<(), crate::ConfigError> {
        if self.one_bi_zs && self.zs_algo == ZSAlgo::OverSeg {
            return Err(crate::ConfigError::LogicError(
                "over_seg模式下one_bi_zs必须为false".to_string(),
            ));
        }
        Ok(())
    }

    /// 供正式运行路径调用，把配置约束统一映射为运行时错误。
    pub fn validate_runtime(&self) -> crate::common::Result<()> {
        self.validate().map_err(|err| match err {
            crate::ConfigError::LogicError(message) => {
                ChanError::Parameter(ErrCode::ParaError, message)
            }
            other => ChanError::Config(ErrCode::ConfigError, other.to_string()),
        })
    }

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::{ZSAlgo, ZSConfig};
    use crate::common::{ChanError, ErrCode};

    #[test]
    fn one_bi_zs_and_over_seg_should_fail_fast() {
        let config = ZSConfig {
            one_bi_zs: true,
            zs_algo: ZSAlgo::OverSeg,
            ..ZSConfig::default()
        };

        let err = config
            .validate()
            .expect_err("无效中枢组合必须在配置阶段报错");
        assert_eq!(
            err.to_string(),
            "Configuration logic error: over_seg模式下one_bi_zs必须为false"
        );
    }

    /// 正式运行路径必须复用同一条配置约束，并映射成统一运行时错误。
    #[test]
    fn one_bi_zs_and_over_seg_should_fail_fast_in_runtime() {
        let config = ZSConfig {
            one_bi_zs: true,
            zs_algo: ZSAlgo::OverSeg,
            ..ZSConfig::default()
        };

        let err = config
            .validate_runtime()
            .expect_err("正式路径必须复用配置约束");
        match err {
            ChanError::Parameter(code, message) => {
                assert_eq!(code, ErrCode::ParaError);
                assert_eq!(message, "over_seg模式下one_bi_zs必须为false");
            }
            other => panic!("运行时应映射成参数错误，实际为: {other}"),
        }
    }
}
