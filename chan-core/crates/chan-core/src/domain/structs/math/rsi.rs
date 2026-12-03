// RSI 指标计算实现
// RSI 指标实现
// 对应 pychan/Math/RSI.py

use super::MetricModel;
use serde::{Deserialize, Serialize};
use std::any::Any;

/// RSI 指标计算器
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RSI {
    /// 收盘价序列
    pub close_arr: Vec<f64>,
    /// 周期长度
    pub period: usize,
    /// 相邻差值序列
    pub diff: Vec<f64>,
    /// 平均上涨值序列
    pub up: Vec<f64>,
    /// 平均下跌值序列
    pub down: Vec<f64>,
}

impl RSI {
    /// 创建 RSI 模型
    pub fn new(period: usize) -> Self {
        Self {
            close_arr: Vec::new(),
            period,
            diff: Vec::new(),
            up: Vec::new(),
            down: Vec::new(),
        }
    }

    /// 当前序列长度
    pub fn len(&self) -> usize {
        self.close_arr.len()
    }

    /// 是否为空
    pub fn is_empty(&self) -> bool {
        self.close_arr.is_empty()
    }

    /// 截断序列（用于回滚）
    pub fn truncate(&mut self, len: usize) {
        self.close_arr.truncate(len);
        let diff_len = len.saturating_sub(1);
        self.diff.truncate(diff_len);
        self.up.truncate(self.diff.len());
        self.down.truncate(self.diff.len());
    }

    /// 添加收盘价并计算 RSI
    pub fn add(&mut self, close: f64) -> f64 {
        self.close_arr.push(close);

        if self.close_arr.len() == 1 {
            return 50.0;
        }

        // 计算差值
        let diff_value =
            self.close_arr[self.close_arr.len() - 1] - self.close_arr[self.close_arr.len() - 2];
        self.diff.push(diff_value);

        if self.diff.len() < self.period {
            // 计算上涨值和下跌值的平均
            let up_sum = self.diff.iter().filter(|&&x| x > 0.0).sum::<f64>();
            let down_sum = -self.diff.iter().filter(|&&x| x < 0.0).sum::<f64>();

            self.up.push(up_sum / self.diff.len() as f64);
            self.down.push(down_sum / self.diff.len() as f64);
        } else {
            // 使用平滑RSI算法
            let (upval, downval) = if diff_value > 0.0 {
                (diff_value, 0.0)
            } else {
                (0.0, -diff_value)
            };

            let last_up = self.up[self.up.len() - 1];
            let last_down = self.down[self.down.len() - 1];

            let new_up = (last_up * (self.period as f64 - 1.0) + upval) / self.period as f64;
            let new_down = (last_down * (self.period as f64 - 1.0) + downval) / self.period as f64;

            self.up.push(new_up);
            self.down.push(new_down);
        }

        // 计算 RS 值
        let last_down = self.down[self.down.len() - 1];
        if last_down == 0.0 {
            let last_up = self.up[self.up.len() - 1];
            return if last_up > 0.0 { 100.0 } else { 0.0 };
        }

        let rs = self.up[self.up.len() - 1] / last_down;
        100.0 - (100.0 / (1.0 + rs))
    }
}

impl MetricModel for RSI {
    fn get_type(&self) -> &str {
        "RSI"
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RsiTail {
    /// 追加前长度
    pub len: usize,
}

impl RSI {
    /// 快照尾部状态
    pub fn snapshot_tail(&self) -> RsiTail {
        RsiTail {
            len: self.close_arr.len(),
        }
    }

    /// 从尾部快照恢复
    pub fn restore_from_tail(&mut self, tail: &RsiTail) {
        self.truncate(tail.len);
    }
}
