// 示例：测试 bar 生成与合并逻辑
use chan_core::{
    common::CFreq,
    BarData,
    internal::pipeline::bar_generator::{BarGenerator, freq_start_time},
};
use chrono::{DateTime, Datelike, Duration, TimeZone, Timelike, Utc};
use std::collections::HashMap;

/// 生成连续的 1 分钟 K 线测试数据
fn generate_1min_bars(start_time: DateTime<Utc>, count: usize) -> Vec<BarData> {
    let mut bars = Vec::with_capacity(count);
    let mut time = start_time;
    let mut price = 100.0;

    for i in 0..count {
        // 模拟一些价格变动
        let open = price;
        let close = open + (i as f64 % 5.0 - 2.0);
        let high = open.max(close) + 1.0;
        let low = open.min(close) - 1.0;
        let volume = 100.0 + (i as f64 % 10.0) * 10.0;

        bars.push(BarData::new(time, open, high, low, close, volume));

        price = close;
        time += Duration::minutes(1);
    }

    bars
}

/// 生成不连续的 1 分钟 K 线测试数据（插入缺口）
fn generate_discontinuous_1min_bars(
    start_time: DateTime<Utc>,
    count: usize,
    gap_pattern: &[usize],
) -> Vec<BarData> {
    let mut bars = Vec::with_capacity(count);
    let mut time = start_time;
    let mut price = 100.0;
    let mut i = 0;

    while bars.len() < count {
        // 跳过一些时间点，制造数据不连续
        if !gap_pattern.is_empty() && i % gap_pattern.len() == 0 {
            let gap = gap_pattern[i % gap_pattern.len()];
            time += Duration::minutes(gap as i64);
            i += 1;
            continue;
        }

        // 模拟价格变动
        let open = price;
        let close = open + (i as f64 % 5.0 - 2.0);
        let high = open.max(close) + 1.0;
        let low = open.min(close) - 1.0;
        let volume = 100.0 + (i as f64 % 10.0) * 10.0;

        bars.push(BarData::new(time, open, high, low, close, volume));

        price = close;
        time += Duration::minutes(1);
        i += 1;
    }

    bars
}

/// 验证生成的 K 线时间点是否符合周期整点要求
fn verify_bar_timestamps(output_bars: &[BarData], freq: &CFreq) -> bool {
    if output_bars.is_empty() {
        tracing::error!("没有生成任何K线数据!");
        return false;
    }

    let freq_seconds = freq.to_seconds();

    for (i, bar) in output_bars.iter().enumerate() {
        // 验证每个K线的时间戳是否符合预期的整点要求
        let expected_start = freq_start_time(bar.dt, freq);

        if bar.dt != expected_start {
            tracing::error!(
                "K线 #{} 时间戳不是整点时间! 实际: {}, 应为: {}",
                i,
                bar.dt,
                expected_start
            );
            return false;
        }

        // 如果不是第一个K线，还要验证相邻K线的时间间隔
        if i > 0 {
            let prev_bar = &output_bars[i - 1];
            let expected_diff = (bar.dt - prev_bar.dt).num_seconds();

            // 时间差应该是周期的整数倍
            if expected_diff % (freq_seconds as i64) != 0 {
                tracing::error!(
                    "K线 #{} 和 K线 #{} 的时间间隔不正确! 间隔: {}秒, 应为{}秒的整数倍",
                    i - 1,
                    i,
                    expected_diff,
                    freq_seconds
                );
                return false;
            }
        }
    }

    true
}

