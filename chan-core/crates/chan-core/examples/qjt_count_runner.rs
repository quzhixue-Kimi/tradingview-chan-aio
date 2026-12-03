//! 区间套统计示例：使用 `CMultiChan + QjtStrategy` 统计指定年份（日线+60m）区间套个数。

use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;

use anyhow::{Context, Result, anyhow};
use chan_core::{
    BarData,
    common::{BSPointType, CFreq},
    config::ChanConfig,
    multi_chan::{CMultiChan, CustomBsp, ParentKluRef, QjtStrategy},
};
use chrono::{DateTime, Datelike, NaiveDateTime, TimeZone, Timelike, Utc};
use clap::Parser;
use serde::Serialize;

/// 命令行参数。
#[derive(Debug, Parser)]
#[command(name = "qjt_count_runner")]
#[command(about = "统计指定年份（1d + 60m）区间套数量")]
struct Cli {
    /// 输入 60m CSV 路径（需包含列: time,open,high,low,close,volume）。
    #[arg(long, default_value = "/tmp/btcusdt_60m_2025_for_rust.csv")]
    input: PathBuf,
    /// 统计年份。
    #[arg(long, default_value_t = 2025)]
    year: i32,
    /// 明细输出 JSONL 路径。
    #[arg(long, default_value = "/tmp/qjt_rust_hits_2025.jsonl")]
    out_hits: PathBuf,
    /// 汇总输出 JSON 路径。
    #[arg(long, default_value = "/tmp/qjt_rust_summary_2025.json")]
    out_summary: PathBuf,
}

/// CSV 输入行。
#[derive(Debug, Clone)]
struct CsvBar {
    /// K 线开盘时间（UTC）。
    dt: DateTime<Utc>,
    /// 开盘价。
    open: f64,
    /// 最高价。
    high: f64,
    /// 最低价。
    low: f64,
    /// 收盘价。
    close: f64,
    /// 成交量。
    volume: f64,
}

/// 区间套命中明细。
#[derive(Debug, Clone, Serialize)]
struct RustHit {
    /// 父级日线时间（YYYY/MM/DD）。
    day_time: String,
    /// 父级日线 KLU 索引。
    day_klu_idx: usize,
    /// 父级买卖点类型标签（逗号连接）。
    parent_bsp_type: String,
    /// 是否买点。
    is_buy: bool,
    /// 命中的次级别买卖点类型标签。
    sub_bsp_type: String,
    /// 命中的次级别 KLU 索引。
    sub_klu_idx: usize,
    /// 命中的次级别时间（YYYY/MM/DD HH:MM）。
    sub_time: String,
    /// 命中次级别点中记录的目标父级 KLC 索引。
    target_klc_idx: usize,
    /// 价格（取次级别 KLU open）。
    price: f64,
}

/// 统计汇总。
#[derive(Debug, Clone, Serialize)]
struct Summary {
    /// 输入 CSV 路径。
    input_csv: String,
    /// 统计年份。
    year: i32,
    /// 输入基础 bar 总数。
    bar_count: usize,
    /// 区间套命中总数。
    qjt_count: usize,
    /// 明细 JSONL 路径。
    rust_hits_jsonl: String,
}

/// 读取输入 CSV 为 K 线序列。
fn load_bars(path: &PathBuf) -> Result<Vec<CsvBar>> {
    let mut reader = csv::Reader::from_path(path)
        .with_context(|| format!("打开 CSV 失败: {}", path.display()))?;
    let mut bars = Vec::new();

    for (idx, rec) in reader.records().enumerate() {
        let rec = rec.with_context(|| format!("读取 CSV 第 {} 行失败", idx + 2))?;
        let time_str = rec.get(0).context("缺少 time 列")?;
        let open: f64 = rec.get(1).context("缺少 open 列")?.parse()?;
        let high: f64 = rec.get(2).context("缺少 high 列")?.parse()?;
        let low: f64 = rec.get(3).context("缺少 low 列")?.parse()?;
        let close: f64 = rec.get(4).context("缺少 close 列")?.parse()?;
        let volume: f64 = rec.get(5).context("缺少 volume 列")?.parse()?;

        let naive = NaiveDateTime::parse_from_str(time_str, "%Y-%m-%d %H:%M:%S")
            .with_context(|| format!("时间解析失败: {}", time_str))?;
        let dt = Utc.from_utc_datetime(&naive);

        bars.push(CsvBar {
            dt,
            open,
            high,
            low,
            close,
            volume,
        });
    }

    Ok(bars)
}

/// 将 BSP 类型列表转成与 Python 一致的标签（如 `1,2,3a`）。
fn bsp_types_to_label(types: &[BSPointType]) -> String {
    types
        .iter()
        .map(BSPointType::value)
        .collect::<Vec<_>>()
        .join(",")
}

/// 构建次级别 `CustomBsp` 列表（来自 60m 引擎当前主 BSP 结果表）。
fn build_sub_custom_bsps(multi: &CMultiChan, sub_freq: CFreq) -> Result<Vec<CustomBsp>> {
    let sub_view = multi
        .view(sub_freq)
        .ok_or_else(|| anyhow!("无法获取次级别视图: {}", sub_freq))?;
    let infos = sub_view.engine().get_bsp_list();
    let klus = &sub_view.context().klus;

    let mut items = Vec::with_capacity(infos.len());
    for info in infos {
        let klu = klus
            .get(info.klu_idx)
            .ok_or_else(|| anyhow!("次级别 KLU 越界: {}", info.klu_idx))?;
        items.push(CustomBsp {
            freq: sub_freq,
            klu_idx: info.klu_idx,
            parent_ref: ParentKluRef::ChildKluTime(klu.time),
            type_label: bsp_types_to_label(&info.types),
            is_buy: info.is_buy,
            // 本统计仅需要触发计数，该字段不影响触发条件。
            target_parent_klc_idx: 0,
            open_price: klu.open,
        });
    }
    Ok(items)
}

