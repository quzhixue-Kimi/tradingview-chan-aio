// 定义核心 BarData 结构体及时间对齐辅助
use chrono::{DateTime, Datelike, TimeZone, Timelike, Utc};
use serde::{Deserialize, Serialize};

use crate::common::CFreq;

/// 周线对齐的 Unix 周一起点（1970-01-05 00:00:00 UTC）。
const WEEK_ALIGNMENT_ORIGIN_SECONDS: i64 = 4 * 86_400;

/// K线数据对象，存储单个K线的开高低收量等基本信息
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BarData {
    /// K线的时间戳
    #[serde(with = "chrono::serde::ts_seconds")]
    pub dt: DateTime<Utc>,
    /// 开盘价
    pub open: f64,
    /// 最高价
    pub high: f64,
    /// 最低价
    pub low: f64,
    /// 收盘价
    pub close: f64,
    /// 成交量
    pub volume: f64,
}

impl BarData {
    /// 创建一个新的K线数据对象
    pub fn new(dt: DateTime<Utc>, open: f64, high: f64, low: f64, close: f64, volume: f64) -> Self {
        // 去除微秒，保证时间精度一致
        let dt = dt.with_nanosecond(0).unwrap_or(dt);

        BarData {
            dt,
            open,
            high,
            low,
            close,
            volume,
        }
    }
}

impl std::fmt::Display for BarData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "dt={}, open={}, high={}, low={}, close={})",
            self.dt, self.open, self.high, self.low, self.close
        )
    }
}

/// 时间窗口对齐策略。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
enum TimeAlignStrategy {
    /// 以 Unix Epoch 为原点做固定秒数对齐。
    Epoch {
        /// 单个窗口的秒数。
        period_seconds: i64,
    },
    /// 以 Unix 周一为原点做周窗口对齐。
    Monday {
        /// 单个窗口的秒数。
        period_seconds: i64,
    },
}

impl TimeAlignStrategy {
    /// 根据目标频率生成对齐策略。
    fn from_freq(freq: CFreq) -> Self {
        let period_seconds = freq.to_seconds() as i64;
        if period_seconds % 604_800 == 0 {
            Self::Monday { period_seconds }
        } else {
            Self::Epoch { period_seconds }
        }
    }

    /// 将给定时间戳对齐到当前窗口起点。
    fn align_seconds(&self, ts_seconds: i64) -> i64 {
        match *self {
            Self::Epoch { period_seconds } => {
                if period_seconds <= 1 {
                    ts_seconds
                } else {
                    ts_seconds.div_euclid(period_seconds) * period_seconds
                }
            }
            Self::Monday { period_seconds } => {
                let relative = ts_seconds - WEEK_ALIGNMENT_ORIGIN_SECONDS;
                WEEK_ALIGNMENT_ORIGIN_SECONDS + relative.div_euclid(period_seconds) * period_seconds
            }
        }
    }

    /// 计算窗口结束时间戳（开区间右边界）。
    fn next_window_start_seconds(&self, window_start_seconds: i64) -> i64 {
        match *self {
            Self::Epoch { period_seconds } | Self::Monday { period_seconds } => {
                window_start_seconds + period_seconds
            }
        }
    }
}

/// 精确到秒的周期开始时间计算
///
/// 根据给定的时间和频率，计算该时间所在周期的起始时间
///
/// # Arguments
///
/// * `dt` - 输入的时间点
/// * `freq` - 周期频率对象
///
/// # Returns
///
/// 该时间点所在周期的起始时间
pub fn freq_start_time(dt: DateTime<Utc>, freq: &CFreq) -> DateTime<Utc> {
    let clean_dt = dt.with_nanosecond(0).unwrap_or(dt);
    let aligned_seconds = TimeAlignStrategy::from_freq(*freq).align_seconds(clean_dt.timestamp());
    Utc.timestamp_opt(aligned_seconds, 0).single().unwrap()
}

