// 趋势线几何基础：集中承载点与直线的通用计算。
use serde::{Deserialize, Serialize};
use std::f64;

/// 表示一个点的结构体（用于拟合趋势线）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Point {
    /// X 轴（通常是 K 线索引）。
    pub x: i32,
    /// Y 轴（价格）。
    pub y: f64,
}

impl Point {
    /// 创建点。
    pub fn new(x: i32, y: f64) -> Self {
        Self { x, y }
    }

    /// 计算与另一个点的斜率。
    pub fn cal_slope(&self, p: &Point) -> f64 {
        if self.x != p.x {
            (self.y - p.y) / ((self.x - p.x) as f64)
        } else {
            f64::INFINITY
        }
    }
}

/// 表示一条直线的结构体。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Line {
    /// 直线基准点。
    pub p: Point,
    /// 斜率。
    pub slope: f64,
}

impl Line {
    /// 创建直线。
    pub fn new(p: Point, slope: f64) -> Self {
        Self { p, slope }
    }

    /// 计算点到直线的距离。
    pub fn cal_dis(&self, p: &Point) -> f64 {
        let numer =
            (self.slope * (p.x as f64) - p.y + self.p.y - self.slope * (self.p.x as f64)).abs();
        let denom = (self.slope * self.slope + 1.0).sqrt();
        numer / denom
    }
}
