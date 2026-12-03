// 笔查找模块根，协调 K 线处理与笔识别
#[allow(clippy::module_inception)]
mod bi_finder;
mod kline_processor;

pub use bi_finder::*;
/// K 线合并与分型处理
pub use kline_processor::*;