/// K线合成器，将基础周期K线合成为目标周期K线
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BarGenerator {
    /// 交易品种标识，可选
    pub symbol: Option<String>,
    /// 结束时间
    #[serde(with = "chrono::serde::ts_seconds_option")]
    pub end_dt: Option<DateTime<Utc>>,
    /// 基础K线周期
    pub base_freq: CFreq,
    /// 目标K线周期
    pub freq: CFreq,
    /// 目标窗口的时间对齐策略。
    align_strategy: TimeAlignStrategy,
    /// 当前正在合成的K线
    current_bar: Option<BarData>,
    /// 当前窗口起点秒戳，避免热路径反复从 `DateTime` 反解。
    current_window_start_seconds: Option<i64>,
    /// 当前窗口的右开区间结束秒戳。
    current_window_end_seconds: Option<i64>,
}

/// 父级聚合器的最小可恢复状态。
///
/// 该结构服务“完整对齐器状态持久化/恢复”。
/// 除了未完成窗口的聚合数值外，还显式保存当前窗口起点秒戳，
/// 便于在恢复到持久化尾部时精确回填生成器内部边界。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BarGeneratorState {
    /// 当前窗口起点秒戳。
    pub current_window_start_seconds: Option<i64>,
    /// 当前未完成窗口的聚合数值。
    pub current_bar: Option<BarGeneratorBarState>,
}

/// 父级未完成窗口的最小聚合数值状态。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BarGeneratorBarState {
    /// 当前窗口开盘价。
    pub open: f64,
    /// 当前窗口最高价。
    pub high: f64,
    /// 当前窗口最低价。
    pub low: f64,
    /// 当前窗口收盘价。
    pub close: f64,
    /// 当前窗口累计成交量。
    pub volume: f64,
}

impl BarGenerator {
    /// 根据窗口起点和输入 bar 创建新的聚合窗口。
    ///
    /// 这里集中保留“窗口起点秒戳 -> `BarData.dt`”的转换规则，
    /// 避免热路径在多处重复书写相同的构造逻辑。
    #[inline]
    fn build_window_bar(window_start_seconds: i64, bar: &BarData) -> BarData {
        BarData::new(
            Utc.timestamp_opt(window_start_seconds, 0).single().unwrap(),
            bar.open,
            bar.high,
            bar.low,
            bar.close,
            bar.volume,
        )
    }

    /// 初始化当前窗口边界与聚合结果。
    ///
    /// 前置条件：
    /// - 调用方已经确认当前没有活动窗口，或需要切换到新窗口。
    ///
    /// 后置条件：
    /// - `current_window_start_seconds/current_window_end_seconds/current_bar`
    ///   三者要么同时存在，要么同时为空。
    #[inline]
    fn reset_window_from_bar(&mut self, bar_seconds: i64, bar: &BarData) {
        let window_start_seconds = self.align_strategy.align_seconds(bar_seconds);
        self.current_window_start_seconds = Some(window_start_seconds);
        self.current_window_end_seconds = Some(
            self.align_strategy
                .next_window_start_seconds(window_start_seconds),
        );
        self.current_bar = Some(Self::build_window_bar(window_start_seconds, bar));
    }

    /// 补齐当前窗口边界缓存。
    ///
    /// 该函数只做“从现有活动窗口恢复边界缓存”，不改变聚合语义。
    /// 之所以保留这段看似重复的逻辑，是因为持久化恢复后允许边界缓存为空，
    /// 这里需要在首次命中热路径时懒恢复，而不是把边界计算散落在主流程里。
    #[inline]
    fn ensure_current_window_bounds(
        align_strategy: TimeAlignStrategy,
        current_window_start_seconds: &mut Option<i64>,
        current_window_end_seconds: &mut Option<i64>,
        current_bar: &BarData,
    ) -> (i64, i64) {
        let current_start_seconds = match *current_window_start_seconds {
            Some(start_seconds) => start_seconds,
            None => {
                let start_seconds = current_bar.dt.timestamp();
                *current_window_start_seconds = Some(start_seconds);
                start_seconds
            }
        };
        let current_window_end_seconds = match *current_window_end_seconds {
            Some(end_seconds) => end_seconds,
            None => {
                let end_seconds = align_strategy.next_window_start_seconds(current_start_seconds);
                *current_window_end_seconds = Some(end_seconds);
                end_seconds
            }
        };
        (current_start_seconds, current_window_end_seconds)
    }

