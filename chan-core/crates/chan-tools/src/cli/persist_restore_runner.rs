// 持久化恢复对比 runner 入口
use std::collections::HashMap;
use std::fs::File;
use std::io::Cursor;
use std::path::PathBuf;
use std::time::Instant;

use anyhow::{Context, Result, anyhow, ensure};
use chrono::{TimeZone, Utc};
use clap::Parser;
use csv::ReaderBuilder;

use chan_core::BarData;
use chan_core::common::{CFreq, resolve_runtime_path};
use chan_core::config::ChanConfig;
use chan_core::domain::EngineSnapshot;
use chan_core::multi_chan::{CMultiChan, CMultiChanBuilder};

#[derive(Debug, Parser)]
struct Args {
    #[arg(long, default_value = "../test_data/klu_1m.csv")]
    input: PathBuf,

    #[arg(long, default_value = "../test_data/chan_config.yaml")]
    config: PathBuf,

    #[arg(long, default_value = "1m,5m,30m,4h")]
    freqs: String,

    /// 0 表示处理全部数据
    #[arg(long, default_value_t = 0)]
    limit: usize,

    /// 在指定基础周期 bar 之后持久化并恢复，逗号分隔；为空则使用 --checkpoint
    #[arg(long, default_value = "")]
    checkpoints: String,

    /// 单一断点参数（当 --checkpoints 为空时使用）
    #[arg(long, default_value_t = 100_000)]
    checkpoint: usize,

    /// 恢复后每处理 N 条基础 bar 进行一次快照比对；0 表示只比对末尾
    #[arg(long, default_value_t = 0)]
    step_validate: usize,

    /// 将每次 checkpoint 的 baseline/restored 快照以 JSON 落盘
    #[arg(long)]
    log_dir: Option<PathBuf>,

    /// 是否启用完整校验（多断点+分段比对）；默认 light
    #[arg(long, default_value_t = false)]
    full: bool,

    #[arg(long, default_value_t = false)]
    progress: bool,
}

