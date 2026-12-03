// 多通道快照性能测试工具入口
use anyhow::{Context, Result};
use chan_core::BarData;
use chan_core::common::{CFreq, resolve_runtime_path};
use chan_core::config::ChanConfig;
use chan_core::internal::multi_chan::DISABLED_TIMELINE_STRIDE;
use chan_core::multi_chan::CMultiChan;
use clap::Parser;
use csv::ReaderBuilder;
use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Parser, Debug)]
#[command(
    name = "multi_snapshot_perf",
    about = "Benchmark multi-period snapshot performance"
)]
struct Args {
    /// CSV path (default: ../test_data/klu_1m.csv)
    #[arg(long, default_value = "../test_data/klu_1m.csv")]
    input: String,

    /// Number of bars to read (0 = all)
    #[arg(long, default_value_t = 100_000)]
    limit: usize,

    /// Frequencies to benchmark (comma separated, default: 1m,5m,30m,4h)
    #[arg(long, default_value = "1m,5m,30m,4h")]
    freqs: String,

    /// Enable auto snapshot (add this flag to turn it on)
    #[arg(long, action = clap::ArgAction::SetTrue)]
    snapshot: bool,

    /// 在同一进程内重复回放同一批 bar 的次数（默认 1）。
    #[arg(long, default_value_t = 1)]
    repeat: usize,

    /// 时间线锚点步长；未指定时，纯无快照基准默认关闭时间线采样。
    #[arg(long)]
    timeline_stride: Option<usize>,
}

fn main() -> Result<()> {
    let args = Args::parse();

    let freqs: Vec<CFreq> = args
        .freqs
        .split(',')
        .map(|s| CFreq::parse(s.trim()))
        .collect::<Result<_, _>>()
        .context("invalid freqs")?;
    if freqs.is_empty() {
        return Err(anyhow::anyhow!("freq list must not be empty"));
    }
    let base_freq = freqs
        .iter()
        .min_by_key(|freq| freq.to_seconds())
        .copied()
        .unwrap();

    let input_path = resolve_runtime_path(&args.input);
    let bars = load_bars(&input_path, args.limit)
        .with_context(|| format!("failed to load {}", input_path.display()))?;

    let mut configs = HashMap::new();
    for freq in &freqs {
        configs.insert(*freq, ChanConfig::default());
    }

    println!(
        "Benchmarking {} bars across freqs {} | snapshot={} | repeat={} | timeline_stride={}",
        bars.len(),
        freqs
            .iter()
            .map(|f| f.to_string())
            .collect::<Vec<_>>()
            .join(","),
        args.snapshot,
        args.repeat,
        args.timeline_stride
            .map(|stride| stride.to_string())
            .unwrap_or_else(|| {
                if args.snapshot {
                    "default".to_string()
                } else {
                    "disabled".to_string()
                }
            })
    );

    let mut report = Report::default();
    let total_bar_count = bars.len() * args.repeat;

    for repeat_idx in 0..args.repeat {
        let mut pipeline = CMultiChan::new(freqs.clone(), configs.clone(), Some(base_freq))?;
        pipeline.set_auto_snapshot_enabled(args.snapshot);
        apply_benchmark_timeline_stride(&mut pipeline, &args)?;

        for (idx, bar) in bars.iter().enumerate() {
            let start = Instant::now();
            pipeline.push_bar(bar)?;
            report.on_bar_total += start.elapsed();

            let processed = repeat_idx * bars.len() + idx + 1;
            if processed % 50_000 == 0 {
                println!(
                    "processed {:>8} bars | on_bar avg {:?}",
                    processed,
                    report.on_bar_total / (processed as u32)
                );
            }
        }
    }

    println!("--- summary ---");
    println!("bars processed : {}", total_bar_count);
    println!("on_bar total   : {:?}", report.on_bar_total);
    println!(
        "on_bar avg     : {:?}",
        report.on_bar_total / (total_bar_count as u32)
    );

    Ok(())
}

/// 纯性能基准默认关闭时间线采样，避免把持久化锚点成本混入热路径。
fn apply_benchmark_timeline_stride(pipeline: &mut CMultiChan, args: &Args) -> Result<()> {
    let stride = match args.timeline_stride {
        Some(stride) => stride,
        None if args.snapshot => return Ok(()),
        None => DISABLED_TIMELINE_STRIDE,
    };
    pipeline
        .set_timeline_stride(stride)
        .context("failed to configure timeline_stride for benchmark")?;
    Ok(())
}

#[derive(Default)]
struct Report {
    on_bar_total: Duration,
}

fn load_bars(path: &std::path::Path, limit: usize) -> Result<Vec<BarData>> {
    let mut reader = ReaderBuilder::new().has_headers(true).from_path(path)?;
    let mut bars = Vec::new();

    for (idx, record) in reader.records().enumerate() {
        if limit > 0 && idx >= limit {
            break;
        }
        let record = record?;
        let ts = record.get(0).context("missing timestamp")?;
        let dt = chrono::NaiveDateTime::parse_from_str(ts, "%Y-%m-%d %H:%M:%S")?.and_utc();
        let open: f64 = record.get(1).context("missing open")?.parse()?;
        let high: f64 = record.get(2).context("missing high")?.parse()?;
        let low: f64 = record.get(3).context("missing low")?.parse()?;
        let close: f64 = record.get(4).context("missing close")?.parse()?;
        let volume: f64 = record.get(5).unwrap_or("0").parse().unwrap_or(0.0);

        bars.push(BarData::new(dt, open, high, low, close, volume));
    }

    Ok(bars)
}
