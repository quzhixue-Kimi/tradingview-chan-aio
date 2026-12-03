// 趋势线计算器：集中承载正式拟合流程，对齐 pychan/Math/TrendLine.py。
use std::f64;

use serde::{Deserialize, Serialize};

use crate::common::{Direction, TrendLineSide};
use crate::{AnalysisCore, Element, ElementProvider};

use super::{Line, Point};

/// 趋势线计算器。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CTrendLine {
    /// 计算出的趋势线（可能为空）。
    pub line: Option<Line>,
    /// 内侧/外侧趋势线。
    pub side: TrendLineSide,
}

impl CTrendLine {
    /// 创建并计算趋势线。
    pub fn new<T>(elements: &[usize], side: TrendLineSide, ctx: &AnalysisCore) -> Self
    where
        T: Element + ElementProvider,
    {
        let mut trend_line = Self { line: None, side };
        trend_line.cal::<T>(elements, ctx);
        trend_line
    }

    /// 计算趋势线。
    pub fn cal<T>(&mut self, element_indices: &[usize], ctx: &AnalysisCore)
    where
        T: Element + ElementProvider,
    {
        if element_indices.is_empty() {
            return;
        }

        let element_list = T::get_element_list(ctx);
        if element_list.is_empty() {
            return;
        }

        let all_points = self.collect_trend_points::<T>(element_indices, ctx, element_list);
        if all_points.is_empty() {
            return;
        }

        let Some(direction) = self.last_element_direction(element_indices, element_list) else {
            return;
        };

        self.fit_best_line(&all_points, direction);
    }

    /// 收集趋势线候选点，保持与 Python 一致的“倒序隔点采样”策略。
    fn collect_trend_points<T>(
        &self,
        element_indices: &[usize],
        ctx: &AnalysisCore,
        element_list: &[T],
    ) -> Vec<Point>
    where
        T: Element + ElementProvider,
    {
        let mut points = Vec::new();

        for (i, &element_idx) in element_indices.iter().rev().enumerate() {
            if i % 2 != 0 || element_idx >= element_list.len() {
                continue;
            }

            let element = &element_list[element_idx];
            if self.side == TrendLineSide::Inside {
                if let Ok(klu) = element.get_begin_klu(ctx) {
                    points.push(Point::new(klu.idx as i32, element.get_begin_val(ctx)));
                }
            } else if let Ok(klu) = element.get_end_klu(ctx) {
                points.push(Point::new(klu.idx as i32, element.get_end_val(ctx)));
            }
        }

        points
    }

    /// 获取最后一个元素的方向；越界时直接返回 `None`。
    fn last_element_direction<T>(
        &self,
        element_indices: &[usize],
        element_list: &[T],
    ) -> Option<Direction>
    where
        T: Element + ElementProvider,
    {
        let last_element_idx = *element_indices.last().unwrap_or(&0);
        (last_element_idx < element_list.len()).then(|| element_list[last_element_idx].dir())
    }

    /// 从候选点集中迭代寻找最佳趋势线。
    fn fit_best_line(&mut self, all_points: &[Point], direction: Direction) {
        let mut bench = f64::INFINITY;
        let mut current_points = all_points.to_vec();

        while !current_points.is_empty() {
            let Some((line, idx)) = self.cal_tl(&current_points, direction) else {
                break;
            };

            let distance_sum: f64 = all_points.iter().map(|point| line.cal_dis(point)).sum();
            if distance_sum < bench {
                bench = distance_sum;
                self.line = Some(line);
            }

            if idx == 0 || idx >= current_points.len() {
                break;
            }

            current_points = current_points[idx..].to_vec();
            if current_points.len() <= 1 {
                break;
            }
        }
    }

    /// 计算当前候选片段的趋势线，并返回“线 + 下一轮裁剪起点”。
    fn cal_tl(&self, candidate_points: &[Point], dir: Direction) -> Option<(Line, usize)> {
        if candidate_points.is_empty() {
            return None;
        }

        let base_point = candidate_points[0];
        let mut peak_slope = self.init_peak_slope(dir);
        let mut cut_index = 1;

        for (point_idx, point) in candidate_points.iter().enumerate().skip(1) {
            let slope = base_point.cal_slope(point);
            if Self::is_opposite_slope(dir, slope) {
                continue;
            }

            if self.should_replace_peak_slope(dir, slope, peak_slope) {
                peak_slope = slope;
                cut_index = point_idx;
            }
        }

        Some((Line::new(base_point, peak_slope), cut_index))
    }

    /// 判断当前斜率是否与方向相反。
    fn is_opposite_slope(dir: Direction, slope: f64) -> bool {
        (dir == Direction::Up && slope < 0.0) || (dir == Direction::Down && slope > 0.0)
    }

    /// 判断候选斜率是否应当替换当前峰值斜率。
    fn should_replace_peak_slope(
        &self,
        dir: Direction,
        candidate_slope: f64,
        current_peak_slope: f64,
    ) -> bool {
        if self.side == TrendLineSide::Inside {
            (dir == Direction::Up && candidate_slope > current_peak_slope)
                || (dir == Direction::Down && candidate_slope < current_peak_slope)
        } else {
            (dir == Direction::Up && candidate_slope < current_peak_slope)
                || (dir == Direction::Down && candidate_slope > current_peak_slope)
        }
    }

    /// 初始化峰值斜率。
    fn init_peak_slope(&self, dir: Direction) -> f64 {
        match self.side {
            TrendLineSide::Inside => 0.0,
            TrendLineSide::Outside => {
                if dir == Direction::Up {
                    f64::INFINITY
                } else {
                    -f64::INFINITY
                }
            }
        }
    }
}