/// 验证合成 K 线的 OHLC/成交量是否正确
fn verify_bar_data(input_bars: &[BarData], output_bars: &[BarData], freq: &CFreq) -> bool {
    // 没有输出K线
    if output_bars.is_empty() {
        tracing::error!("没有生成任何K线数据!");
        return false;
    }

    // 首先验证时间戳是否符合整点要求
    if !verify_bar_timestamps(output_bars, freq) {
        return false;
    }

    // 将输入的1分钟K线按对应的X分钟周期进行分组
    let mut grouped_bars: HashMap<DateTime<Utc>, Vec<&BarData>> = HashMap::new();

    for bar in input_bars {
        let period_start = freq_start_time(bar.dt, freq);
        grouped_bars.entry(period_start).or_default().push(bar);
    }

    // 验证每个输出K线的OHLC数据
    for output_bar in output_bars {
        // 查找对应周期的所有输入K线
        if let Some(period_bars) = grouped_bars.get(&output_bar.dt) {
            // 期望的开盘价是第一个K线的开盘价
            let expected_open = period_bars.first().unwrap().open;

            // 期望的收盘价是最后一个K线的收盘价
            let expected_close = period_bars.last().unwrap().close;

            // 期望的最高价和最低价
            let expected_high = period_bars
                .iter()
                .map(|bar| bar.high)
                .fold(f64::NEG_INFINITY, f64::max);
            let expected_low = period_bars
                .iter()
                .map(|bar| bar.low)
                .fold(f64::INFINITY, f64::min);

            // 期望的成交量
            let expected_volume: f64 = period_bars.iter().map(|bar| bar.volume).sum();

            // 检查开盘价
            if (output_bar.open - expected_open).abs() > 0.0001 {
                tracing::error!(
                    "K线 {} 开盘价不匹配! 期望: {}, 实际: {}",
                    output_bar.dt,
                    expected_open,
                    output_bar.open
                );
                return false;
            }

            // 检查收盘价
            if (output_bar.close - expected_close).abs() > 0.0001 {
                tracing::error!(
                    "K线 {} 收盘价不匹配! 期望: {}, 实际: {}",
                    output_bar.dt,
                    expected_close,
                    output_bar.close
                );
                return false;
            }

            // 检查最高价
            if (output_bar.high - expected_high).abs() > 0.0001 {
                tracing::error!(
                    "K线 {} 最高价不匹配! 期望: {}, 实际: {}",
                    output_bar.dt,
                    expected_high,
                    output_bar.high
                );
                return false;
            }

            // 检查最低价
            if (output_bar.low - expected_low).abs() > 0.0001 {
                tracing::error!(
                    "K线 {} 最低价不匹配! 期望: {}, 实际: {}",
                    output_bar.dt,
                    expected_low,
                    output_bar.low
                );
                return false;
            }

            // 检查成交量
            if (output_bar.volume - expected_volume).abs() > 0.0001 {
                tracing::error!(
                    "K线 {} 成交量不匹配! 期望: {}, 实际: {}",
                    output_bar.dt,
                    expected_volume,
                    output_bar.volume
                );
                return false;
            }
        } else {
            tracing::error!("找不到对应于时间 {} 的输入K线!", output_bar.dt);
            return false;
        }
    }

    true
}

/// 测试从连续的1分钟K线生成指定周期的K线
fn test_continuous_generation(freq_str: &str) {
    let target_freq = CFreq::parse(freq_str).expect("invalid target frequency");
    let base_freq = CFreq::parse("1m").expect("invalid base frequency");

    tracing::info!("\n测试从连续的1分钟K线生成{}K线...", freq_str);

    // 创建一个起始时间，设为一个整点时间
    // 对于周线测试，确保起始时间是周一
    let start_time = if freq_str == "1w" {
        // 2023-01-02是周一
        Utc.with_ymd_and_hms(2023, 1, 2, 0, 0, 0).unwrap()
    } else {
        Utc.with_ymd_and_hms(2023, 1, 1, 0, 0, 0).unwrap()
    };

    // 生成足够多的1分钟K线以覆盖多个目标周期
    let minutes = match freq_str {
        "3m" => 30,     // 生成10个3分钟K线
        "15m" => 150,   // 生成10个15分钟K线
        "1h" => 600,    // 生成10个小时K线
        "4h" => 2400,   // 生成10个4小时K线
        "1d" => 14400,  // 生成10个日K线 (10天 * 24小时 * 60分钟)
        "1w" => 100800, // 生成10个周K线 (10周 * 7天 * 24小时 * 60分钟)
        _ => 600,       // 默认生成600分钟的数据
    };

    let input_bars = generate_1min_bars(start_time, minutes);

    // 创建K线生成器
    let mut bar_generator = BarGenerator::new(base_freq, target_freq);

    // 存储生成的目标周期K线
    let mut output_bars = Vec::new();

    // 更新每个1分钟K线，收集生成的目标周期K线
    for bar in &input_bars {
        if let Some(new_bar) = bar_generator.update(bar) {
            tracing::debug!("生成新的{}K线: {}", freq_str, new_bar);
            output_bars.push(new_bar);
        }
    }

    // 验证生成的K线是否正确
    if verify_bar_data(&input_bars, &output_bars, &target_freq) {
        tracing::info!(
            "{}K线生成测试通过! 共生成{}个K线",
            freq_str,
            output_bars.len()
        );
    } else {
        tracing::error!("{}K线生成测试失败!", freq_str);
    }
}

