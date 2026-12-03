// K 线交易附加信息：集中承载成交量、成交额与扩展指标。
use crate::common::{DataField, fields};
use serde::{Deserialize, Serialize};

/// 交易附加信息（成交量/成交额/自定义指标）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TradeInfo {
    /// 成交量；热路径直接字段访问，避免字符串与哈希查找。
    volume: Option<f64>,
    /// 成交额；热路径直接字段访问，避免字符串与哈希查找。
    turnover: Option<f64>,
    /// 换手率；热路径直接字段访问，避免字符串与哈希查找。
    turnrate: Option<f64>,
    /// 非核心扩展指标；仅冷路径使用，保持顺序 `Vec`，避免引入 `HashMap`。
    extras: Vec<(String, f64)>,
}

impl TradeInfo {
    /// 创建空的交易附加信息。
    pub fn new() -> Self {
        Self::default()
    }

    /// 直接创建“仅包含成交量”的交易附加信息。
    pub fn with_volume(volume: f64) -> Self {
        Self {
            volume: Some(volume),
            turnover: None,
            turnrate: None,
            extras: Vec::new(),
        }
    }

    /// 获取成交量。
    pub fn volume(&self) -> Option<f64> {
        self.volume
    }

    /// 获取成交额。
    pub fn turnover(&self) -> Option<f64> {
        self.turnover
    }

    /// 获取换手率。
    pub fn turnrate(&self) -> Option<f64> {
        self.turnrate
    }

    /// 直接设置成交量。
    pub fn set_volume(&mut self, value: f64) {
        self.volume = Some(value);
    }

    /// 直接设置成交额。
    pub fn set_turnover(&mut self, value: f64) {
        self.turnover = Some(value);
    }

    /// 直接设置换手率。
    pub fn set_turnrate(&mut self, value: f64) {
        self.turnrate = Some(value);
    }

    /// 使用字段枚举设置指标值，避免热路径字符串分支。
    pub fn set_data_field(&mut self, field: DataField, value: f64) {
        match field {
            DataField::Volume => self.set_volume(value),
            DataField::Turnover => self.set_turnover(value),
            DataField::Turnrate => self.set_turnrate(value),
        }
    }

    /// 使用字段枚举读取指标值，避免热路径字符串分支。
    pub fn get_data_field(&self, field: DataField) -> Option<f64> {
        match field {
            DataField::Volume => self.volume(),
            DataField::Turnover => self.turnover(),
            DataField::Turnrate => self.turnrate(),
        }
    }

    /// 设置任意指标值。
    pub fn set_metric(&mut self, key: &str, value: f64) {
        match key {
            fields::FIELD_VOLUME => self.set_volume(value),
            fields::FIELD_TURNOVER => self.set_turnover(value),
            "turnrate" => self.set_turnrate(value),
            _ => {
                if let Some((_, metric_value)) = self
                    .extras
                    .iter_mut()
                    .find(|(metric_key, _)| metric_key == key)
                {
                    *metric_value = value;
                } else {
                    self.extras.push((key.to_string(), value));
                }
            }
        }
    }

    /// 获取任意指标值。
    pub fn get_metric(&self, key: &str) -> Option<f64> {
        match key {
            fields::FIELD_VOLUME => self.volume(),
            fields::FIELD_TURNOVER => self.turnover(),
            "turnrate" => self.turnrate(),
            _ => self
                .extras
                .iter()
                .find(|(metric_key, _)| metric_key == key)
                .map(|(_, value)| *value),
        }
    }

    /// 返回全部指标键值对，便于状态比对与快照检查。
    pub fn metrics_map(&self) -> Vec<(String, f64)> {
        let mut pairs = Vec::with_capacity(
            self.extras.len()
                + usize::from(self.volume.is_some())
                + usize::from(self.turnover.is_some())
                + usize::from(self.turnrate.is_some()),
        );
        if let Some(volume) = self.volume {
            pairs.push((fields::FIELD_VOLUME.to_string(), volume));
        }
        if let Some(turnover) = self.turnover {
            pairs.push((fields::FIELD_TURNOVER.to_string(), turnover));
        }
        if let Some(turnrate) = self.turnrate {
            pairs.push(("turnrate".to_string(), turnrate));
        }
        pairs.extend(self.extras.iter().cloned());
        pairs
    }
}
