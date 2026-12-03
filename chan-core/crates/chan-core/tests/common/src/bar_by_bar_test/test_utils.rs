// bar-by-bar 测试通用工具与路径解析
#![allow(dead_code)]
use ::chan_core as chan_core_public;
use anyhow;
use chrono::{DateTime, TimeZone, Utc};
use csv;
use std::env;
use std::fs::File;
use std::path::Path;
use std::path::PathBuf;
use std::str::FromStr;

#[allow(unused_imports)]
mod chan_core {
    pub use super::chan_core_public::common;
    pub use super::chan_core_public::common::*;
    pub use super::chan_core_public::config;
    pub use super::chan_core_public::config::*;
    pub use super::chan_core_public::domain;
    pub use super::chan_core_public::domain::*;
    pub use super::chan_core_public::engine::ChanEngine;
    pub use super::chan_core_public::internal::engine::*;
    pub use super::chan_core_public::internal::persist::*;
    pub use super::chan_core_public::internal::pipeline;
    pub use super::chan_core_public::internal::pipeline::bar_generator;
    pub use super::chan_core_public::internal::pipeline::bar_generator::BarData;
    pub use super::chan_core_public::internal::pipeline::*;
    pub use super::chan_core_public::multi_chan::*;
    pub use super::chan_core_public::prelude;
}

use chan_core::common::resolve_runtime_path;
use chan_core::{Direction, FxType, KLineCombineDir};

// 模拟测试数据行结构

/// 输入 bar 行（测试用）
#[derive(Debug, Clone)]
pub struct KlInputRow {
    pub time: DateTime<Utc>,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub idx: usize,
}

/// KLC 状态行（测试用）
#[derive(Debug, Clone)]
pub struct KlcStateRow {
    pub _input_bar_id: usize,
    pub _input_bar_time: DateTime<Utc>,
    pub current_klc_idx: usize,
    pub klc_start_dt: DateTime<Utc>,
    pub klc_end_dt: DateTime<Utc>,
    pub klc_high: f64,
    pub klc_low: f64,
    pub klc_dir: String,
    pub klc_fx: String,
    pub _klc_klu_count: usize,
}

/// 笔状态行（测试用）
#[derive(Debug, Clone)]
pub struct BiStateRow {
    pub _input_bar_id: usize,
    pub _input_bar_time: DateTime<Utc>,
    pub bi_count: usize,
    pub last_bi_idx: Option<usize>,
    pub last_bi_dir: Option<String>,
    pub last_bi_high: Option<f64>,
    pub last_bi_low: Option<f64>,
    pub last_bi_start_klc_idx: Option<usize>,
    pub last_bi_end_klc_idx: Option<usize>,
    pub last_bi_is_sure: Option<String>,
    pub last_bi_seg_idx: Option<usize>,
    pub second_last_bi_idx: Option<usize>,
    pub second_last_bi_dir: Option<String>,
    pub second_last_bi_high: Option<f64>,
    pub second_last_bi_low: Option<f64>,
    pub second_last_bi_start_klc_idx: Option<usize>,
    pub second_last_bi_end_klc_idx: Option<usize>,
    pub second_last_bi_is_sure: Option<String>,
    pub second_last_bi_seg_idx: Option<usize>,
}

// 辅助函数：将纳秒时间戳转换为 DateTime<Utc>
pub fn ns_to_datetime(ns: i64) -> DateTime<Utc> {
    Utc.timestamp_nanos(ns)
}

// 辅助函数：将日期时间字符串转换为 DateTime<Utc>
pub fn parse_datetime_str(dt_str: &str) -> anyhow::Result<DateTime<Utc>> {
    // 统一复用公共时间解析，确保与 load_bars 等入口保持一致。
    crate::time::parse_time_to_datetime(dt_str, 0)
}

// 辅助函数：获取数据路径（支持自定义目录）
pub fn get_data_path(relative_path: &str) -> PathBuf {
    let normalized = normalize_test_data_relative_path(relative_path);
    if let Ok(base) = env::var("CHAN_TEST_DATA_DIR") {
        let candidate = Path::new(&base).join(&normalized);
        if candidate.exists() {
            return candidate;
        }
    }

    resolve_runtime_path(relative_path)
}