    /// 判断输入 bar 是否已经跨出当前窗口。
    #[inline]
    fn bar_crosses_current_window(
        bar_seconds: i64,
        current_start_seconds: i64,
        current_window_end_seconds: i64,
    ) -> bool {
        bar_seconds < current_start_seconds || bar_seconds >= current_window_end_seconds
    }

    /// 将输入 bar 吸收到当前聚合窗口。
    ///
    /// 这是父级聚合热路径，保留就地更新写法以避免额外对象分配。
    #[inline]
    fn absorb_bar_into_current(current_bar: &mut BarData, bar: &BarData) {
        if bar.high > current_bar.high {
            current_bar.high = bar.high;
        }
        if bar.low < current_bar.low {
            current_bar.low = bar.low;
        }
        current_bar.close = bar.close;
        current_bar.volume += bar.volume;
    }

    /// 创建新的K线合成器
    ///
    /// # Arguments
    ///
    /// * `base_freq` - 基础K线周期
    /// * `target_freq` - 目标K线周期
    pub fn new(base_freq: CFreq, target_freq: CFreq) -> Self {
        BarGenerator {
            symbol: None,
            end_dt: None,
            base_freq,
            freq: target_freq,
            align_strategy: TimeAlignStrategy::from_freq(target_freq),
            current_bar: None,
            current_window_start_seconds: None,
            current_window_end_seconds: None,
        }
    }

    /// 更新K线数据
    ///
    /// 根据输入的基础周期K线，更新或生成目标周期K线
    ///
    /// # Arguments
    ///
    /// * `bar` - 输入的基础周期K线
    ///
    /// # Returns
    ///
    /// 如果目标周期K线已完成，返回完整的目标周期K线，否则返回None
    #[inline]
    pub fn update(&mut self, bar: &BarData) -> Option<BarData> {
        // 如果基础周期与目标周期相同，直接返回输入的K线
        if self.base_freq.to_seconds() == self.freq.to_seconds() {
            return Some(bar.clone());
        }

        self.update_parent_bar(bar)
    }

    /// 更新父级聚合窗口。
    ///
    /// 该入口假定 `base_freq != freq`，服务多周期正式热路径，
    /// 避免重复执行“同频直接返回”的保护分支。
    #[inline]
    pub(crate) fn update_parent_bar(&mut self, bar: &BarData) -> Option<BarData> {
        debug_assert_ne!(
            self.base_freq.to_seconds(),
            self.freq.to_seconds(),
            "父级聚合入口不应用于同频直通场景"
        );

        let bar_seconds = bar.dt.timestamp();

        match &mut self.current_bar {
            None => {
                self.reset_window_from_bar(bar_seconds, bar);
                None
            }
            Some(current) => {
                let (current_start_seconds, current_window_end_seconds) =
                    Self::ensure_current_window_bounds(
                        self.align_strategy,
                        &mut self.current_window_start_seconds,
                        &mut self.current_window_end_seconds,
                        current,
                    );

                if Self::bar_crosses_current_window(
                    bar_seconds,
                    current_start_seconds,
                    current_window_end_seconds,
                ) {
                    // 跨窗口时必须先吐出上一窗口，再以当前 bar 初始化新窗口。
                    // 这里不能改成“先更新当前再判断”，否则会污染上一窗口的收盘/高低点。
                    let next_window_start_seconds = self.align_strategy.align_seconds(bar_seconds);
                    self.current_window_start_seconds = Some(next_window_start_seconds);
                    self.current_window_end_seconds = Some(
                        self.align_strategy
                            .next_window_start_seconds(next_window_start_seconds),
                    );
                    let complete_bar = std::mem::replace(
                        current,
                        Self::build_window_bar(next_window_start_seconds, bar),
                    );
                    Some(complete_bar)
                } else {
                    Self::absorb_bar_into_current(current, bar);
                    None
                }
            }
        }
    }
}

