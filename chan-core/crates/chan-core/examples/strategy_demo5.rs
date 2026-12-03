//! 示例：参考 `pychan/Debug/strategy_demo5.py` 的 Rust 版本。
//!
//! 本示例演示 4 件事：
//! 1. 逐条推进单周期 `ChanEngine`
//! 2. 在策略触发时记录 BSP 特征
//! 3. 生成 `libsvm` 样本与特征元数据
//! 4. 训练、保存、加载并再次预测一个轻量二分类模型
//!
//! 与 Python 版本相比，本示例刻意保持主流程一致，但不是逐语义复刻：
//! - 数据源改为本地 CSV，而不是直接拉取外部行情
//! - 模型实现改为示例内置的轻量逻辑回归，避免引入额外原生依赖

use anyhow::{Context, Result, anyhow, bail};
use chan_core::{
    common::CFreq,
    config::{ChanConfig, ZSAlgo},
    domain::KLineUnit,
    engine::ChanEngine,
    BarData,
};
use chrono::{DateTime, NaiveDateTime, TimeZone, Utc};
use clap::Parser;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

/// 命令行参数。
#[derive(Debug, Parser)]
#[command(name = "strategy_demo5")]
#[command(about = "逐步记录 BSP 特征并训练离线二分类模型")]
struct Cli {
    /// 输入 CSV 路径。
    #[arg(long, default_value = "test_data/klu_1m.csv")]
    input: PathBuf,
    /// 单周期频率。
    #[arg(long, default_value = "1m")]
    freq: String,
    /// 最多读取多少根 K 线；`0` 表示全部。
    #[arg(long, default_value_t = 0)]
    limit: usize,
    /// 输出目录。
    #[arg(long, default_value = "target/strategy_demo5")]
    out_dir: PathBuf,
    /// 训练轮数。
    #[arg(long, default_value_t = 300)]
    epochs: usize,
    /// 学习率。
    #[arg(long, default_value_t = 0.05)]
    learning_rate: f64,
    /// L2 正则强度。
    #[arg(long, default_value_t = 0.0001)]
    l2: f64,
}

