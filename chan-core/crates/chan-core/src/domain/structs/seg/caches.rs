// 线段缓存：集中承载热路径的指标缓存与中枢统计缓存。
use serde::{Deserialize, Serialize};

/// 线段级指标缓存。
///
/// 线段生成后起止端点与方向保持稳定，因此热点上的 MACD 相关计算可以安全复用。
#[derive(Debug, Clone, Copy, Default)]
pub struct SegMetricCache {
    /// MACD 斜率缓存。
    pub macd_slope: Option<f64>,
    /// MACD 振幅缓存。
    pub macd_amp: Option<f64>,
}

/// 线段挂接中枢后的多笔中枢缓存。
///
/// 这些值都由正式 `update_zs_in_seg()` 链路维护，只是为了避免
/// `BSP/T3` 热路径反复扫描 `zs_lst`；不承载额外业务语义。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct SegMultiBiZsCache {
    /// 当前缓存是否已经与 `zs_lst` 对齐。
    pub ready: bool,
    /// 当前线段命中的第一个多笔中枢索引（按 `zs_lst` 正式顺序）。
    pub first_idx: Option<usize>,
    /// 当前线段命中的最后一个多笔中枢索引（按 `zs_lst` 正式顺序）。
    pub final_idx: Option<usize>,
    /// 当前线段命中的多笔中枢数量。
    pub count: usize,
}