/// 规范化测试数据路径，兼容 `../test_data/*`、`test_data/*` 与裸文件名写法。
fn normalize_test_data_relative_path(relative_path: &str) -> PathBuf {
    let trimmed = relative_path
        .strip_prefix("../test_data/")
        .or_else(|| relative_path.strip_prefix("test_data/"))
        .or_else(|| relative_path.strip_prefix("../"))
        .unwrap_or(relative_path);
    PathBuf::from(trimmed)
}

/// 读取 CSV 文件并解析为 KlInputRow
pub fn read_csv_to_kl_input(path: &Path) -> anyhow::Result<Vec<KlInputRow>> {
    tracing::info!("从CSV读取KlInput数据: {}", path.display());

    if !path.exists() {
        tracing::error!("错误: 文件不存在: {}", path.display());
        return Err(anyhow::anyhow!("文件不存在: {}", path.display()));
    }

    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(File::open(path)?);

    let mut result = Vec::new();
    let mut error_count = 0;
    let mut success_count = 0;

    // 获取头部信息
    let headers = match rdr.headers() {
        Ok(h) => h.clone(),
        Err(e) => {
            tracing::error!("无法读取CSV头部: {}", e);
            csv::StringRecord::new()
        }
    };

    // 确定各个字段的列索引
    let time_idx = headers.iter().position(|h| h == "time").unwrap_or(0);
    let open_idx = headers.iter().position(|h| h == "open").unwrap_or(1);
    let high_idx = headers.iter().position(|h| h == "high").unwrap_or(2);
    let low_idx = headers.iter().position(|h| h == "low").unwrap_or(3);
    let close_idx = headers.iter().position(|h| h == "close").unwrap_or(4);
    let idx_idx = headers.iter().position(|h| h == "idx").unwrap_or(5);

    for (row_idx, record_result) in rdr.records().enumerate() {
        let record = match record_result {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!("警告: CSV行 {} 读取失败: {}", row_idx + 1, e);
                continue;
            }
        };

        if record.len() < 6 {
            tracing::warn!(
                "警告: CSV行 {} 字段数量不足, 实际: {}, 期望: 6",
                row_idx + 1,
                record.len()
            );
            continue;
        }

        // 使用新的日期时间解析函数，使用列索引
        let time_str = record.get(time_idx).unwrap_or("");

        let time = match parse_datetime_str(time_str) {
            Ok(dt) => dt,
            Err(e) => {
                error_count += 1;
                // 只显示前10个错误的详细信息
                if error_count <= 10 {
                    tracing::error!(
                        "警告: 行 {} 无法解析时间戳 '{}': {}",
                        row_idx + 1,
                        time_str,
                        e
                    );
                } else if error_count == 11 {
                    tracing::error!("警告: 更多时间戳解析错误被省略...");
                }
                continue;
            }
        };

        // 解析其他字段，使用列索引
        let open = match f64::from_str(record.get(open_idx).unwrap_or("0")) {
            Ok(v) => v,
            Err(e) => {
                tracing::error!(
                    "警告: 行 {} 无法解析open值 '{}': {}",
                    row_idx + 1,
                    record.get(open_idx).unwrap_or(""),
                    e
                );
                continue;
            }
        };

        let high = match f64::from_str(record.get(high_idx).unwrap_or("0")) {
            Ok(v) => v,
            Err(e) => {
                tracing::error!(
                    "警告: 行 {} 无法解析high值 '{}': {}",
                    row_idx + 1,
                    record.get(high_idx).unwrap_or(""),
                    e
                );
                continue;
            }
        };

        let low = match f64::from_str(record.get(low_idx).unwrap_or("0")) {
            Ok(v) => v,
            Err(e) => {
                tracing::error!(
                    "警告: 行 {} 无法解析low值 '{}': {}",
                    row_idx + 1,
                    record.get(low_idx).unwrap_or(""),
                    e
                );
                continue;
            }
        };

        let close = match f64::from_str(record.get(close_idx).unwrap_or("0")) {
            Ok(v) => v,
            Err(e) => {
                tracing::error!(
                    "警告: 行 {} 无法解析close值 '{}': {}",
                    row_idx + 1,
                    record.get(close_idx).unwrap_or(""),
                    e
                );
                continue;
            }
        };

        let idx = match usize::from_str(record.get(idx_idx).unwrap_or("0")) {
            Ok(v) => v,
            Err(e) => {
                tracing::error!(
                    "警告: 行 {} 无法解析idx值 '{}': {}",
                    row_idx + 1,
                    record.get(idx_idx).unwrap_or(""),
                    e
                );
                continue;
            }
        };

        result.push(KlInputRow {
            time,
            open,
            high,
            low,
            close,
            idx,
        });

        success_count += 1;
    }

    tracing::info!(
        "K线数据解析统计: 成功 {} 行, 失败 {} 行",
        success_count,
        error_count
    );

    Ok(result)
}