/// 测试从不连续的1分钟K线生成指定周期的K线
fn test_discontinuous_generation(freq_str: &str) {
    let target_freq = CFreq::parse(freq_str).expect("invalid target frequency");
    let base_freq = CFreq::parse("1m").expect("invalid base frequency");

    tracing::info!("\n测试从不连续的1分钟K线生成{}K线...", freq_str);

    // 创建一个起始时间，对于周线测试，确保起始时间是周一
    let start_time = if freq_str == "1w" {
        // 2023-01-02是周一
        Utc.with_ymd_and_hms(2023, 1, 2, 0, 0, 0).unwrap()
    } else {
        Utc.with_ymd_and_hms(2023, 1, 1, 0, 0, 0).unwrap()
    };

    // 生成足够多的不连续1分钟K线
    let minutes = match freq_str {
        "3m" => 30,     // 生成足够多的K线来测试3分钟周期
        "15m" => 150,   // 生成足够多的K线来测试15分钟周期
        "1h" => 600,    // 生成足够多的K线来测试1小时周期
        "4h" => 2400,   // 生成足够多的K线来测试4小时周期
        "1d" => 14400,  // 生成足够多的K线来测试1天周期
        "1w" => 100800, // 生成足够多的K线来测试1周周期
        _ => 600,       // 默认生成600分钟的数据
    };

    // 定义数据不连续的模式：[1, 2] 表示在数据生成过程中，每隔一段时间跳过1分钟或2分钟
    let gap_pattern = [1, 2];
    let input_bars = generate_discontinuous_1min_bars(start_time, minutes, &gap_pattern);

    // 打印不连续K线的时间点
    tracing::info!("生成了{}条不连续的1分钟K线，时间点示例:", input_bars.len());
    for (i, bar) in input_bars.iter().enumerate().take(10) {
        tracing::debug!("  K线 #{}: 时间 {}", i, bar.dt);
    }

    // 创建K线生成器
    let mut bar_generator = BarGenerator::new(base_freq, target_freq);

    // 存储生成的目标周期K线
    let mut output_bars = Vec::new();

    // 更新每个1分钟K线，收集生成的目标周期K线
    for bar in &input_bars {
        if let Some(new_bar) = bar_generator.update(bar) {
            tracing::debug!("生成新的{}K线: {}", freq_str, new_bar);
            output_bars.push(new_bar);
        }
    }

    // 验证生成的K线是否正确
    if verify_bar_data(&input_bars, &output_bars, &target_freq) {
        tracing::info!(
            "不连续数据的{}K线生成测试通过! 共生成{}个K线",
            freq_str,
            output_bars.len()
        );
    } else {
        tracing::error!("不连续数据的{}K线生成测试失败!", freq_str);
    }
}