/// 输入 CSV 的一行。
#[derive(Debug, Clone)]
struct CsvBar {
    /// 开盘时间。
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

impl CsvBar {
    /// 转换成引擎可消费的 `BarData`。
    fn to_bar_data(&self) -> BarData {
        BarData::new(
            self.dt,
            self.open,
            self.high,
            self.low,
            self.close,
            self.volume,
        )
    }
}

/// 被策略记录下来的样本。
#[derive(Debug, Clone, Serialize, Deserialize)]
struct StrategySample {
    /// 对应 BSP 的源 KLU 索引。
    bsp_klu_idx: usize,
    /// 是否买点。
    is_buy: bool,
    /// 开仓时刻。
    open_time: String,
    /// 样本标签；`1` 表示最终仍保留在主 BSP 结果表。
    label: Option<u8>,
    /// 模型预测概率。
    predicted_prob: Option<f64>,
    /// 特征集合。
    features: BTreeMap<String, f64>,
}

/// 画图标记的轻量导出结构。
#[derive(Debug, Clone, Serialize, Deserialize)]
struct PlotMarker {
    /// 标记文本。
    label: String,
    /// 标记方向。
    direction: String,
}

/// 逻辑回归模型的持久化结构。
#[derive(Debug, Clone, Serialize, Deserialize)]
struct LogisticModel {
    /// 偏置项。
    bias: f64,
    /// 权重向量。
    weights: Vec<f64>,
    /// 特征到列索引的映射。
    feature_meta: BTreeMap<String, usize>,
}

/// 导出摘要。
#[derive(Debug, Clone, Serialize)]
struct DemoSummary {
    /// 输入文件路径。
    input: String,
    /// 使用的频率。
    freq: String,
    /// 处理的 K 线数量。
    bar_count: usize,
    /// 采样数量。
    sample_count: usize,
    /// 正样本数量。
    positive_count: usize,
    /// 特征数量。
    feature_count: usize,
    /// 训练集准确率。
    train_accuracy: f64,
    /// `libsvm` 样本文件。
    libsvm_path: String,
    /// 特征元数据文件。
    feature_meta_path: String,
    /// 模型文件。
    model_path: String,
    /// 样本明细文件。
    samples_path: String,
    /// 标记文件。
    markers_path: String,
}

/// 主入口。
fn main() -> Result<()> {
    let cli = Cli::parse();
    let freq = CFreq::parse(&cli.freq).with_context(|| format!("无法解析周期 {}", cli.freq))?;
    let mut bars = load_bars(&cli.input)?;
    if cli.limit > 0 && bars.len() > cli.limit {
        bars.truncate(cli.limit);
    }
    if bars.is_empty() {
        bail!("输入数据为空: {}", cli.input.display());
    }

    fs::create_dir_all(&cli.out_dir)
        .with_context(|| format!("创建输出目录失败: {}", cli.out_dir.display()))?;

    let config = build_demo_config();
    let mut samples = collect_strategy_samples(&bars, freq, &config)?;
    if samples.is_empty() {
        bail!("本次运行未采到任何策略样本，请尝试更长的数据区间");
    }

    let feature_meta = build_feature_meta(&samples);
    label_samples_by_final_bsp(&mut samples, &bars, freq, &config)?;

    let libsvm_path = cli.out_dir.join("feature.libsvm");
    let feature_meta_path = cli.out_dir.join("feature.meta.json");
    let model_path = cli.out_dir.join("model.json");
    let samples_path = cli.out_dir.join("samples.json");
    let markers_path = cli.out_dir.join("markers.json");
    let summary_path = cli.out_dir.join("summary.json");

    write_libsvm(&libsvm_path, &samples, &feature_meta)?;
    write_json(&feature_meta_path, &feature_meta)?;

    let model = train_logistic_regression(
        &samples,
        &feature_meta,
        cli.epochs,
        cli.learning_rate,
        cli.l2,
    )?;
    write_json(&model_path, &model)?;

    let loaded_model: LogisticModel = read_json(&model_path)?;
    apply_predictions(&mut samples, &loaded_model);
    write_json(&samples_path, &samples)?;

    let markers = build_plot_markers(&samples);
    write_json(&markers_path, &markers)?;

    let accuracy = calc_accuracy(&samples);
    let summary = DemoSummary {
        input: cli.input.display().to_string(),
        freq: cli.freq.clone(),
        bar_count: bars.len(),
        sample_count: samples.len(),
        positive_count: samples
            .iter()
            .filter(|sample| sample.label == Some(1))
            .count(),
        feature_count: feature_meta.len(),
        train_accuracy: accuracy,
        libsvm_path: libsvm_path.display().to_string(),
        feature_meta_path: feature_meta_path.display().to_string(),
        model_path: model_path.display().to_string(),
        samples_path: samples_path.display().to_string(),
        markers_path: markers_path.display().to_string(),
    };
    write_json(&summary_path, &summary)?;

    println!("策略样本数: {}", samples.len());
    println!("正样本数: {}", summary.positive_count);
    println!("特征数: {}", feature_meta.len());
    println!("训练集准确率: {:.4}", accuracy);
    println!("已写出: {}", libsvm_path.display());
    println!("已写出: {}", feature_meta_path.display());
    println!("已写出: {}", model_path.display());
    println!("已写出: {}", samples_path.display());
    println!("已写出: {}", markers_path.display());
    println!("已写出: {}", summary_path.display());

    println!("预测前十条:");
    for sample in samples.iter().take(10) {
        println!(
            "  klu_idx={} label={} prob={:.6} is_buy={} open_time={}",
            sample.bsp_klu_idx,
            sample.label.unwrap_or(0),
            sample.predicted_prob.unwrap_or(0.0),
            sample.is_buy,
            sample.open_time,
        );
    }

    Ok(())
}

/// 读取 CSV 并转换为 `CsvBar`。
fn load_bars(path: &Path) -> Result<Vec<CsvBar>> {
    let mut reader = csv::Reader::from_path(path)
        .with_context(|| format!("打开 CSV 失败: {}", path.display()))?;
    let headers = reader
        .headers()
        .with_context(|| format!("读取 CSV 表头失败: {}", path.display()))?
        .clone();
    let header_index = build_header_index(&headers);

    let mut bars = Vec::new();
    for (row_idx, record) in reader.records().enumerate() {
        let record = record.with_context(|| format!("读取 CSV 第 {} 行失败", row_idx + 2))?;
        let time_str = get_csv_field(&record, &header_index, "time")?;
        let naive = NaiveDateTime::parse_from_str(time_str, "%Y-%m-%d %H:%M:%S")
            .with_context(|| format!("时间解析失败: {}", time_str))?;
        let dt = Utc.from_utc_datetime(&naive);

        bars.push(CsvBar {
            dt,
            open: parse_csv_f64(&record, &header_index, "open")?,
            high: parse_csv_f64(&record, &header_index, "high")?,
            low: parse_csv_f64(&record, &header_index, "low")?,
            close: parse_csv_f64(&record, &header_index, "close")?,
            volume: parse_optional_volume(&record, &header_index)?,
        });
    }
    Ok(bars)
}

/// 构建表头到列索引的映射。
fn build_header_index(headers: &csv::StringRecord) -> BTreeMap<String, usize> {
    headers
        .iter()
        .enumerate()
        .map(|(idx, header)| (header.trim().to_string(), idx))
        .collect()
}

/// 读取必需字段。
fn get_csv_field<'a>(
    record: &'a csv::StringRecord,
    header_index: &BTreeMap<String, usize>,
    name: &str,
) -> Result<&'a str> {
    let idx = header_index
        .get(name)
        .copied()
        .ok_or_else(|| anyhow!("CSV 缺少 {} 列", name))?;
    record
        .get(idx)
        .ok_or_else(|| anyhow!("CSV {} 列为空", name))
}

