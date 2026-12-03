// 趋势模型结构与参数定义
// 趋势模型指标实现
// 对应 pychan/Math/TrendModel.py

use super::MetricModel;
use crate::common::{Result, TrendType};
use serde::{Deserialize, Serialize};
use std::any::Any;

fn python_sum(values: impl IntoIterator<Item = f64>) -> f64 {
    let mut sum: f64 = 0.0;
    let mut correction: f64 = 0.0;
    for value in values {
        let next = sum + value;
        if sum.abs() >= value.abs() {
            correction += (sum - next) + value;
        } else {
            correction += (value - next) + sum;
        }
        sum = next;
    }
    sum + correction
}

/// 趋势模型计算器（均值/最大/最小）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CTrendModel {
    /// 窗口长度
    pub t: i32,
    /// 窗口内数据
    pub arr: Vec<f64>,
    /// 趋势类型
    pub trend_type: TrendType,
}

impl CTrendModel {
    /// 创建趋势模型
    pub fn new(trend_type: TrendType, t: i32) -> Self {
        Self {
            t,
            arr: Vec::new(),
            trend_type,
        }
    }

    /// 添加新值并计算趋势指标
    pub fn add(&mut self, value: f64) -> Result<f64> {
        self.arr.push(value);
        if self.arr.len() > self.t as usize {
            self.arr = self.arr[self.arr.len() - self.t as usize..].to_vec();
        }

        match self.trend_type {
            TrendType::Mean => Ok(python_sum(self.arr.iter().copied()) / self.arr.len() as f64),
            TrendType::Max => Ok(*self
                .arr
                .iter()
                .max_by(|a, b| a.partial_cmp(b).unwrap())
                .unwrap_or(&0.0)),
            TrendType::Min => Ok(*self
                .arr
                .iter()
                .min_by(|a, b| a.partial_cmp(b).unwrap())
                .unwrap_or(&0.0)),
        }
    }
}

impl MetricModel for CTrendModel {
    fn get_type(&self) -> &str {
        "TrendModel"
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrendTail {
    /// 趋势类型
    pub trend_type: TrendType,
    /// 窗口长度
    pub t: i32,
    /// 追加前的长度
    pub len_before: usize,
    /// 被丢弃的头部元素（用于精确恢复）
    pub dropped_head: Option<f64>,
}

impl CTrendModel {
    /// 快照尾部状态
    pub fn snapshot_tail(&self) -> TrendTail {
        TrendTail {
            trend_type: self.trend_type,
            t: self.t,
            len_before: self.arr.len(),
            dropped_head: if self.arr.len() == self.t as usize {
                self.arr.first().copied()
            } else {
                None
            },
        }
    }

    /// 从尾部快照恢复
    pub fn restore_from_tail(&mut self, tail: &TrendTail) {
        self.trend_type = tail.trend_type;
        self.t = tail.t;
        while self.arr.len() > tail.len_before {
            self.arr.pop();
        }

        if self.arr.len() < tail.len_before.saturating_sub(1) {
            return;
        }

        if tail.len_before == self.t as usize {
            if let Some(head) = tail.dropped_head {
                if self.arr.len() == tail.len_before {
                    if self.arr.first().copied() != Some(head) {
                        if !self.arr.is_empty() {
                            self.arr.pop();
                        }
                        self.arr.insert(0, head);
                    }
                } else {
                    self.arr.insert(0, head);
                    while self.arr.len() > tail.len_before {
                        self.arr.pop();
                    }
                }
            }
        }
    }

    /// 获取窗口长度
    pub fn window(&self) -> i32 {
        self.t
    }
}