pub fn main() {
    if let Err(err) = run() {
        eprintln!("persist_restore_runner failed: {err:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let args = Args::parse();
    execute(args)
}

fn execute(args: Args) -> Result<()> {
    let input_path = resolve_runtime_path(&args.input);
    let config_path = resolve_runtime_path(&args.config);
    let freq_list = parse_freqs(&args.freqs)?;
    ensure!(
        !freq_list.is_empty(),
        "频率列表不能为空，当前参数: {}",
        args.freqs
    );

    let base_config = ChanConfig::from_path_or_default_sample(&config_path)
        .with_context(|| format!("加载配置文件 {:?} 失败", config_path))?;
    let mut config_map = HashMap::new();
    for freq in &freq_list {
        config_map.insert(*freq, base_config.clone());
    }

    let bars = load_bars(&input_path, args.limit)?;
    ensure!(!bars.is_empty(), "输入数据为空: {:?}", input_path);

    let base_freq = freq_list[0];
    let checkpoints = parse_checkpoints(&args.checkpoints, args.checkpoint, bars.len())?;

    println!(
        "📦 数据源: {:?} | limit={} | 实际加载 {} 条 | checkpoints={:?} | step_validate={} | mode={}",
        input_path,
        args.limit,
        bars.len(),
        checkpoints,
        args.step_validate,
        if args.full { "full" } else { "light" }
    );

    for (ci, checkpoint) in checkpoints.iter().enumerate() {
        run_single_checkpoint(
            ci,
            *checkpoint,
            &bars,
            &freq_list,
            &config_map,
            base_freq,
            args.step_validate,
            args.full,
            args.log_dir.as_ref(),
            args.progress,
        )?;
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn run_single_checkpoint(
    checkpoint_idx: usize,
    checkpoint: usize,
    bars: &[BarData],
    freq_list: &[CFreq],
    config_map: &HashMap<CFreq, ChanConfig>,
    base_freq: CFreq,
    step_validate: usize,
    full: bool,
    log_dir: Option<&PathBuf>,
    progress: bool,
) -> Result<()> {
    let mut baseline = build_multi_from_map(freq_list, config_map, base_freq, true)
        .context("初始化 baseline CMultiChan 失败")?;
    let mut working = build_multi_from_map(freq_list, config_map, base_freq, true)
        .context("初始化恢复前 CMultiChan 失败")?;

    let start = Instant::now();
    let mut resumed = false;

    for (idx, bar) in bars.iter().enumerate() {
        baseline.push_bar(bar)?;
        working.push_bar(bar)?;

        let processed = idx + 1; // checkpoint 表示已经处理的基础 bar 数

        if !resumed {
            if processed >= checkpoint {
                // 确保 checkpoint 处的这根 bar 也被处理，再进行持久化
                let persisted = working.persist_state_to_bytes()?;
                working = CMultiChan::restore_state(Cursor::new(persisted), None)?;

                // 恢复后立即对比一次
                if full || step_validate > 0 {
                    for freq in freq_list {
                        let pair = capture_pair(&mut baseline, &mut working, freq)?;
                        if let Some(diff) = pair.baseline.diff(&pair.restored) {
                            log_pair(log_dir, &format!("cp{}_init", checkpoint_idx), freq, &pair)?;
                            return Err(anyhow!(
                                "checkpoint {} 初始快照不一致 (freq {}): {}",
                                checkpoint,
                                freq,
                                diff
                            ));
                        }
                    }
                }

                resumed = true;
                continue;
            }
        } else if full && step_validate > 0 {
            let passed = processed - checkpoint;
            if passed % step_validate == 0 {
                for freq in freq_list {
                    let pair = capture_pair(&mut baseline, &mut working, freq)?;
                    if let Some(diff) = pair.baseline.diff(&pair.restored) {
                        log_pair(
                            log_dir,
                            &format!("cp{}_step{}", checkpoint_idx, passed),
                            freq,
                            &pair,
                        )?;
                        return Err(anyhow!(
                            "checkpoint {} 分段对齐失败 (pos {}, freq {}): {}",
                            checkpoint,
                            passed,
                            freq,
                            diff
                        ));
                    }
                }
            }
        }

        if progress && (idx + 1) % 50_000 == 0 {
            println!(
                "    checkpoint {} progress: {}/{}",
                checkpoint_idx,
                idx + 1,
                bars.len()
            );
        }
    }

    for freq in freq_list {
        let pair = capture_pair(&mut baseline, &mut working, freq)?;
        if let Some(diff) = pair.baseline.diff(&pair.restored) {
            log_pair(log_dir, &format!("cp{}_final", checkpoint_idx), freq, &pair)?;
            return Err(anyhow!(
                "checkpoint {} 末尾状态不一致 (freq {}): {}",
                checkpoint,
                freq,
                diff
            ));
        }
    }

    let elapsed = start.elapsed();
    println!(
        "✅ checkpoint {} 完成 | 耗时 {:.2?} | 平均 {:.6?}/bar",
        checkpoint,
        elapsed,
        elapsed / (bars.len() as u32)
    );

    Ok(())
}

fn parse_freqs(freqs: &str) -> Result<Vec<CFreq>> {
    let mut uniq = std::collections::HashSet::new();
    let mut list = Vec::new();
    for item in freqs.split(',') {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            continue;
        }
        let freq = CFreq::parse(trimmed)?;
        ensure!(
            uniq.insert(freq.to_seconds()),
            "频率列表包含重复项: {}",
            trimmed
        );
        list.push(freq);
    }
    list.sort_by_key(|f| f.to_seconds());
    Ok(list)
}

fn parse_checkpoints(arg: &str, fallback: usize, max_len: usize) -> Result<Vec<usize>> {
    let mut cps = Vec::new();
    if arg.trim().is_empty() {
        cps.push(fallback.clamp(1, max_len));
    } else {
        for item in arg.split(',') {
            let v: usize = item
                .trim()
                .parse()
                .with_context(|| format!("无法解析 checkpoint 值 {}", item))?;
            ensure!(v > 0, "checkpoint 必须 > 0");
            ensure!(v <= max_len, "checkpoint {} 超出数据长度 {}", v, max_len);
            cps.push(v);
        }
    }
    cps.sort_unstable();
    cps.dedup();
    Ok(cps)
}

fn load_bars(path: &PathBuf, limit: usize) -> Result<Vec<BarData>> {
    ensure!(path.exists(), "数据文件 {:?} 不存在", path);
    let file = File::open(path).with_context(|| format!("无法打开 {:?}", path))?;
    let mut reader = ReaderBuilder::new().has_headers(true).from_reader(file);
    let mut bars = Vec::new();

    for (idx, record) in reader.records().enumerate() {
        let record = record?;
        if limit > 0 && idx >= limit {
            break;
        }
        let ts_str = record
            .get(0)
            .ok_or_else(|| anyhow!("缺少 time 列 (row={})", idx))?;
        let dt = chrono::NaiveDateTime::parse_from_str(ts_str, "%Y-%m-%d %H:%M:%S")
            .with_context(|| format!("无法解析时间: {}", ts_str))?;
        let dt = Utc.from_utc_datetime(&dt);

        let open: f64 = record
            .get(1)
            .ok_or_else(|| anyhow!("缺少 open 列 (row={})", idx))?
            .parse()?;
        let high: f64 = record
            .get(2)
            .ok_or_else(|| anyhow!("缺少 high 列 (row={})", idx))?
            .parse()?;
        let low: f64 = record
            .get(3)
            .ok_or_else(|| anyhow!("缺少 low 列 (row={})", idx))?
            .parse()?;
        let close: f64 = record
            .get(4)
            .ok_or_else(|| anyhow!("缺少 close 列 (row={})", idx))?
            .parse()?;

        bars.push(BarData::new(dt, open, high, low, close, 0.0));
    }

    Ok(bars)
}

fn build_multi_from_map(
    freqs: &[CFreq],
    configs: &HashMap<CFreq, ChanConfig>,
    base: CFreq,
    auto_snapshot: bool,
) -> Result<CMultiChan> {
    let mut builder = CMultiChanBuilder::new(base)
        .enable_auto_snapshot(auto_snapshot)
        .with_trigger_step(true);
    for freq in freqs {
        let cfg = configs
            .get(freq)
            .cloned()
            .ok_or_else(|| anyhow!("缺少周期 {freq} 的配置"))?;
        builder = builder.with_level(*freq, cfg);
    }
    Ok(builder.build()?)
}

#[derive(Debug)]
struct SnapshotPair {
    baseline: EngineSnapshot,
    restored: EngineSnapshot,
}

fn capture_pair(
    multi_base: &mut CMultiChan,
    multi_restored: &mut CMultiChan,
    freq: &CFreq,
) -> Result<SnapshotPair> {
    let baseline_snapshot = {
        let engine = multi_base
            .get_engine_mut_by_freq(freq)
            .ok_or_else(|| anyhow!("baseline 缺少周期 {}", freq))?;
        engine.capture_snapshot()
    };

    let restored_snapshot = {
        let engine = multi_restored
            .get_engine_mut_by_freq(freq)
            .ok_or_else(|| anyhow!("restored 缺少周期 {}", freq))?;
        engine.capture_snapshot()
    };

    Ok(SnapshotPair {
        baseline: baseline_snapshot,
        restored: restored_snapshot,
    })
}

fn log_pair(
    log_dir: Option<&PathBuf>,
    prefix: &str,
    freq: &CFreq,
    pair: &SnapshotPair,
) -> Result<()> {
    if let Some(dir) = log_dir {
        std::fs::create_dir_all(dir)?;
        let base_path = dir.join(format!("{}_baseline_{}.json", prefix, freq));
        let rst_path = dir.join(format!("{}_restored_{}.json", prefix, freq));
        std::fs::write(&base_path, serde_json::to_vec_pretty(&pair.baseline)?)?;
        std::fs::write(&rst_path, serde_json::to_vec_pretty(&pair.restored)?)?;
    }
    Ok(())
}