/// 解析必需的数值字段。
fn parse_csv_f64(
    record: &csv::StringRecord,
    header_index: &BTreeMap<String, usize>,
    name: &str,
) -> Result<f64> {
    let value = get_csv_field(record, header_index, name)?;
    value
        .parse::<f64>()
        .with_context(|| format!("字段 {} 解析失败: {}", name, value))
}

/// 解析可选成交量。
fn parse_optional_volume(
    record: &csv::StringRecord,
    header_index: &BTreeMap<String, usize>,
) -> Result<f64> {
    let Some(idx) = header_index.get("volume").copied() else {
        return Ok(0.0);
    };
    let value = record
        .get(idx)
        .ok_or_else(|| anyhow!("CSV volume 列为空"))?;
    value
        .parse::<f64>()
        .with_context(|| format!("volume 解析失败: {}", value))
}

/// 构建与 Python demo5 对齐的配置。
fn build_demo_config() -> ChanConfig {
    let mut config = ChanConfig::default();
    config.global_config.trigger_step = true;
    config.global_config.skip_step = 0;
    config.global_config.print_warning = true;

    config.bi_config.is_strict = true;
    config.zs_config.zs_algo = ZSAlgo::Normal;

    config.bs_point_config.set_divergence_rate(f64::INFINITY);
    config.bs_point_config.set_bsp2_follow_1(false);
    config.bs_point_config.set_bsp3_follow_1(false);
    config.bs_point_config.set_min_zs_cnt(0);
    config.bs_point_config.set_bs1_peak(false);

    config
}

/// 逐步推进引擎，并在策略触发时记录样本。
fn collect_strategy_samples(
    bars: &[CsvBar],
    freq: CFreq,
    config: &ChanConfig,
) -> Result<Vec<StrategySample>> {
    let mut engine = ChanEngine::new(config.clone());
    let mut sample_map = BTreeMap::<usize, StrategySample>::new();

    for bar in bars {
        engine
            .push_bar(freq, &bar.to_bar_data())
            .with_context(|| format!("推进引擎失败 @{}", bar.dt))?;

        let latest_bsp = match engine.latest_bsp() {
            Some(info) => info,
            None => continue,
        };
        if sample_map.contains_key(&latest_bsp.klu_idx) {
            continue;
        }
        if !should_open_on_third_element(&engine, latest_bsp.klu_idx)? {
            continue;
        }

        let last_klu = engine
            .context()
            .klus
            .last()
            .ok_or_else(|| anyhow!("引擎缺少最新 KLU"))?;

        let mut features = sort_feature_map(&latest_bsp.feature_map);
        for (key, value) in strategy_feature(last_klu) {
            features.insert(key, value);
        }

        let sample = StrategySample {
            bsp_klu_idx: latest_bsp.klu_idx,
            is_buy: latest_bsp.is_buy,
            open_time: format_time_ms(last_klu.time)?,
            label: None,
            predicted_prob: None,
            features,
        };
        println!(
            "记录样本: time={} klu_idx={} is_buy={}",
            sample.open_time, sample.bsp_klu_idx, sample.is_buy
        );
        sample_map.insert(sample.bsp_klu_idx, sample);
    }

    Ok(sample_map.into_values().collect())
}