/// 读取CSV文件并解析为KlcStateRow
pub fn read_csv_to_klc_state(path: &Path) -> anyhow::Result<Vec<KlcStateRow>> {
    tracing::info!("从CSV读取KlcState数据: {}", path.display());

    if !path.exists() {
        return Err(anyhow::anyhow!("文件不存在: {}", path.display()));
    }

    let file = File::open(path)?;
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(file);

    // 获取头部信息
    let headers = match rdr.headers() {
        Ok(h) => h.clone(),
        Err(e) => {
            tracing::error!("无法读取CSV头部: {}", e);
            return Err(anyhow::anyhow!("无法读取CSV头部: {}", e));
        }
    };

    if !headers.is_empty() {
        tracing::info!(
            "  头部字段: {}",
            headers.iter().collect::<Vec<_>>().join(", ")
        );
    }

    // 确定各个字段的列索引
    let input_bar_id_idx = headers
        .iter()
        .position(|h| h.contains("input_bar_id"))
        .unwrap_or(0);
    let input_bar_time_idx = headers
        .iter()
        .position(|h| h.contains("input_bar_time"))
        .unwrap_or(1);
    let current_klc_idx_idx = headers
        .iter()
        .position(|h| h.contains("current_klc_idx"))
        .unwrap_or(2);
    let klc_start_dt_idx = headers
        .iter()
        .position(|h| h.contains("start_dt"))
        .unwrap_or(3);
    let klc_end_dt_idx = headers
        .iter()
        .position(|h| h.contains("end_dt"))
        .unwrap_or(4);
    let klc_high_idx = headers.iter().position(|h| h.contains("high")).unwrap_or(5);
    let klc_low_idx = headers.iter().position(|h| h.contains("low")).unwrap_or(6);
    let klc_dir_idx = headers.iter().position(|h| h.contains("dir")).unwrap_or(7);
    let klc_fx_idx = headers.iter().position(|h| h.contains("fx")).unwrap_or(8);
    let klc_klu_count_idx = headers
        .iter()
        .position(|h| h.contains("klu_count"))
        .unwrap_or(9);

    tracing::info!(
        "  列索引: input_bar_id={}, input_bar_time={}, current_klc_idx={}, klc_start_dt={}, klc_end_dt={}, klc_high={}, klc_low={}, klc_dir={}, klc_fx={}, klc_klu_count={}",
        input_bar_id_idx,
        input_bar_time_idx,
        current_klc_idx_idx,
        klc_start_dt_idx,
        klc_end_dt_idx,
        klc_high_idx,
        klc_low_idx,
        klc_dir_idx,
        klc_fx_idx,
        klc_klu_count_idx
    );

    let mut result = Vec::new();
    let mut success_count = 0;
    let mut error_count = 0;

    for (row_idx, record_result) in rdr.records().enumerate() {
        let record = match record_result {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!("警告: CSV行 {} 读取失败: {}", row_idx + 1, e);
                error_count += 1;
                continue;
            }
        };

        if record.len() < 10 {
            tracing::warn!(
                "警告: CSV行 {} 字段数量不足, 实际: {}, 期望: 10",
                row_idx + 1,
                record.len()
            );
            error_count += 1;
            continue;
        }

        // 解析输入条id
        let input_bar_id = match usize::from_str(record.get(input_bar_id_idx).unwrap_or("0")) {
            Ok(v) => v,
            Err(e) => {
                tracing::error!("警告: 行 {} 无法解析input_bar_id: {}", row_idx + 1, e);
                error_count += 1;
                continue;
            }
        };

        // 解析输入条时间
        let input_bar_time_str = record.get(input_bar_time_idx).unwrap_or("");
        let input_bar_time = match parse_datetime_str(input_bar_time_str) {
            Ok(dt) => dt,
            Err(e) => {
                tracing::error!(
                    "警告: 行 {} 无法解析input_bar_time '{}': {}",
                    row_idx + 1,
                    input_bar_time_str,
                    e
                );
                error_count += 1;
                continue;
            }
        };

        // 解析当前klc索引
        let current_klc_idx = match usize::from_str(record.get(current_klc_idx_idx).unwrap_or("0"))
        {
            Ok(v) => v,
            Err(e) => {
                tracing::error!("警告: 行 {} 无法解析current_klc_idx: {}", row_idx + 1, e);
                error_count += 1;
                continue;
            }
        };

        // 解析klc开始时间
        let klc_start_dt_str = record.get(klc_start_dt_idx).unwrap_or("");
        let klc_start_dt = match parse_datetime_str(klc_start_dt_str) {
            Ok(dt) => dt,
            Err(e) => {
                tracing::error!(
                    "警告: 行 {} 无法解析klc_start_dt '{}': {}",
                    row_idx + 1,
                    klc_start_dt_str,
                    e
                );
                error_count += 1;
                continue;
            }
        };

        // 解析klc结束时间
        let klc_end_dt_str = record.get(klc_end_dt_idx).unwrap_or("");
        let klc_end_dt = match parse_datetime_str(klc_end_dt_str) {
            Ok(dt) => dt,
            Err(e) => {
                tracing::error!(
                    "警告: 行 {} 无法解析klc_end_dt '{}': {}",
                    row_idx + 1,
                    klc_end_dt_str,
                    e
                );
                error_count += 1;
                continue;
            }
        };

        // 解析其他数值字段
        let klc_high = match f64::from_str(record.get(klc_high_idx).unwrap_or("0")) {
            Ok(v) => v,
            Err(e) => {
                tracing::error!("警告: 行 {} 无法解析klc_high: {}", row_idx + 1, e);
                error_count += 1;
                continue;
            }
        };

        let klc_low = match f64::from_str(record.get(klc_low_idx).unwrap_or("0")) {
            Ok(v) => v,
            Err(e) => {
                tracing::error!("警告: 行 {} 无法解析klc_low: {}", row_idx + 1, e);
                error_count += 1;
                continue;
            }
        };

        // 解析字符串字段
        let klc_dir = record.get(klc_dir_idx).unwrap_or("").to_string();
        let klc_fx = record.get(klc_fx_idx).unwrap_or("").to_string();

        // 解析klu计数
        let klc_klu_count = match usize::from_str(record.get(klc_klu_count_idx).unwrap_or("0")) {
            Ok(v) => v,
            Err(e) => {
                tracing::error!("警告: 行 {} 无法解析klc_klu_count: {}", row_idx + 1, e);
                error_count += 1;
                continue;
            }
        };

        result.push(KlcStateRow {
            _input_bar_id: input_bar_id,
            _input_bar_time: input_bar_time,
            current_klc_idx,
            klc_start_dt,
            klc_end_dt,
            klc_high,
            klc_low,
            klc_dir,
            klc_fx,
            _klc_klu_count: klc_klu_count,
        });

        success_count += 1;

        // 打印前3条成功解析的记录进行调试
        if row_idx < 3 {
            tracing::info!(
                "成功解析第 {} 行: input_bar_id={}, input_bar_time={}, current_klc_idx={}",
                row_idx + 1,
                input_bar_id,
                input_bar_time,
                current_klc_idx
            );
        }
    }

    tracing::info!(
        "KlcState数据解析统计: 成功 {} 行, 失败 {} 行",
        success_count,
        error_count
    );

    Ok(result)
}

