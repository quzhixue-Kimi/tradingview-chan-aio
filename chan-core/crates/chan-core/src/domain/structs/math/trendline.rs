// 趋势线模块根：只保留对外导出，避免把几何定义与拟合流程压在同一文件。
mod calculator;
mod geometry;

pub use calculator::CTrendLine;
pub use geometry::{Line, Point};