/// 测试从非整点开始的1分钟K线生成指定周期的K线
fn test_odd_start_time_generation(freq_str: &str) {
    let target_freq = CFreq::parse(freq_str).expect("invalid target frequency");
    let base_freq = CFreq::parse("1m").expect("invalid base frequency");

    tracing::info!("\n测试从非整点开始的1分钟K线生成{}K线...", freq_str);

    // 创建一个非整点起始时间（比如从59分开始）
    // 对于日线，使用非0点的时间；对于周线，使用非周一的时间
    let odd_start_time = match freq_str {
        "1d" => Utc.with_ymd_and_hms(2023, 1, 1, 23, 59, 0).unwrap(), // 日末
        "1w" => Utc.with_ymd_and_hms(2023, 1, 1, 0, 59, 0).unwrap(),  // 周日
        _ => Utc.with_ymd_and_hms(2023, 1, 1, 0, 59, 0).unwrap(),     // 默认59分
    };

    let freq_minutes = match freq_str {
        "1d" => 1440,  // 1天 = 24小时 * 60分钟
        "1w" => 10080, // 1周 = 7天 * 24小时 * 60分钟
        _ => (target_freq.to_seconds() / 60) as i64,
    };

    tracing::debug!(
        "使用非整点起始时间: {} 测试生成{}K线",
        odd_start_time,
        freq_str
    );

    // 生成足够多的1分钟K线以覆盖多个目标周期
    let minutes = (freq_minutes * 10) as usize; // 生成10个目标周期的数据

    let input_bars = generate_1min_bars(odd_start_time, minutes);

    // 创建K线生成器
    let mut bar_generator = BarGenerator::new(base_freq, target_freq);

    // 存储生成的目标周期K线
    let mut output_bars = Vec::new();

    // 更新每个1分钟K线，收集生成的目标周期K线
    for bar in &input_bars {
        if let Some(new_bar) = bar_generator.update(bar) {
            tracing::debug!("生成新的{}K线: {}", freq_str, new_bar);
            output_bars.push(new_bar);
        }
    }

    // 特殊验证日线和周线的时间对齐
    if freq_str == "1d" || freq_str == "1w" {
        tracing::info!("验证{}K线的时间对齐:", freq_str);
        for (i, bar) in output_bars.iter().enumerate().take(5) {
            if freq_str == "1d" {
                // 日线的小时、分钟、秒都应为0
                if bar.dt.hour() != 0 || bar.dt.minute() != 0 || bar.dt.second() != 0 {
                    tracing::error!("错误: 日K线 #{} 时间 {} 不是00:00:00!", i, bar.dt);
                } else {
                    tracing::debug!("日K线 #{} 时间 {} 正确对齐到00:00:00", i, bar.dt);
                }
            } else if freq_str == "1w" {
                // 周线应该是周一且小时、分钟、秒都为0
                if bar.dt.weekday() != chrono::Weekday::Mon
                    || bar.dt.hour() != 0
                    || bar.dt.minute() != 0
                    || bar.dt.second() != 0
                {
                    tracing::error!("错误: 周K线 #{} 时间 {} 不是周一00:00:00!", i, bar.dt);
                } else {
                    tracing::debug!("周K线 #{} 时间 {} 正确对齐到周一00:00:00", i, bar.dt);
                }
            }
        }
    }

    // 验证生成的K线时间点是否符合整点要求
    if verify_bar_timestamps(&output_bars, &target_freq) {
        tracing::info!(
            "从非整点开始的{}K线时间点正确! 共生成{}个K线",
            freq_str,
            output_bars.len()
        );
    } else {
        tracing::error!("从非整点开始的{}K线时间点测试失败!", freq_str);
        return;
    }

    // 验证生成的K线数据是否正确
    if verify_bar_data(&input_bars, &output_bars, &target_freq) {
        tracing::info!("从非整点开始的{}K线生成测试通过!", freq_str);
    } else {
        tracing::error!("从非整点开始的{}K线生成测试失败!", freq_str);
    }
}

/// bar 生成与合并逻辑示例入口
fn main() {
    tracing::info!("开始测试K线生成器的准点生成功能...");
    tracing::info!("===============================================");

    // 测试目标周期
    let test_freqs = ["3m", "15m", "1h", "4h", "1d", "1w"];

    for &freq in &test_freqs {
        // 测试连续数据
        test_continuous_generation(freq);
        tracing::info!("-----------------------------------------------");

        // 测试不连续数据
        test_discontinuous_generation(freq);
        tracing::info!("-----------------------------------------------");

        // 测试从非整点开始的数据
        test_odd_start_time_generation(freq);
        tracing::info!("===============================================");
    }

    tracing::info!("测试完成!");
}
