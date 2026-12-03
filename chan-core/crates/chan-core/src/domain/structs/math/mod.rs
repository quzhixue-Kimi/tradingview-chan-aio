// 数学指标子模块入口，包含各种技术指标实现

mod boll;
mod kdj;
mod macd;
mod rsi;
mod trend_model;
mod trendline;
pub use boll::*;
pub use kdj::*;
pub use macd::*;
pub use rsi::*;
pub use trend_model::*;
pub use trendline::*;

use crate::common::TrendType;
use serde::{Deserialize, Serialize};
use std::any::Any;
use std::collections::HashMap;

/// 指标模型特征，所有指标实现该 trait
pub trait MetricModel {
    /// 获取指标模型类型名称
    fn get_type(&self) -> &str;

    /// 返回 Self 的 Any 视图，用于运行时类型转换
    fn as_any(&mut self) -> &mut dyn Any;
}

/// 指标容器，存储计算结果
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Metrics {
    /// MACD 指标结果
    pub macd: Option<CMacdItem>,
    /// BOLL 指标结果
    pub boll: Option<BollMetric>,
    /// RSI 指标结果
    pub rsi: Option<f64>,
    /// KDJ 指标结果
    pub kdj: Option<KDJItem>,
    /// 趋势指标结果（按趋势类型与窗口长度存储）
    pub trend: HashMap<TrendType, HashMap<i32, f64>>,
}

/// 指标模型枚举，包含各种类型的指标模型
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum MetricModelEnum {
    Macd(CMACD),
    Boll(BollModel),
    TrendModel(CTrendModel),
    Rsi(RSI),
    Kdj(KDJ),
}

impl MetricModelEnum {
    /// 获取枚举类型名称
    pub fn get_type(&self) -> &str {
        match self {
            Self::Macd(_) => "MACD",
            Self::Boll(_) => "BOLL",
            Self::TrendModel(_) => "TrendModel",
            Self::Rsi(_) => "RSI",
            Self::Kdj(_) => "KDJ",
        }
    }

    /// 获取可变 MACD 模型
    pub fn as_macd_mut(&mut self) -> Option<&mut CMACD> {
        if let Self::Macd(macd) = self {
            Some(macd)
        } else {
            None
        }
    }

    /// 获取可变 BOLL 模型
    pub fn as_boll_mut(&mut self) -> Option<&mut BollModel> {
        if let Self::Boll(boll) = self {
            Some(boll)
        } else {
            None
        }
    }

    /// 获取可变趋势模型
    pub fn as_trend_model_mut(&mut self) -> Option<&mut CTrendModel> {
        if let Self::TrendModel(trend) = self {
            Some(trend)
        } else {
            None
        }
    }

    /// 获取可变 RSI 模型
    pub fn as_rsi_mut(&mut self) -> Option<&mut RSI> {
        if let Self::Rsi(rsi) = self {
            Some(rsi)
        } else {
            None
        }
    }

    /// 获取可变 KDJ 模型
    pub fn as_kdj_mut(&mut self) -> Option<&mut KDJ> {
        if let Self::Kdj(kdj) = self {
            Some(kdj)
        } else {
            None
        }
    }
}

/// 指标模型列表，包含各种指标模型实例
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MetricModelList {
    /// 模型集合
    pub models: Vec<MetricModelEnum>,
}

impl MetricModelList {
    /// 创建空列表
    pub fn new() -> Self {
        Self { models: Vec::new() }
    }

    /// 添加 MACD 模型
    pub fn add_macd(&mut self, macd: CMACD) {
        self.models.push(MetricModelEnum::Macd(macd));
    }

    /// 添加 BOLL 模型
    pub fn add_boll(&mut self, boll: BollModel) {
        self.models.push(MetricModelEnum::Boll(boll));
    }

    /// 添加趋势模型
    pub fn add_trend_model(&mut self, trend: CTrendModel) {
        self.models.push(MetricModelEnum::TrendModel(trend));
    }

    /// 添加 RSI 模型
    pub fn add_rsi(&mut self, rsi: RSI) {
        self.models.push(MetricModelEnum::Rsi(rsi));
    }

    /// 添加 KDJ 模型
    pub fn add_kdj(&mut self, kdj: KDJ) {
        self.models.push(MetricModelEnum::Kdj(kdj));
    }
}