/// 判断当前时点是否等价于 Python demo 的“分形第三元素出现时交易”。
fn should_open_on_third_element(engine: &ChanEngine, bsp_klu_idx: usize) -> Result<bool> {
    let ctx = engine.context();
    if ctx.klcs.len() < 2 {
        return Ok(false);
    }
    let trigger_klc_idx = ctx.klcs[ctx.klcs.len() - 2].idx;
    let bsp_klu = ctx
        .klus
        .get(bsp_klu_idx)
        .ok_or_else(|| anyhow!("BSP 对应 KLU 越界: {}", bsp_klu_idx))?;
    Ok(bsp_klu.get_parent_klc_idx() == Some(trigger_klc_idx))
}

/// 计算策略新增特征。
fn strategy_feature(last_klu: &KLineUnit) -> BTreeMap<String, f64> {
    let mut map = BTreeMap::new();
    if last_klu.open.abs() > f64::EPSILON {
        map.insert(
            "open_klu_rate".to_string(),
            (last_klu.close - last_klu.open) / last_klu.open,
        );
    } else {
        map.insert("open_klu_rate".to_string(), 0.0);
    }
    map
}

/// 根据全量回放结果给样本打标签。
fn label_samples_by_final_bsp(
    samples: &mut [StrategySample],
    bars: &[CsvBar],
    freq: CFreq,
    config: &ChanConfig,
) -> Result<()> {
    let mut engine = ChanEngine::new(config.clone());
    for bar in bars {
        engine
            .push_bar(freq, &bar.to_bar_data())
            .with_context(|| format!("回放引擎失败 @{}", bar.dt))?;
    }

    let final_bsp_klu: HashSet<usize> = engine
        .get_bsp_list()
        .into_iter()
        .map(|info| info.klu_idx)
        .collect();

    for sample in samples {
        sample.label = Some(u8::from(final_bsp_klu.contains(&sample.bsp_klu_idx)));
    }
    Ok(())
}

/// 汇总全部特征名并生成稳定列索引。
fn build_feature_meta(samples: &[StrategySample]) -> BTreeMap<String, usize> {
    let mut names = BTreeSet::new();
    for sample in samples {
        for feature_name in sample.features.keys() {
            names.insert(feature_name.clone());
        }
    }

    names
        .into_iter()
        .enumerate()
        .map(|(idx, name)| (name, idx))
        .collect()
}

/// 按 `libsvm` 格式写样本。
fn write_libsvm(
    path: &Path,
    samples: &[StrategySample],
    feature_meta: &BTreeMap<String, usize>,
) -> Result<()> {
    let mut file =
        File::create(path).with_context(|| format!("创建 libsvm 文件失败: {}", path.display()))?;
    for sample in samples {
        let label = sample.label.unwrap_or(0);
        let mut entries = Vec::with_capacity(sample.features.len());
        for (name, value) in &sample.features {
            let idx = feature_meta
                .get(name)
                .copied()
                .ok_or_else(|| anyhow!("特征 {} 缺少索引", name))?;
            entries.push(format!("{}:{}", idx, value));
        }
        writeln!(file, "{} {}", label, entries.join(" "))
            .with_context(|| format!("写入 libsvm 文件失败: {}", path.display()))?;
    }
    Ok(())
}

