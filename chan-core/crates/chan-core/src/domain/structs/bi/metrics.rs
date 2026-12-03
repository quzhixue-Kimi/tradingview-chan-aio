// 笔指标入口：集中模块接线，把 RSI、MACD 与交易指标拆到子模块。
pub(super) use super::*;

mod macd;
mod rsi;
mod trade;