// --- New Struct for Final KLC Data ---

#[derive(Debug, Clone)]
pub struct FinalKlcRow {
    pub idx: usize,
    pub start_dt: DateTime<Utc>,
    pub end_dt: DateTime<Utc>,
    pub high: f64,
    pub low: f64,
    pub dir: String,
    pub fx: String,
    pub klu_count: usize,
}

/// 读取CSV文件并解析为FinalKlcRow
pub fn read_csv_to_final_klc(path: &Path) -> anyhow::Result<Vec<FinalKlcRow>> {
    tracing::info!("从CSV读取FinalKlc数据: {}", path.display());

    if !path.exists() {
        return Err(anyhow::anyhow!("文件不存在: {}", path.display()));
    }

    let file = File::open(path)?;
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(file);

    let mut result = Vec::new();

    for record in rdr.records() {
        let record = record?;
        if record.len() < 8 {
            continue;
        }

        // 解析索引
        let idx = match usize::from_str(record.get(0).unwrap_or("0")) {
            Ok(v) => v,
            Err(e) => {
                tracing::error!("警告: 无法解析idx: {}", e);
                continue;
            }
        };

        // 解析开始时间
        let start_dt_str = record.get(1).unwrap_or("");
        let start_dt = match parse_datetime_str(start_dt_str) {
            Ok(dt) => dt,
            Err(e) => {
                tracing::error!("警告: 无法解析start_dt '{}': {}", start_dt_str, e);
                continue;
            }
        };

        // 解析结束时间
        let end_dt_str = record.get(2).unwrap_or("");
        let end_dt = match parse_datetime_str(end_dt_str) {
            Ok(dt) => dt,
            Err(e) => {
                tracing::error!("警告: 无法解析end_dt '{}': {}", end_dt_str, e);
                continue;
            }
        };

        // 解析其他数值字段
        let high = match f64::from_str(record.get(3).unwrap_or("0")) {
            Ok(v) => v,
            Err(e) => {
                tracing::error!("警告: 无法解析high: {}", e);
                continue;
            }
        };

        let low = match f64::from_str(record.get(4).unwrap_or("0")) {
            Ok(v) => v,
            Err(e) => {
                tracing::error!("警告: 无法解析low: {}", e);
                continue;
            }
        };

        // 解析字符串字段
        let dir = record.get(5).unwrap_or("").to_string();
        let fx = record.get(6).unwrap_or("").to_string();

        // 解析klu计数
        let klu_count = match usize::from_str(record.get(7).unwrap_or("0")) {
            Ok(v) => v,
            Err(e) => {
                tracing::error!("警告: 无法解析klu_count: {}", e);
                continue;
            }
        };

        result.push(FinalKlcRow {
            idx,
            start_dt,
            end_dt,
            high,
            low,
            dir,
            fx,
            klu_count,
        });
    }

    Ok(result)
}

