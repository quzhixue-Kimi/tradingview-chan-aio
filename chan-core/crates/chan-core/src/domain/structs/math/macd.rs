// MACD 指标计算与结果结构
// MACD 指标实现
// 对应 pychan/Math/MACD.py

use super::MetricModel;
use serde::{Deserialize, Serialize};
use std::any::Any;

/// MACD 计算结果项
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CMacdItem {
    /// 快速 EMA
    pub fast_ema: f64,
    /// 慢速 EMA
    pub slow_ema: f64,
    /// DIF = fast_ema - slow_ema
    pub dif: f64,
    /// DEA（信号线）
    pub dea: f64,
    /// MACD 柱值（2 * (dif - dea)）
    pub macd: f64,
}

/// MACD 指标计算器
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CMACD {
    /// 历史计算结果
    macd_info: Vec<CMacdItem>,
    /// 快线周期
    fastperiod: i32,
    /// 慢线周期
    slowperiod: i32,
    /// 信号线周期
    signalperiod: i32,
}

impl CMACD {
    /// 创建 MACD 计算器
    pub fn new(fastperiod: i32, slowperiod: i32, signalperiod: i32) -> Self {
        Self {
            macd_info: Vec::new(),
            fastperiod,
            slowperiod,
            signalperiod,
        }
    }

    /// 已计算的结果数量
    pub fn len(&self) -> usize {
        self.macd_info.len()
    }

    /// 是否为空
    pub fn is_empty(&self) -> bool {
        self.macd_info.is_empty()
    }

    /// 返回周期参数
    pub fn periods(&self) -> (i32, i32, i32) {
        (self.fastperiod, self.slowperiod, self.signalperiod)
    }

    /// 获取最近一次计算结果
    pub fn last_item(&self) -> Option<&CMacdItem> {
        self.macd_info.last()
    }

    /// 获取结果序列
    pub fn items(&self) -> &[CMacdItem] {
        &self.macd_info
    }

    /// 截断结果序列（用于回滚）
    pub fn truncate(&mut self, len: usize) {
        self.macd_info.truncate(len);
    }

    /// 输入新值并计算 MACD
    pub fn add(&mut self, value: f64) -> CMacdItem {
        if self.macd_info.is_empty() {
            let item = CMacdItem {
                fast_ema: value,
                slow_ema: value,
                dif: 0.0,
                dea: 0.0,
                macd: 0.0,
            };
            self.macd_info.push(item);
            item
        } else {
            let last = &self.macd_info[self.macd_info.len() - 1];
            let fast_ema = (2.0 * value + (self.fastperiod as f64 - 1.0) * last.fast_ema)
                / (self.fastperiod as f64 + 1.0);
            let slow_ema = (2.0 * value + (self.slowperiod as f64 - 1.0) * last.slow_ema)
                / (self.slowperiod as f64 + 1.0);
            let dif = fast_ema - slow_ema;
            let dea = (2.0 * dif + (self.signalperiod as f64 - 1.0) * last.dea)
                / (self.signalperiod as f64 + 1.0);
            let macd = 2.0 * (dif - dea);

            let item = CMacdItem {
                fast_ema,
                slow_ema,
                dif,
                dea,
                macd,
            };
            self.macd_info.push(item);
            item
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MacdTail {
    /// 追加前的长度
    pub len: usize,
}

impl CMACD {
    /// 快照尾部状态
    pub fn snapshot_tail(&self) -> MacdTail {
        MacdTail {
            len: self.macd_info.len(),
        }
    }

    /// 从尾部快照恢复（截断历史）
    pub fn restore_from_tail(&mut self, tail: &MacdTail) {
        self.truncate(tail.len);
    }
}

impl MetricModel for CMACD {
    fn get_type(&self) -> &str {
        "MACD"
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}
