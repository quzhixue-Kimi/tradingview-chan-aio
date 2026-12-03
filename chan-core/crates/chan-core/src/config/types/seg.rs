// 段相关配置结构
//! 线段配置相关类型定义

use serde::{Deserialize, Serialize};

/// 线段算法类型枚举
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SegAlgo {
    /// 缠论特征序列算法
    #[serde(alias = "chan", alias = "Chan")]
    #[default]
    Chan,
    /// 笔中枢破坏定义 (对应 "1+1")
    #[serde(rename = "1+1")]
    OneOne,
    /// 线段破坏定义
    #[serde(alias = "break", alias = "Break")]
    Break,
}

/// 剩余元素处理方法
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LeftSegMethod {
    /// 剩余元素全部归为一个线段
    #[serde(alias = "all", alias = "All")]
    All,
    /// 若有高低点则分为两段
    #[serde(alias = "peak", alias = "Peak")]
    #[default]
    Peak,
}

/// 线段配置结构体
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CSegConfig {
    /// 线段算法类型
    pub seg_algo: SegAlgo,
    /// 剩余元素处理方法
    pub left_seg_method: LeftSegMethod,
}

impl Default for CSegConfig {
    fn default() -> Self {
        Self {
            seg_algo: SegAlgo::Chan,
            left_seg_method: LeftSegMethod::Peak,
        }
    }
}

impl CSegConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn validate(&self) -> Result<(), crate::ConfigError> {
        Ok(())
    }

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}