/// 训练轻量逻辑回归模型。
fn train_logistic_regression(
    samples: &[StrategySample],
    feature_meta: &BTreeMap<String, usize>,
    epochs: usize,
    learning_rate: f64,
    l2: f64,
) -> Result<LogisticModel> {
    if samples.is_empty() {
        bail!("样本为空，无法训练模型");
    }

    let labels: Vec<f64> = samples
        .iter()
        .map(|sample| f64::from(sample.label.unwrap_or(0)))
        .collect();
    let positive_count = labels.iter().filter(|label| **label > 0.5).count();
    if positive_count == 0 || positive_count == labels.len() {
        let positive_ratio = (positive_count as f64 / labels.len() as f64).clamp(1e-6, 1.0 - 1e-6);
        return Ok(LogisticModel {
            bias: (positive_ratio / (1.0 - positive_ratio)).ln(),
            weights: vec![0.0; feature_meta.len()],
            feature_meta: feature_meta.clone(),
        });
    }

    let mut bias = 0.0;
    let mut weights = vec![0.0; feature_meta.len()];

    for _ in 0..epochs {
        for sample in samples {
            let x = dense_feature_vector(&sample.features, feature_meta);
            let y = f64::from(sample.label.unwrap_or(0));
            let logit = dot(&weights, &x) + bias;
            let prob = sigmoid(logit);
            let error = prob - y;

            bias -= learning_rate * error;
            for (idx, value) in x.iter().enumerate() {
                let grad = error * value + l2 * weights[idx];
                weights[idx] -= learning_rate * grad;
            }
        }
    }

    Ok(LogisticModel {
        bias,
        weights,
        feature_meta: feature_meta.clone(),
    })
}

/// 将特征映射转换为稠密向量。
fn dense_feature_vector(
    features: &BTreeMap<String, f64>,
    feature_meta: &BTreeMap<String, usize>,
) -> Vec<f64> {
    let mut vector = vec![0.0; feature_meta.len()];
    for (name, value) in features {
        if let Some(idx) = feature_meta.get(name).copied() {
            vector[idx] = *value;
        }
    }
    vector
}

/// 对所有样本打分。
fn apply_predictions(samples: &mut [StrategySample], model: &LogisticModel) {
    for sample in samples {
        let x = dense_feature_vector(&sample.features, &model.feature_meta);
        sample.predicted_prob = Some(sigmoid(dot(&model.weights, &x) + model.bias));
    }
}

/// 计算训练集准确率。
fn calc_accuracy(samples: &[StrategySample]) -> f64 {
    let total = samples.len();
    if total == 0 {
        return 0.0;
    }
    let correct = samples
        .iter()
        .filter(|sample| {
            let prob = sample.predicted_prob.unwrap_or(0.0);
            let pred = u8::from(prob >= 0.5);
            pred == sample.label.unwrap_or(0)
        })
        .count();
    correct as f64 / total as f64
}

/// 构建画图标记数据。
fn build_plot_markers(samples: &[StrategySample]) -> BTreeMap<String, PlotMarker> {
    let mut markers = BTreeMap::new();
    for sample in samples {
        let label = if sample.label == Some(1) { "√" } else { "×" };
        let direction = if sample.is_buy { "down" } else { "up" };
        markers.insert(
            sample.open_time.clone(),
            PlotMarker {
                label: label.to_string(),
                direction: direction.to_string(),
            },
        );
    }
    markers
}

/// 将 `HashMap` 特征排序为稳定的 `BTreeMap`。
fn sort_feature_map(input: &std::collections::HashMap<String, f64>) -> BTreeMap<String, f64> {
    input
        .iter()
        .map(|(key, value)| (key.clone(), *value))
        .collect()
}

/// 计算向量点积。
fn dot(lhs: &[f64], rhs: &[f64]) -> f64 {
    lhs.iter().zip(rhs.iter()).map(|(a, b)| a * b).sum()
}

/// Sigmoid 激活函数。
fn sigmoid(x: f64) -> f64 {
    if x >= 0.0 {
        let exp = (-x).exp();
        1.0 / (1.0 + exp)
    } else {
        let exp = x.exp();
        exp / (1.0 + exp)
    }
}

/// 以 JSON 写出任意结构。
fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let file =
        File::create(path).with_context(|| format!("创建 JSON 文件失败: {}", path.display()))?;
    serde_json::to_writer_pretty(file, value)
        .with_context(|| format!("写入 JSON 文件失败: {}", path.display()))
}

/// 从 JSON 读取任意结构。
fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T> {
    let file =
        File::open(path).with_context(|| format!("打开 JSON 文件失败: {}", path.display()))?;
    serde_json::from_reader(file).with_context(|| format!("解析 JSON 文件失败: {}", path.display()))
}

/// 将毫秒时间戳格式化为字符串。
fn format_time_ms(timestamp_ms: i64) -> Result<String> {
    let dt = Utc
        .timestamp_millis_opt(timestamp_ms)
        .single()
        .ok_or_else(|| anyhow!("非法时间戳: {}", timestamp_ms))?;
    Ok(dt.format("%Y-%m-%d %H:%M:%S").to_string())
}