impl BarGenerator {
    /// 强制结束当前正在合成的K线，常用于回测或停盘时的收尾处理。
    ///
    /// 如果当前存在未完成的K线，则返回该K线并清空内部状态；否则返回 `None`。
    pub fn finalize_current(&mut self) -> Option<BarData> {
        self.current_window_start_seconds = None;
        self.current_window_end_seconds = None;
        self.current_bar.take()
    }

    /// 返回当前正在合成的K线快照。
    ///
    /// 若尚未开始合成，返回 `None`。
    pub fn current_bar(&self) -> Option<&BarData> {
        self.current_bar.as_ref()
    }

    /// 返回目标周期。
    pub fn target_freq(&self) -> CFreq {
        self.freq
    }

    /// 返回基础周期。
    pub fn base_freq(&self) -> CFreq {
        self.base_freq
    }

    /// 导出父级聚合器的最小可恢复状态。
    pub fn capture_state(&self) -> BarGeneratorState {
        BarGeneratorState {
            current_window_start_seconds: self.current_window_start_seconds,
            current_bar: self.current_bar.as_ref().map(|bar| BarGeneratorBarState {
                open: bar.open,
                high: bar.high,
                low: bar.low,
                close: bar.close,
                volume: bar.volume,
            }),
        }
    }

    /// 根据主状态恢复父级聚合器状态。
    ///
    /// 调用方负责保证 `base_freq/target_freq` 与当前多周期主状态一致。
    pub fn restore_state(base_freq: CFreq, target_freq: CFreq, state: &BarGeneratorState) -> Self {
        let align_strategy = TimeAlignStrategy::from_freq(target_freq);
        let current_window_end_seconds = state
            .current_window_start_seconds
            .map(|start_seconds| align_strategy.next_window_start_seconds(start_seconds));
        let current_bar = match (
            state.current_window_start_seconds,
            state.current_bar.as_ref(),
        ) {
            (Some(start_seconds), Some(bar_state)) => Some(BarData::new(
                Utc.timestamp_opt(start_seconds, 0).single().unwrap(),
                bar_state.open,
                bar_state.high,
                bar_state.low,
                bar_state.close,
                bar_state.volume,
            )),
            _ => None,
        };

        Self {
            symbol: None,
            end_dt: None,
            base_freq,
            freq: target_freq,
            align_strategy,
            current_bar,
            current_window_start_seconds: state.current_window_start_seconds,
            current_window_end_seconds,
        }
    }
}

