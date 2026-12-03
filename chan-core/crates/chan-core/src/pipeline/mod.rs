// pipeline 模块根，串联笔/段/中枢等查找器
mod bi_finder;
/// 笔查找与 K 线处理
pub use bi_finder::*;

mod seg_finder;
/// 线段查找
pub use seg_finder::*;

mod zs_finder;
/// 中枢查找
pub use zs_finder::*;

mod bsp_finder;
/// 买卖点查找
pub use bsp_finder::*;

/// K 线合成器
pub mod bar_generator;