/// 读取CSV文件并解析为BiStateRow
pub fn read_csv_to_bi_state(path: &Path) -> anyhow::Result<Vec<BiStateRow>> {
    tracing::info!("从CSV读取BiState数据: {}", path.display());

    if !path.exists() {
        return Err(anyhow::anyhow!("文件不存在: {}", path.display()));
    }

    let file = File::open(path)?;
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(file);

    let mut result = Vec::new();

    for record in rdr.records() {
        let record = record?;
        if record.len() < 19 {
            continue;
        }

        let parse_opt_f64 = |idx: usize| -> Option<f64> {
            let val = record.get(idx).unwrap_or("");
            if val.is_empty() || val == "None" {
                None
            } else {
                f64::from_str(val).ok()
            }
        };

        let parse_opt_usize = |idx: usize| -> Option<usize> {
            let val = record.get(idx).unwrap_or("");
            if val.is_empty() || val == "None" {
                None
            } else {
                usize::from_str(val).ok()
            }
        };

        let parse_opt_string = |idx: usize| -> Option<String> {
            let val = record.get(idx).unwrap_or("");
            if val.is_empty() || val == "None" {
                None
            } else {
                Some(val.to_string())
            }
        };

        // 解析输入条id
        let input_bar_id = match usize::from_str(record.get(0).unwrap_or("0")) {
            Ok(v) => v,
            Err(e) => {
                tracing::error!("警告: 无法解析input_bar_id: {}", e);
                continue;
            }
        };

        // 解析输入条时间
        let input_bar_time_str = record.get(1).unwrap_or("");
        let input_bar_time = match parse_datetime_str(input_bar_time_str) {
            Ok(dt) => dt,
            Err(e) => {
                tracing::error!(
                    "警告: 无法解析input_bar_time '{}': {}",
                    input_bar_time_str,
                    e
                );
                continue;
            }
        };

        // 解析笔计数
        let bi_count = match usize::from_str(record.get(2).unwrap_or("0")) {
            Ok(v) => v,
            Err(e) => {
                tracing::error!("警告: 无法解析bi_count: {}", e);
                continue;
            }
        };

        result.push(BiStateRow {
            _input_bar_id: input_bar_id,
            _input_bar_time: input_bar_time,
            bi_count,
            last_bi_idx: parse_opt_usize(3),
            last_bi_dir: parse_opt_string(4),
            last_bi_high: parse_opt_f64(5),
            last_bi_low: parse_opt_f64(6),
            last_bi_start_klc_idx: parse_opt_usize(7),
            last_bi_end_klc_idx: parse_opt_usize(8),
            last_bi_is_sure: parse_opt_string(9),
            last_bi_seg_idx: parse_opt_usize(10),
            second_last_bi_idx: parse_opt_usize(11),
            second_last_bi_dir: parse_opt_string(12),
            second_last_bi_high: parse_opt_f64(13),
            second_last_bi_low: parse_opt_f64(14),
            second_last_bi_start_klc_idx: parse_opt_usize(15),
            second_last_bi_end_klc_idx: parse_opt_usize(16),
            second_last_bi_is_sure: parse_opt_string(17),
            second_last_bi_seg_idx: parse_opt_usize(18),
        });
    }

    Ok(result)
}