/// 检查当前时间是否是某个周期的整点时间
///
/// # Arguments
///
/// * `current_time` - 要检查的时间点
/// * `interval` - 周期对象
///
/// # Returns
///
/// 如果是整点时间则返回true，否则返回false
pub fn is_interval_time(current_time: DateTime<Utc>, interval: &CFreq) -> bool {
    // 获取周期的秒数
    let interval_seconds = interval.to_seconds() as i64;

    // 计算当前时间的总秒数
    let total_seconds = current_time.day() as i64 * 86400
        + current_time.hour() as i64 * 3600
        + current_time.minute() as i64 * 60
        + current_time.second() as i64;

    // 对于天数的情况，检查是否在整点
    if interval_seconds >= 86_400 && interval_seconds % 604_800 != 0 {
        return total_seconds % interval_seconds == 0
            && current_time.hour() == 0
            && current_time.minute() == 0
            && current_time.second() == 0;
    }

    // 对于周线的情况，检查是否是周一的00:00:00
    if interval_seconds % 604_800 == 0 {
        // 首先检查是否是一天的开始时间
        let is_day_start =
            current_time.hour() == 0 && current_time.minute() == 0 && current_time.second() == 0;

        if !is_day_start {
            return false;
        }

        // 检查是否是周一(weekday=1)
        if current_time.weekday() != chrono::Weekday::Mon {
            return false;
        }

        // 计算从参考日期到当前日期的周数
        // 使用一个固定的参考日期：2000-01-03（这是一个周一）
        let reference_date = Utc.with_ymd_and_hms(2000, 1, 3, 0, 0, 0).unwrap();
        let days_diff = (current_time - reference_date).num_days();
        let weeks_since_reference = days_diff / 7;

        return weeks_since_reference % (interval_seconds / 604_800) == 0;
    }

    total_seconds % interval_seconds == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};

    fn minute_bar(minute: i64, base: f64) -> BarData {
        let dt =
            Utc.with_ymd_and_hms(2024, 1, 1, 9, 30, 0).unwrap() + chrono::Duration::minutes(minute);
        BarData::new(dt, base, base + 1.0, base - 1.0, base + 0.5, 10.0)
    }

    #[test]
    fn freq_start_time_aligns_minute_and_hourly() {
        let dt = Utc.with_ymd_and_hms(2024, 2, 1, 9, 30, 45).unwrap();
        let start_1m = freq_start_time(dt, &CFreq::parse("1m").unwrap());
        assert_eq!(
            start_1m,
            Utc.with_ymd_and_hms(2024, 2, 1, 9, 30, 0).unwrap()
        );

        let start_4h = freq_start_time(dt, &CFreq::parse("4h").unwrap());
        assert_eq!(
            start_4h,
            Utc.with_ymd_and_hms(2024, 2, 1, 8, 0, 0).unwrap(),
            "4 小时周期应向下对齐到整 4 小时窗口起点"
        );
    }

    #[test]
    fn freq_start_time_aligns_week_and_multi_day() {
        let dt_week = Utc.with_ymd_and_hms(2024, 1, 10, 15, 0, 0).unwrap(); // 周三
        let start_week = freq_start_time(dt_week, &CFreq::parse("1w").unwrap());
        assert_eq!(
            start_week,
            Utc.with_ymd_and_hms(2024, 1, 8, 0, 0, 0).unwrap(),
            "周线应对齐到当周周一 00:00:00"
        );

        // 1970-01-05 距 epoch 第 4 天，应对齐到 1970-01-04（3 天窗口）
        let dt_3d = Utc.with_ymd_and_hms(1970, 1, 5, 12, 0, 0).unwrap();
        let start_3d = freq_start_time(dt_3d, &CFreq::parse("3d").unwrap());
        assert_eq!(
            start_3d,
            Utc.with_ymd_and_hms(1970, 1, 4, 0, 0, 0).unwrap(),
            "多日周期应按 epoch 对齐的整数倍回落"
        );
    }

    #[test]
    fn bar_generator_rolls_on_window_boundary() {
        let mut generator =
            BarGenerator::new(CFreq::parse("1m").unwrap(), CFreq::parse("5m").unwrap());

        // 前 5 根落在同一 5m 窗口内，不应提前返回
        for i in 0..5 {
            let bar = minute_bar(i, 100.0 + i as f64);
            let out = generator.update(&bar);
            assert!(
                out.is_none(),
                "同一窗口内不应完成: idx={i}, returned={out:?}"
            );
        }

        // 第 6 根跨入新窗口，应返回上一窗口的聚合结果
        let ret = generator
            .update(&minute_bar(5, 105.0))
            .expect("应返回完成的上一窗口 K 线");
        assert_eq!(ret.dt, Utc.with_ymd_and_hms(2024, 1, 1, 9, 30, 0).unwrap());
        assert_eq!(ret.open, 100.0);
        assert_eq!(ret.close, 104.5);
        assert_eq!(ret.high, 105.0);
        assert_eq!(ret.low, 99.0);
        assert_eq!(ret.volume, 50.0);

        // finalize 应吐出正在累积的新窗口
        let tail = generator.finalize_current().expect("应存在未完成窗口");
        assert_eq!(tail.dt, Utc.with_ymd_and_hms(2024, 1, 1, 9, 35, 0).unwrap());
        assert_eq!(tail.open, 105.0);
        assert_eq!(tail.close, 105.5);
    }
}
