// 笔缓存结构：集中端点热缓存和指标缓存定义。

/// 笔级指标缓存。
///
/// Python 原实现上的 `@make_cache` 语义在这里收敛为笔内缓存，
/// 用于避免买卖点与线段热路径重复扫描同一段 KLU 区间。
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct BiMetricCache {
    pub(super) member_bounds: Option<(usize, usize)>,
    /// RSI 结果缓存。
    pub(super) rsi: Option<f64>,
    /// MACD 面积缓存。
    pub(super) macd_area: Option<f64>,
    /// MACD 峰值缓存。
    pub(super) macd_peak: Option<f64>,
    /// MACD 正向半侧面积缓存。
    pub(super) macd_half_obverse: Option<f64>,
    /// MACD 反向半侧面积缓存。
    pub(super) macd_half_reverse: Option<f64>,
    /// MACD 差值缓存。
    pub(super) macd_diff: Option<f64>,
    /// MACD 斜率缓存。
    pub(super) macd_slope: Option<f64>,
    /// MACD 振幅缓存。
    pub(super) macd_amp: Option<f64>,
    /// 成交额求和缓存。
    pub(super) turnover_sum: Option<f64>,
    /// 成交量求和缓存。
    pub(super) volume_sum: Option<f64>,
    /// 成交量均值缓存。
    pub(super) volume_avg: Option<f64>,
    /// 成交额均值缓存。
    pub(super) turnover_avg: Option<f64>,
    /// 换手率均值缓存。
    pub(super) turnrate_avg: Option<f64>,
}

/// 笔级端点热缓存。
///
/// 这些值只依赖笔的起止端点与方向，适合在正式热路径上直接缓存，
/// 以避免买卖点与线段重复回查峰值 KLU。
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct BiEndpointCache {
    /// 指标扫描起点 KLU 索引缓存。
    pub(crate) metric_begin_klu_idx: Option<usize>,
    /// 指标扫描终点 KLU 索引缓存。
    pub(crate) metric_end_klu_idx: Option<usize>,
    /// 起点峰值 KLU 索引缓存。
    pub(crate) begin_klu_idx: Option<usize>,
    /// 终点峰值 KLU 索引缓存。
    pub(crate) end_klu_idx: Option<usize>,
    /// 方向起点值缓存。
    pub(crate) begin_val: Option<f64>,
    /// 方向终点值缓存。
    pub(crate) end_val: Option<f64>,
    /// 方向高点缓存。
    pub(crate) high: Option<f64>,
    /// 方向低点缓存。
    pub(crate) low: Option<f64>,
    /// 覆盖的 KLU 数量缓存。
    pub(crate) klu_cnt: Option<i32>,
}