// 测试工具函数
// 提供通用工具函数，如路径处理、数据转换等

// ======== 类型转换 ========

/// 字符串到方向枚举的转换函数
pub fn string_to_direction(dir_str: &str) -> Option<Direction> {
    match dir_str {
        "UP" | "Up" | "up" => Some(Direction::Up),
        "DOWN" | "Down" | "down" => Some(Direction::Down),
        _ => None,
    }
}

/// 字符串到分型枚举的转换函数
pub fn string_to_fx_type(fx_str: &str) -> FxType {
    match fx_str {
        "TOP" => FxType::Top,
        "BOTTOM" => FxType::Bottom,
        _ => FxType::Unknown,
    }
}

/// 字符串到K线组合方向枚举的转换函数
pub fn string_to_klc_dir(dir_str: &str) -> KLineCombineDir {
    match dir_str {
        "UP" => KLineCombineDir::Up,
        "DOWN" => KLineCombineDir::Down,
        "COMBINE" => KLineCombineDir::Combine,
        "INCLUDED" => KLineCombineDir::Included,
        _ => KLineCombineDir::Combine,
    }
}

/// 字符串转布尔值函数
pub fn string_to_bool(s: &str) -> Option<bool> {
    match s {
        "True" | "true" => Some(true),
        "False" | "false" => Some(false),
        _ => None,
    }
}

/// 读取CSV文件
pub fn read_csv_to_arrow(path: &Path) -> anyhow::Result<Vec<csv::StringRecord>> {
    tracing::info!("从CSV读取数据: {}", path.display());

    if !path.exists() {
        return Err(anyhow::anyhow!("文件不存在: {}", path.display()));
    }

    let file = File::open(path)?;
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(file);

    let records: Result<Vec<csv::StringRecord>, _> = rdr.records().collect();
    Ok(records?)
}

// ======== 字符串格式化 ========

/// 格式化方向为字符串
pub fn format_direction(dir: Direction) -> &'static str {
    match dir {
        Direction::Up => "UP",
        Direction::Down => "DOWN",
    }
}

/// 格式化分型为字符串
pub fn format_fx_type(fx: FxType) -> &'static str {
    match fx {
        FxType::Top => "TOP",
        FxType::Bottom => "BOTTOM",
        FxType::Unknown => "UNKNOWN",
    }
}

/// 格式化K线组合方向为字符串
pub fn format_klc_dir(dir: KLineCombineDir) -> &'static str {
    match dir {
        KLineCombineDir::Up => "UP",
        KLineCombineDir::Down => "DOWN",
        KLineCombineDir::Combine => "COMBINE",
        KLineCombineDir::Included => "INCLUDED",
    }
}

// ======== 日期时间转换 ========

/// 从纳秒时间戳转换为DateTime
pub fn timestamp_ns_to_datetime(ts: i64) -> Option<DateTime<Utc>> {
    match Utc.timestamp_opt(ts / 1_000_000_000, (ts % 1_000_000_000) as u32) {
        chrono::offset::LocalResult::Single(dt) => Some(dt),
        _ => None,
    }
}
