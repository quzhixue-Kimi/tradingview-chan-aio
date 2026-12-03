// BOLL 指标计算实现
// BOLL 指标实现
// 对应 pychan/Math/BOLL.py

use super::MetricModel;
use serde::{Deserialize, Serialize};
use std::any::Any;

/// 避免出现 0 作为分母或下界的截断
fn truncate(x: f64) -> f64 {
    if x != 0.0 { x } else { 1e-7 }
}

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

/// BOLL 计算结果
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct BollMetric {
    /// 标准差
    pub theta: f64,
    /// 上轨
    pub up: f64,
    /// 下轨
    pub down: f64,
    /// 中轨（均值）
    pub mid: f64,
}

/// BOLL 指标计算器（滑动窗口）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BollModel {
    /// 窗口长度
    n: usize,
    /// 最近的价格序列
    arr: Vec<f64>,
}

impl BollModel {
    /// 创建 BOLL 模型，n 必须大于 1
    pub fn new(n: usize) -> Self {
        assert!(n > 1, "BOLL周期必须大于1");
        Self { n, arr: Vec::new() }
    }

    /// 添加一个价格并计算 BOLL 指标
    pub fn add(&mut self, value: f64) -> BollMetric {
        self.arr.push(value);
        if self.arr.len() > self.n {
            self.arr = self.arr[self.arr.len() - self.n..].to_vec();
        }

        let len = self.arr.len() as f64;
        let ma = python_sum(self.arr.iter().copied()) / len;
        let variance = python_sum(self.arr.iter().map(|x| {
            let delta = x - ma;
            delta * delta
        })) / len;
        let theta = truncate(variance.sqrt());

        BollMetric {
            theta,
            up: ma + 2.0 * theta,
            down: truncate(ma - 2.0 * theta),
            mid: ma,
        }
    }
}

impl MetricModel for BollModel {
    fn get_type(&self) -> &str {
        "BOLL"
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BollTail {
    /// 窗口大小
    pub window: usize,
    /// 追加前的序列长度
    pub len_before: usize,
}

impl BollModel {
    /// 快照尾部状态（用于增量恢复）
    pub fn snapshot_tail(&self) -> BollTail {
        BollTail {
            window: self.n,
            len_before: self.arr.len(),
        }
    }

    /// 获取窗口大小
    pub fn window(&self) -> usize {
        self.n
    }

    /// 获取当前窗口内的值序列
    pub fn values(&self) -> &[f64] {
        &self.arr
    }
}
