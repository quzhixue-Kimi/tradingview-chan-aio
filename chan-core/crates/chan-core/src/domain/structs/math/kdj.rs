// KDJ 指标计算实现
// KDJ 指标实现
// 对应 pychan/Math/KDJ.py

use super::MetricModel;
use serde::{Deserialize, Serialize};
use std::any::Any;

/// KDJ 计算结果项
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct KDJItem {
    /// K 值
    pub k: f64,
    /// D 值
    pub d: f64,
    /// J 值
    pub j: f64,
}

/// KDJ 指标计算器
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KDJ {
    /// 最近窗口的数据点
    arr: Vec<KdjDataPoint>,
    /// 周期长度
    pub period: usize,
    /// 上一次计算结果（用于平滑）
    pub pre_kdj: KDJItem,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(crate) struct KdjDataPoint {
    /// 窗口内最高价
    high: f64,
    /// 窗口内最低价
    low: f64,
}

impl KDJ {
    /// 创建 KDJ 模型
    pub fn new(period: usize) -> Self {
        Self {
            arr: Vec::new(),
            period,
            pre_kdj: KDJItem {
                k: 50.0,
                d: 50.0,
                j: 50.0,
            },
        }
    }

    /// 添加数据并计算新 KDJ 值
    pub fn add(&mut self, high: f64, low: f64, close: f64) -> KDJItem {
        let new_point = KdjDataPoint { high, low };
        if self.arr.len() < self.period {
            self.arr.push(new_point);
        } else {
            self.arr.copy_within(1.., 0);
            let last_idx = self.arr.len() - 1;
            self.arr[last_idx] = new_point;
        }

        // 计算最高价和最低价
        let hn = self
            .arr
            .iter()
            .map(|point| point.high)
            .fold(f64::NEG_INFINITY, f64::max);
        let ln = self
            .arr
            .iter()
            .map(|point| point.low)
            .fold(f64::INFINITY, f64::min);

        // 计算未成熟随机值
        let rsv = if hn != ln {
            100.0 * (close - ln) / (hn - ln)
        } else {
            0.0
        };

        // 计算KDJ值
        let cur_k = 2.0 / 3.0 * self.pre_kdj.k + 1.0 / 3.0 * rsv;
        let cur_d = 2.0 / 3.0 * self.pre_kdj.d + 1.0 / 3.0 * cur_k;
        let cur_j = 3.0 * cur_k - 2.0 * cur_d;

        // 创建新的KDJ结果并更新上一个值
        let cur_kdj = KDJItem {
            k: cur_k,
            d: cur_d,
            j: cur_j,
        };
        self.pre_kdj = cur_kdj;

        cur_kdj
    }
}

impl MetricModel for KDJ {
    fn get_type(&self) -> &str {
        "KDJ"
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KdjTail {
    /// 周期长度
    pub period: usize,
    /// 窗口内点数量
    pub len_before: usize,
    /// 上一次 KDJ 值
    pub pre_kdj: KDJItem,
}

impl KDJ {
    /// 快照尾部状态（用于增量恢复）
    pub fn snapshot_tail(&self) -> KdjTail {
        KdjTail {
            period: self.period,
            len_before: self.arr.len(),
            pre_kdj: self.pre_kdj.clone(),
        }
    }

    /// 用尾部数据覆盖当前状态
    pub fn overwrite_tail_points(
        &mut self,
        period: usize,
        points: &[(f64, f64)],
        pre_kdj: &KDJItem,
    ) {
        self.period = period;
        self.arr.clear();
        self.arr.reserve(points.len());
        for (high, low) in points {
            self.arr.push(KdjDataPoint {
                high: *high,
                low: *low,
            });
        }
        debug_assert_eq!(self.arr.len(), points.len());
        self.pre_kdj = *pre_kdj;
    }

    /// 用高低点迭代器覆盖当前状态，避免恢复路径额外分配临时向量。
    pub fn overwrite_tail_points_from_iter<I>(
        &mut self,
        period: usize,
        len: usize,
        points: I,
        pre_kdj: &KDJItem,
    ) where
        I: IntoIterator<Item = (f64, f64)>,
    {
        self.period = period;
        self.arr.clear();
        self.arr.reserve(len);
        for (high, low) in points {
            self.arr.push(KdjDataPoint { high, low });
        }
        debug_assert_eq!(self.arr.len(), len);
        self.pre_kdj = *pre_kdj;
    }

    /// 获取周期长度
    pub fn period(&self) -> usize {
        self.period
    }

    /// 当前窗口长度
    pub fn len(&self) -> usize {
        self.arr.len()
    }

    /// 是否为空
    pub fn is_empty(&self) -> bool {
        self.arr.is_empty()
    }

    /// 获取最后一个数据点
    pub fn last_point(&self) -> Option<(f64, f64)> {
        self.arr.last().map(|dp| (dp.high, dp.low))
    }

    /// 获取全部窗口点
    pub fn points(&self) -> Vec<(f64, f64)> {
        self.arr.iter().map(|dp| (dp.high, dp.low)).collect()
    }

    /// 迭代当前窗口点，供全量复核在不分配临时向量的情况下逐项比较。
    pub fn points_iter(&self) -> impl Iterator<Item = (f64, f64)> + '_ {
        self.arr.iter().map(|dp| (dp.high, dp.low))
    }
}
