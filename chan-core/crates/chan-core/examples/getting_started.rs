// 示例：5 分钟上手的最小多周期入口
use chan_core::prelude::*;
use chrono::TimeZone;

/// 最小示例入口：构建多周期引擎、推入几根 bar 并输出各周期统计。
fn main() -> anyhow::Result<()> {
    let freqs = CFreq::from_str_list("1m,5m,15m")?;
    let base_freq = freqs[0];

    let mut multi = CMultiChan::builder(base_freq)
        .with_shared_config(freqs.iter().copied(), ChanConfig::default())
        .build()?;

    for minute in 0..5 {
        let dt = chrono::Utc
            .with_ymd_and_hms(2024, 10, 1, 9, minute, 0)
            .unwrap();
        let close = 1.0 + minute as f64 * 0.02;
        let bar = BarData::new(dt, close - 0.01, close + 0.02, close - 0.03, close, 0.0);
        multi.push_bar(&bar)?;
    }

    for view in multi.iter_views() {
        println!(
            "{} -> KLU={}, BI={}, SEG={}",
            view.freq(),
            view.context().kline_units_len(),
            view.context().bis_len(),
            view.context().segs.len()
        );
    }

    Ok(())
}