/// 复用 `QjtStrategy` 的同样判定条件，反查本次命中的次级别点。
fn find_matched_sub<'a>(
    parent_klu_idx: usize,
    parent_freq: CFreq,
    multi: &'a CMultiChan,
    sub_items: &'a [CustomBsp],
) -> Result<Option<&'a CustomBsp>> {
    let parent_view = multi
        .view(parent_freq)
        .ok_or_else(|| anyhow!("无法获取父级视图: {}", parent_freq))?;
    let parent_klu = parent_view
        .context()
        .klus
        .get(parent_klu_idx)
        .ok_or_else(|| anyhow!("父级 KLU 越界: {}", parent_klu_idx))?;

    for item in sub_items.iter().rev() {
        if !item.contains_type1() {
            continue;
        }
        if !item.parent_ref.matches_parent_klu(parent_klu, parent_freq) {
            continue;
        }
        return Ok(Some(item));
    }
    Ok(None)
}

/// 程序入口。
fn main() -> Result<()> {
    let cli = Cli::parse();
    let bars = load_bars(&cli.input)?;

    let freq_day = CFreq::parse("1d").context("解析 1d 失败")?;
    let freq_60m = CFreq::parse("60m").context("解析 60m 失败")?;

    let config = ChanConfig::default();
    let mut configs = HashMap::new();
    configs.insert(freq_day, config.clone());
    configs.insert(freq_60m, config);

    let mut multi = CMultiChan::new(vec![freq_day, freq_60m], configs, Some(freq_60m))
        .context("初始化 CMultiChan 失败")?;
    let mut qjt = QjtStrategy::new();
    let mut hits: Vec<RustHit> = Vec::new();

    for bar in &bars {
        multi
            .push_bar(&BarData::new(
                bar.dt, bar.open, bar.high, bar.low, bar.close, bar.volume,
            ))
            .with_context(|| format!("push_bar 失败 @{}", bar.dt))?;

        // 对齐 Python step 模式时点：当天最后一根 60m（23:00）完成后立即评估。
        if bar.dt.year() != cli.year || bar.dt.hour() != 23 {
            continue;
        }

        let sub_items = build_sub_custom_bsps(&multi, freq_60m)?;
        qjt.replace_custom_bsps(freq_60m, sub_items.clone());
        let Some(hit) = qjt.try_open(&multi, 0) else {
            continue;
        };

        let parent_view = multi
            .view(freq_day)
            .ok_or_else(|| anyhow!("无法获取日线视图"))?;
        let parent_klu = parent_view
            .context()
            .klus
            .get(hit.parent_klu_idx)
            .ok_or_else(|| anyhow!("日线 KLU 越界: {}", hit.parent_klu_idx))?;
        let day_dt = Utc
            .timestamp_millis_opt(parent_klu.time)
            .single()
            .ok_or_else(|| anyhow!("非法日线时间戳: {}", parent_klu.time))?;
        if day_dt.year() != cli.year {
            continue;
        }

        let matched_sub = find_matched_sub(hit.parent_klu_idx, freq_day, &multi, &sub_items)?;
        let (sub_bsp_type, sub_klu_idx, sub_time, price) = if let Some(sub) = matched_sub {
            let sub_view = multi
                .view(freq_60m)
                .ok_or_else(|| anyhow!("无法获取 60m 视图"))?;
            let sub_klu = sub_view
                .context()
                .klus
                .get(sub.klu_idx)
                .ok_or_else(|| anyhow!("60m KLU 越界: {}", sub.klu_idx))?;
            let sub_dt = Utc
                .timestamp_millis_opt(sub_klu.time)
                .single()
                .ok_or_else(|| anyhow!("非法 60m 时间戳: {}", sub_klu.time))?;
            (
                sub.type_label.clone(),
                sub.klu_idx,
                sub_dt.format("%Y/%m/%d %H:%M").to_string(),
                sub.open_price,
            )
        } else {
            (String::new(), usize::MAX, String::new(), hit.price)
        };

        hits.push(RustHit {
            day_time: day_dt.format("%Y/%m/%d").to_string(),
            day_klu_idx: hit.parent_klu_idx,
            parent_bsp_type: bsp_types_to_label(&hit.parent_source_types),
            is_buy: hit.is_buy,
            sub_bsp_type,
            sub_klu_idx,
            sub_time,
            target_klc_idx: hit.target_klc_idx,
            price,
        });
    }

    let mut hit_file = File::create(&cli.out_hits)
        .with_context(|| format!("创建明细文件失败: {}", cli.out_hits.display()))?;
    for item in &hits {
        serde_json::to_writer(&mut hit_file, item)?;
        hit_file.write_all(b"\n")?;
    }

    let summary = Summary {
        input_csv: cli.input.display().to_string(),
        year: cli.year,
        bar_count: bars.len(),
        qjt_count: hits.len(),
        rust_hits_jsonl: cli.out_hits.display().to_string(),
    };
    let summary_text = serde_json::to_string_pretty(&summary)?;
    std::fs::write(&cli.out_summary, &summary_text)
        .with_context(|| format!("写汇总文件失败: {}", cli.out_summary.display()))?;
    println!("{summary_text}");

    Ok(())
}
