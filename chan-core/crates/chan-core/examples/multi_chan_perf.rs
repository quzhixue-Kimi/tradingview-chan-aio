// 示例：多通道性能测试脚本
use std::{
    fs::File,
    io::{BufRead, BufReader},
    path::Path,
    time::Instant,
};

use anyhow::{Context, Result};
use chan_core::common::resolve_runtime_path;
use chan_core::prelude::*;
use chrono::NaiveDateTime;

/// 拼接示例数据路径
fn data_path(relative: &str) -> String {
    resolve_runtime_path(relative)
        .to_string_lossy()
        .into_owned()
}

/// 加载配置文件（不存在时使用默认配置）
fn load_config(path: &str) -> Result<ChanConfig> {
    if Path::new(path).exists() {
        Ok(ChanConfig::from_path(path)?)
    } else {
        Ok(ChanConfig::default())
    }
}

/// 读取 CSV 数据并生成 BarData 序列
fn load_bars(csv_path: &str) -> Result<Vec<BarData>> {
    let file = File::open(csv_path).with_context(|| format!("无法打开数据文件 {csv_path}"))?;
    let reader = BufReader::new(file);
    let mut bars = Vec::new();
    for (idx, line) in reader.lines().enumerate() {
        let line = line?;
        if idx == 0 {
            continue;
        }
        let parts: Vec<&str> = line.split(',').collect();
        if parts.len() < 5 {
            continue;
        }
        let dt = NaiveDateTime::parse_from_str(parts[0], "%Y-%m-%d %H:%M:%S")?.and_utc();
        let bar = BarData::new(
            dt,
            parts[1].parse::<f64>()?,
            parts[2].parse::<f64>()?,
            parts[3].parse::<f64>()?,
            parts[4].parse::<f64>()?,
            0.0,
        );
        bars.push(bar);
    }
    Ok(bars)
}

/// 多周期性能测试入口
fn main() -> Result<()> {
    let csv_path = data_path("test_data/klu_1m.csv");
    let config_path = data_path("test_data/chan_config.toml");

    let base_config = load_config(&config_path)?;

    let mut limit: Option<usize> = None;
    let mut auto_snapshot = true;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--limit" {
            if let Some(val) = args.next() {
                let parsed = val.parse::<usize>()?;
                if parsed > 0 {
                    limit = Some(parsed);
                }
            }
        } else if arg == "--disable-snapshot" {
            auto_snapshot = false;
        } else if arg == "--auto-snapshot" {
            if let Some(val) = args.next() {
                auto_snapshot = val.parse::<bool>()?;
            }
        }
    }

    let freqs_str = ["1m", "3m", "5m", "15m", "30m", "1h"];
    let levels: Vec<CFreq> = freqs_str
        .iter()
        .map(|freq| CFreq::parse(freq).with_context(|| format!("无法解析周期 {freq}")))
        .collect::<Result<_>>()?;

    let base_freq = levels
        .iter()
        .min_by_key(|f| f.to_seconds())
        .copied()
        .expect("levels 不应为空");

    let mut multi_chan = CMultiChan::builder(base_freq)
        .with_shared_config(levels.iter().copied(), base_config.clone())
        .with_auto_snapshot(auto_snapshot)
        .build()?;

    println!("自动快照: {}", auto_snapshot);

    let mut bars = load_bars(&csv_path)?;
    if let Some(max_len) = limit {
        if bars.len() > max_len {
            bars.truncate(max_len);
        }
    }
    if bars.is_empty() {
        println!("输入数据为空，无法测试");
        return Ok(());
    }
    println!("开始测试");
    let start = Instant::now();
    for bar in &bars {
        multi_chan.push_bar(bar)?;
    }
    let elapsed = start.elapsed();
    println!("测试结果");
    let elapsed_secs = elapsed.as_secs_f64();
    let rate = bars.len() as f64 / elapsed_secs;

    println!("处理总时间: {:.4} 秒", elapsed_secs);
    println!("处理速度: {:.0} K线/秒", rate);

    println!("\n各周期统计:");
    for view in multi_chan.iter_views() {
        let freq = view.freq();
        let ctx = view.context();
        println!(
            "  {} -> KLUs: {}, KLCs: {}, Bis: {}, Segs: {}, ZS: {}",
            freq,
            ctx.klus.len(),
            ctx.klcs.len(),
            ctx.bis.len(),
            ctx.segs.len(),
            ctx.bzs.len()
        );
    }

    Ok(())
}
