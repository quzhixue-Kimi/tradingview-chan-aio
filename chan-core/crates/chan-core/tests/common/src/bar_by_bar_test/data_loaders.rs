// 为 bar-by-bar 对比读取各类基准 CSV
// 数据加载器
// 集成数据加载和提取功能，处理测试数据和最终数据
#![allow(clippy::type_complexity)]

use anyhow::{Context, Result, anyhow};
use csv;
use serde::de::DeserializeOwned;
use serde_json;
use std::path::Path;
use std::str::FromStr;

// 明确导入所需类型，避免导入冲突
use super::test_types::{
    BSPStateRecord, BiStateRow, BiTailRecord, BspTailRecord, FinalBSPData, FinalBiData,
    FinalSegBSPData, FinalSegData, FinalSegSegData, FinalZSData, KlcStateRow, KlcTailRecord,
    KluInputRow, MetricStateRecord, SegBSPStateRecord, SegBspTailRecord, SegSegStateRecord,
    SegSegTailRecord, SegStateRecord, SegTailRecord, SegZSStateRecord, SegZsTailRecord, TestConfig,
    ZSStateRecord, ZsTailRecord,
};
use super::test_utils::get_data_path;
use super::test_utils::ns_to_datetime;

// CSV辅助函数

// 安全获取CSV记录的值

/// 安全地从record中获取usize值（严格整数解析）
fn safe_get_usize(record: &csv::StringRecord, index: usize) -> Result<Option<usize>> {
    match record.get(index) {
        Some("") => Ok(None),
        Some(s) => {
            if let Ok(val) = usize::from_str(s) {
                return Ok(Some(val));
            }
            if let Ok(f) = f64::from_str(s) {
                if (f.fract()).abs() < 1e-9 && f >= 0.0 {
                    return Ok(Some(f as usize));
                }
            }
            Err(anyhow!("无法解析usize值: '{}'", s))
        }
        None => Ok(None),
    }
}

/// 按表头名称获取可选 usize
fn get_optional_usize(
    headers: &csv::StringRecord,
    record: &csv::StringRecord,
    name: &str,
) -> Result<Option<usize>> {
    if let Some(pos) = headers.iter().position(|h| h == name) {
        if let Some(val) = record.get(pos) {
            if val.is_empty() {
                return Ok(None);
            }
            return Ok(Some(usize::from_str(val).with_context(|| {
                format!("无法解析字段 {} 的值 '{}'", name, val)
            })?));
        }
    }
    Ok(None)
}

/// 按表头名称获取可选 bool
fn get_optional_bool(
    headers: &csv::StringRecord,
    record: &csv::StringRecord,
    name: &str,
) -> Option<bool> {
    headers
        .iter()
        .position(|h| h == name)
        .and_then(|pos| record.get(pos))
        .and_then(|v| match v {
            "True" | "true" | "1" => Some(true),
            "False" | "false" | "0" => Some(false),
            _ => None,
        })
}

/// 按表头名称获取可选字符串
fn get_optional_string(
    headers: &csv::StringRecord,
    record: &csv::StringRecord,
    name: &str,
) -> Option<String> {
    headers
        .iter()
        .position(|h| h == name)
        .and_then(|pos| record.get(pos))
        .map(|s| s.to_string())
}

/// 按表头名称定位列索引。
fn require_header_pos(headers: &csv::StringRecord, name: &str) -> Result<usize> {
    headers
        .iter()
        .position(|h| h == name)
        .ok_or_else(|| anyhow!("缺少字段列: {}", name))
}

/// 按表头名称读取字符串。
fn get_required_string(
    headers: &csv::StringRecord,
    record: &csv::StringRecord,
    name: &str,
) -> Result<String> {
    let pos = require_header_pos(headers, name)?;
    Ok(record.get(pos).unwrap_or("").to_string())
}

/// 按表头名称读取必填 usize。
fn get_required_usize(
    headers: &csv::StringRecord,
    record: &csv::StringRecord,
    name: &str,
) -> Result<usize> {
    let raw = get_required_string(headers, record, name)?;
    usize::from_str(&raw).with_context(|| format!("无法解析字段 {} 的值 '{}'", name, raw))
}

/// 按表头名称读取可选 i64。
fn get_optional_i64(
    headers: &csv::StringRecord,
    record: &csv::StringRecord,
    name: &str,
) -> Result<Option<i64>> {
    if let Some(pos) = headers.iter().position(|h| h == name) {
        if let Some(raw) = record.get(pos) {
            if raw.is_empty() {
                return Ok(None);
            }
            return i64::from_str(raw)
                .map(Some)
                .with_context(|| format!("无法解析字段 {} 的值 '{}'", name, raw));
        }
    }
    Ok(None)
}

/// 按表头名称读取尾部 JSON 列。
fn get_tail_json<T>(
    headers: &csv::StringRecord,
    record: &csv::StringRecord,
    name: &str,
) -> Result<Vec<T>>
where
    T: DeserializeOwned,
{
    let raw = get_required_string(headers, record, name)?;
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    serde_json::from_str(&raw).with_context(|| format!("无法解析字段 {} 的 JSON: {}", name, raw))
}

// ======== 基础提取函数 ========

/// 从CSV记录提取K线输入数据
pub fn extract_klu_input_data(records: &[csv::StringRecord]) -> Result<Vec<KluInputRow>> {
    //println!("提取K线输入数据...");

    // 获取CSV头部，用于确定字段位置
    let headers = if !records.is_empty() && records[0].len() >= 5 {
        // 创建一个假设的头部
        let first_row = &records[0];
        if first_row.get(0).unwrap_or("").contains("time") {
            // 这是头部行
            first_row.clone()
        } else {
            // 已经是数据行，使用默认头部
            csv::StringRecord::from(vec!["time", "open", "high", "low", "close", "volume"])
        }
    } else {
        // 使用默认头部
        csv::StringRecord::from(vec!["time", "open", "high", "low", "close", "volume"])
    };

    let time_idx = headers
        .iter()
        .position(|h| h.contains("time"))
        .ok_or_else(|| anyhow!("Could not find time column"))?;
    let open_idx = headers
        .iter()
        .position(|h| h.contains("open"))
        .ok_or_else(|| anyhow!("Could not find open column"))?;
    let high_idx = headers
        .iter()
        .position(|h| h.contains("high"))
        .ok_or_else(|| anyhow!("Could not find high column"))?;
    let low_idx = headers
        .iter()
        .position(|h| h.contains("low"))
        .ok_or_else(|| anyhow!("Could not find low column"))?;
    let close_idx = headers
        .iter()
        .position(|h| h.contains("close"))
        .ok_or_else(|| anyhow!("Could not find close column"))?;
    let volume_idx = headers
        .iter()
        .position(|h| h.contains("volume"))
        .unwrap_or(5); // Volume is optional

    //println!(
    //    "CSV字段索引: time={}, open={}, high={}, low={}, close={}, volume={}",
    //    time_idx, open_idx, high_idx, low_idx, close_idx, volume_idx
    //);

    // 跳过头部行处理数据
    let data_records = if !records.is_empty() && records[0].get(0).unwrap_or("").contains("time") {
        &records[1..]
    } else {
        records
    };

    let mut result = Vec::with_capacity(data_records.len());
    let mut _error_count = 0;

    for (idx, record) in data_records.iter().enumerate() {
        if record.len() <= time_idx || record.len() <= close_idx {
            _error_count += 1;
            return Err(anyhow!("CSV行{}数据不足", idx + 1));
        }

        // 尝试解析时间，首先尝试日期时间字符串，然后尝试时间戳
        let time_str = record
            .get(time_idx)
            .ok_or_else(|| anyhow!("Missing time value at row {}", idx + 1))?;
        let time = if let Ok(dt) = crate::bar_by_bar_test::test_utils::parse_datetime_str(time_str)
        {
            dt
        } else if let Ok(ts) = i64::from_str(time_str) {
            ns_to_datetime(ts)
        } else {
            _error_count += 1;
            return Err(anyhow!("行{}无法解析时间戳 '{}'", idx + 1, time_str));
        };

        // 尝试解析价格数据
        let open_str = record
            .get(open_idx)
            .ok_or_else(|| anyhow!("Missing open value at row {}", idx + 1))?;
        let open = f64::from_str(open_str)
            .with_context(|| format!("行{}无法解析开盘价 '{}'", idx + 1, open_str))?;

        let high_str = record
            .get(high_idx)
            .ok_or_else(|| anyhow!("Missing high value at row {}", idx + 1))?;
        let high = f64::from_str(high_str)
            .with_context(|| format!("行{}无法解析最高价 '{}'", idx + 1, high_str))?;

        let low_str = record
            .get(low_idx)
            .ok_or_else(|| anyhow!("Missing low value at row {}", idx + 1))?;
        let low = f64::from_str(low_str)
            .with_context(|| format!("行{}无法解析最低价 '{}'", idx + 1, low_str))?;

        let close_str = record
            .get(close_idx)
            .ok_or_else(|| anyhow!("Missing close value at row {}", idx + 1))?;
        let close = f64::from_str(close_str)
            .with_context(|| format!("行{}无法解析收盘价 '{}'", idx + 1, close_str))?;

        // 可选: 尝试解析成交量
        let volume = if record.len() > volume_idx {
            match record.get(volume_idx) {
                Some(vol_str) => f64::from_str(vol_str).ok(),
                None => None,
            }
        } else {
            None
        };

        // 创建数据行
        let row = KluInputRow {
            time,
            open,
            high,
            low,
            close,
            volume,
        };

        result.push(row);

        // 打印前3行成功解析的数据用于调试
        //if success_count <= 3 {
        //    println!(
        //        "成功解析第{}行: time={}, open={}, high={}, low={}, close={}",
        //        idx + 1,
        //        time,
        //        open,
        //        high,
        //        low,
        //        close
        //    );
        //}
    }

    //println!(
    //    "K线输入数据解析统计: 成功 {} 条, 失败 {} 条",
    //    success_count, error_count
    //);
    Ok(result)
}

/// 从 CSV 记录提取 KLC 状态数据。
pub fn extract_klc_state_data(
    headers: &csv::StringRecord,
    records: &[csv::StringRecord],
) -> Result<Vec<KlcStateRow>> {
    let mut result = Vec::with_capacity(records.len());
    for record in records {
        result.push(KlcStateRow {
            input_bar_id: get_required_usize(headers, record, "input_bar_id")?,
            input_bar_time: get_required_string(headers, record, "input_bar_time")?,
            klc_count: get_required_usize(headers, record, "klc_count")?,
            tail: get_tail_json::<KlcTailRecord>(headers, record, "klc_tail_json")?,
        });
    }
    Ok(result)
}

/// 从 CSV 记录提取笔状态数据。
pub fn extract_bi_state_data(
    headers: &csv::StringRecord,
    records: &[csv::StringRecord],
) -> Result<Vec<BiStateRow>> {
    let mut result = Vec::with_capacity(records.len());
    for record in records {
        result.push(BiStateRow {
            input_bar_id: get_required_usize(headers, record, "input_bar_id")?,
            input_bar_time: get_required_string(headers, record, "input_bar_time")?,
            bi_count: get_required_usize(headers, record, "bi_count")?,
            tail: get_tail_json::<BiTailRecord>(headers, record, "bi_tail_json")?,
        });
    }
    Ok(result)
}

/// 从CSV记录提取线段状态数据
pub fn extract_seg_state_data(
    headers: &csv::StringRecord,
    records: &[csv::StringRecord],
) -> Result<Vec<SegStateRecord>> {
    let mut result = Vec::with_capacity(records.len());
    for record in records {
        result.push(SegStateRecord {
            input_bar_id: get_required_usize(headers, record, "input_bar_id")?,
            input_bar_time: get_required_string(headers, record, "input_bar_time")?,
            seg_count: get_required_usize(headers, record, "seg_count")?,
            tail: get_tail_json::<SegTailRecord>(headers, record, "seg_tail_json")?,
        });
    }
    Ok(result)
}

/// 从 CSV 记录提取中枢状态数据。
pub fn extract_zs_state_data(
    headers: &csv::StringRecord,
    records: &[csv::StringRecord],
) -> Result<Vec<ZSStateRecord>> {
    let mut result = Vec::with_capacity(records.len());
    for record in records {
        result.push(ZSStateRecord {
            input_bar_id: get_required_usize(headers, record, "input_bar_id")?,
            input_bar_time: get_required_string(headers, record, "input_bar_time")?,
            zs_count: get_required_usize(headers, record, "zs_count")?,
            last_sure_pos: get_optional_i64(headers, record, "zs_last_sure_pos")?,
            last_seg_idx: get_optional_i64(headers, record, "zs_last_seg_idx")?,
            free_item_len: get_optional_string(headers, record, "zs_free_item_lst").map(|raw| {
                if raw.is_empty() {
                    0
                } else {
                    raw.split(',').count()
                }
            }),
            tail: get_tail_json::<ZsTailRecord>(headers, record, "zs_tail_json")?,
        });
    }
    Ok(result)
}

/// 从 CSV 记录提取买卖点状态数据。
pub fn extract_bsp_state_data(
    headers: &csv::StringRecord,
    records: &[csv::StringRecord],
) -> Result<Vec<BSPStateRecord>> {
    let mut result = Vec::with_capacity(records.len());
    for record in records {
        result.push(BSPStateRecord {
            input_bar_id: get_required_usize(headers, record, "input_bar_id")?,
            input_bar_time: get_required_string(headers, record, "input_bar_time")?,
            last_sure_pos: get_required_string(headers, record, "last_sure_pos")?
                .parse::<i64>()
                .with_context(|| "无法解析 last_sure_pos".to_string())?,
            last_sure_seg_idx: get_optional_i64(headers, record, "last_sure_seg_idx")?,
            bsp_count: get_required_usize(headers, record, "bsp_count")?,
            tail: get_tail_json::<BspTailRecord>(headers, record, "bsp_tail_json")?,
            relation_non1_count: get_required_usize(headers, record, "relation_non1_count")?,
            relation_resolved_count: get_required_usize(
                headers,
                record,
                "relation_resolved_count",
            )?,
            relation_missing_count: get_required_usize(headers, record, "relation_missing_count")?,
            relation_signature: get_required_string(headers, record, "relation_signature")?,
        });
    }
    Ok(result)
}

/// 从 CSV 记录提取线段买卖点状态数据。
pub fn extract_segbsp_state_data(
    headers: &csv::StringRecord,
    records: &[csv::StringRecord],
) -> Result<Vec<SegBSPStateRecord>> {
    let mut result = Vec::with_capacity(records.len());
    for record in records {
        result.push(SegBSPStateRecord {
            input_bar_id: get_required_usize(headers, record, "input_bar_id")?,
            input_bar_time: get_required_string(headers, record, "input_bar_time")?,
            last_sure_pos: get_required_string(headers, record, "last_sure_pos")?
                .parse::<i64>()
                .with_context(|| "无法解析 last_sure_pos".to_string())?,
            last_sure_seg_idx: get_optional_i64(headers, record, "last_sure_seg_idx")?,
            segbsp_count: get_required_usize(headers, record, "segbsp_count")?,
            tail: get_tail_json::<SegBspTailRecord>(headers, record, "segbsp_tail_json")?,
            relation_non1_count: get_required_usize(headers, record, "relation_non1_count")?,
            relation_resolved_count: get_required_usize(
                headers,
                record,
                "relation_resolved_count",
            )?,
            relation_missing_count: get_required_usize(headers, record, "relation_missing_count")?,
            relation_signature: get_required_string(headers, record, "relation_signature")?,
        });
    }
    Ok(result)
}

/// 从CSV记录提取指标状态数据
pub fn extract_metric_state_data(records: &[csv::StringRecord]) -> Result<Vec<MetricStateRecord>> {
    let mut result = Vec::with_capacity(records.len());
    for (idx, record) in records.iter().enumerate() {
        if record.len() < 2 {
            return Err(anyhow!("CSV行{}数据不足，至少需要2列", idx + 1));
        }

        let input_bar_id = usize::from_str(record.get(0).unwrap_or("0"))
            .with_context(|| format!("行{}无法解析input_bar_id", idx + 1))?;
        let input_bar_time = record.get(1).unwrap_or("").to_string();
        let metric_models_len = safe_get_usize(record, 2)?;
        let macd_len = safe_get_usize(record, 3)?;
        let boll_len = safe_get_usize(record, 4)?;
        let rsi_len = safe_get_usize(record, 5)?;
        let kdj_len = safe_get_usize(record, 6)?;
        let trend_len = safe_get_usize(record, 7)?;

        result.push(MetricStateRecord {
            input_bar_id,
            input_bar_time,
            metric_models_len,
            macd_len,
            boll_len,
            rsi_len,
            kdj_len,
            trend_len,
        });
    }
    Ok(result)
}

/// 从CSV记录提取线段线段状态数据
pub fn extract_segseg_state_data(
    headers: &csv::StringRecord,
    records: &[csv::StringRecord],
) -> Result<Vec<SegSegStateRecord>> {
    let mut result = Vec::with_capacity(records.len());
    for record in records {
        result.push(SegSegStateRecord {
            input_bar_id: get_required_usize(headers, record, "input_bar_id")?,
            input_bar_time: get_required_string(headers, record, "input_bar_time")?,
            segseg_count: get_required_usize(headers, record, "segseg_count")?,
            tail: get_tail_json::<SegSegTailRecord>(headers, record, "segseg_tail_json")?,
        });
    }
    Ok(result)
}

/// 从CSV记录提取线段中枢状态数据
pub fn extract_segzs_state_data(
    headers: &csv::StringRecord,
    records: &[csv::StringRecord],
) -> Result<Vec<SegZSStateRecord>> {
    let mut result = Vec::with_capacity(records.len());
    for record in records {
        result.push(SegZSStateRecord {
            input_bar_id: get_required_usize(headers, record, "input_bar_id")?,
            input_bar_time: get_required_string(headers, record, "input_bar_time")?,
            segzs_count: get_required_usize(headers, record, "segzs_count")?,
            segzs_last_sure_pos: get_optional_i64(headers, record, "segzs_last_sure_pos")?,
            segzs_last_seg_idx: get_optional_i64(headers, record, "segzs_last_seg_idx")?,
            segzs_free_item_len: get_optional_string(headers, record, "segzs_free_item_lst").map(
                |raw| {
                    if raw.is_empty() {
                        0
                    } else {
                        raw.split(',').count()
                    }
                },
            ),
            tail: get_tail_json::<SegZsTailRecord>(headers, record, "segzs_tail_json")?,
        });
    }
    Ok(result)
}

/// 加载最终中枢数据
pub fn load_final_zs_data() -> Result<Vec<FinalZSData>> {
    let csv_path = get_data_path("../test_data/python_zs_1m.csv");

    let mut rdr = csv::Reader::from_path(&csv_path)?;
    let headers = rdr
        .headers()
        .with_context(|| format!("无法读取中枢 CSV 头: {}", csv_path.display()))?
        .clone();
    let mut records = Vec::new();
    for rec in rdr.records() {
        records.push(rec?);
    }
    let mut result = Vec::new();

    for (idx, record) in records.iter().enumerate() {
        // 检查记录是否为空或列数不足
        if record.len() < 8 {
            return Err(anyhow!("记录为空或列数不足，第{}行", idx + 1));
        }

        // 按照Python实际的CSV格式解析字段
        // begin_bi_idx,end_bi_idx,zg,zd,gg,dd,bi_in_idx,bi_out_idx
        let begin_bi_idx_str = record
            .get(0)
            .ok_or_else(|| anyhow!("行{}缺少begin_bi_idx字段", idx + 1))?;
        let begin_bi_idx = usize::from_str(begin_bi_idx_str).with_context(|| {
            format!("行{}无法解析begin_bi_idx: '{}'", idx + 1, begin_bi_idx_str)
        })?;

        let end_bi_idx_str = record
            .get(1)
            .ok_or_else(|| anyhow!("行{}缺少end_bi_idx字段", idx + 1))?;
        let end_bi_idx = usize::from_str(end_bi_idx_str)
            .with_context(|| format!("行{}无法解析end_bi_idx: '{}'", idx + 1, end_bi_idx_str))?;

        let zg_str = record
            .get(2)
            .ok_or_else(|| anyhow!("行{}缺少zg字段", idx + 1))?;
        let zg = f64::from_str(zg_str)
            .with_context(|| format!("行{}无法解析zg: '{}'", idx + 1, zg_str))?;

        let zd_str = record
            .get(3)
            .ok_or_else(|| anyhow!("行{}缺少zd字段", idx + 1))?;
        let zd = f64::from_str(zd_str)
            .with_context(|| format!("行{}无法解析zd: '{}'", idx + 1, zd_str))?;

        let gg_str = record
            .get(4)
            .ok_or_else(|| anyhow!("行{}缺少gg字段", idx + 1))?;
        let gg = f64::from_str(gg_str)
            .with_context(|| format!("行{}无法解析gg: '{}'", idx + 1, gg_str))?;

        let dd_str = record
            .get(5)
            .ok_or_else(|| anyhow!("行{}缺少dd字段", idx + 1))?;
        let dd = f64::from_str(dd_str)
            .with_context(|| format!("行{}无法解析dd: '{}'", idx + 1, dd_str))?;

        let bi_in_idx_str = record
            .get(6)
            .ok_or_else(|| anyhow!("行{}缺少bi_in_idx字段", idx + 1))?;
        let bi_in_idx = usize::from_str(bi_in_idx_str)
            .with_context(|| format!("行{}无法解析bi_in_idx: '{}'", idx + 1, bi_in_idx_str))?;

        let bi_out_idx_str = record
            .get(7)
            .ok_or_else(|| anyhow!("行{}缺少bi_out_idx字段", idx + 1))?;
        let bi_out_idx = usize::from_str(bi_out_idx_str)
            .with_context(|| format!("行{}无法解析bi_out_idx: '{}'", idx + 1, bi_out_idx_str))?;

        // 计算笔数量
        let bi_count = if end_bi_idx >= begin_bi_idx {
            end_bi_idx - begin_bi_idx + 1
        } else {
            0
        };

        // Python CSV中没有的字段，设置默认值
        let direction = None; // 无方向信息
        let is_end = false; // Python中枢数据没有is_end字段

        // 可选字段
        let bi_idx_list = get_optional_string(&headers, record, "bi_idx_list");
        let bi_in_idx_opt = get_optional_usize(&headers, record, "bi_in_idx")?;
        let bi_out_idx_opt = get_optional_usize(&headers, record, "bi_out_idx")?;
        let is_sure = get_optional_bool(&headers, record, "is_sure");
        let is_one_bi_zs = get_optional_bool(&headers, record, "is_one_bi_zs");
        let sub_zs_cnt = get_optional_usize(&headers, record, "sub_zs_cnt")?;

        let zs_data = FinalZSData {
            zs_idx: idx as i64,
            zg,
            zd,
            gg,
            dd,
            direction,
            is_end,
            begin_idx: Some(begin_bi_idx),
            end_idx: Some(end_bi_idx),
            bi_count,
            first_bi_idx: Some(bi_in_idx).or(bi_in_idx_opt),
            last_bi_idx: Some(bi_out_idx).or(bi_out_idx_opt),
            bi_idx_list,
            bi_in_idx: Some(bi_in_idx).or(bi_in_idx_opt),
            bi_out_idx: Some(bi_out_idx).or(bi_out_idx_opt),
            is_sure,
            is_one_bi_zs,
            sub_zs_cnt,
        };
        result.push(zs_data);
    }

    //println!("成功加载 {} 中枢数据记录", result.len());
    Ok(result)
}

/// 加载测试数据
pub fn load_test_data(
    test_config: &TestConfig,
) -> Result<(
    Vec<KluInputRow>,
    Vec<KlcStateRow>,
    Vec<BiStateRow>,
    Vec<SegStateRecord>,
    Vec<ZSStateRecord>,
    Vec<BSPStateRecord>,
    Vec<SegSegStateRecord>,
    Vec<SegZSStateRecord>,
    Vec<SegBSPStateRecord>,
    Vec<MetricStateRecord>,
)> {
    load_test_data_from_dir(test_config, None)
}

fn load_test_data_from_dir(
    test_config: &TestConfig,
    base_dir: Option<&Path>,
) -> Result<(
    Vec<KluInputRow>,
    Vec<KlcStateRow>,
    Vec<BiStateRow>,
    Vec<SegStateRecord>,
    Vec<ZSStateRecord>,
    Vec<BSPStateRecord>,
    Vec<SegSegStateRecord>,
    Vec<SegZSStateRecord>,
    Vec<SegBSPStateRecord>,
    Vec<MetricStateRecord>,
)> {
    tracing::info!("加载测试数据...");

    // 准备数据路径，仅使用CSV格式
    let resolve_path = |relative_path: &str| -> std::path::PathBuf {
        if let Some(dir) = base_dir {
            let file_name = relative_path
                .strip_prefix("../test_data/")
                .or_else(|| relative_path.strip_prefix("test_data/"))
                .unwrap_or(relative_path);
            dir.join(file_name)
        } else {
            get_data_path(relative_path)
        }
    };

    let kl_input_path = resolve_path("../test_data/klu_1m.csv");
    let klc_state_path = resolve_path("../test_data/python_bar_to_klc_state_1m.csv");
    let bi_state_path = resolve_path("../test_data/python_bar_to_bi_state_1m.csv");
    let seg_state_path = resolve_path("../test_data/python_bar_to_seg_state_1m.csv");
    let zs_state_path = resolve_path("../test_data/python_bar_to_zs_state_1m.csv");
    let bsp_state_path = resolve_path("../test_data/python_bar_to_bsp_state_1m.csv");
    let segseg_state_path = resolve_path("../test_data/python_bar_to_segseg_state_1m.csv");
    let segzs_state_path = resolve_path("../test_data/python_bar_to_segzs_state_1m.csv");
    let segbsp_state_path = resolve_path("../test_data/python_bar_to_segbsp_state_1m.csv");
    let metric_state_path = resolve_path("../test_data/python_bar_to_metric_state_1m.csv");

    // 读取各种状态数据
    tracing::info!("提取状态数据...");

    // 函数用于加载CSV数据
    let load_csv = |csv_path: &Path, data_type: &str| -> Result<Vec<csv::StringRecord>> {
        if csv_path.exists() {
            let file = std::fs::File::open(csv_path)
                .with_context(|| format!("无法打开文件: {}", csv_path.display()))?;

            let mut rdr = csv::ReaderBuilder::new()
                .has_headers(true)
                .from_reader(file);

            let records: Result<Vec<csv::StringRecord>, _> = rdr.records().collect();
            match records {
                Ok(recs) => {
                    //println!("成功从CSV加载{}数据: {} 行", data_type, recs.len());
                    Ok(recs)
                }
                Err(e) => Err(anyhow!("无法加载{}数据: {}", data_type, e)),
            }
        } else {
            Err(anyhow!("CSV文件不存在: {}", csv_path.display()))
        }
    };

    let load_csv_with_headers =
        |csv_path: &Path, data_type: &str| -> Result<(csv::StringRecord, Vec<csv::StringRecord>)> {
            if csv_path.exists() {
                let mut rdr = csv::ReaderBuilder::new()
                    .has_headers(true)
                    .from_path(csv_path)?;
                let headers = rdr
                    .headers()
                    .with_context(|| format!("无法读取{}表头: {}", data_type, csv_path.display()))?
                    .clone();
                let mut records = Vec::new();
                for rec in rdr.records() {
                    records.push(rec?);
                }
                Ok((headers, records))
            } else {
                Err(anyhow!("CSV文件不存在: {}", csv_path.display()))
            }
        };

    // 对于配置中显式启用的比较项，Python 基线文件必须存在且可读。
    // 这里直接 fail-fast，避免静默降级为“不比较”后整轮误判通过。
    let require_enabled_csv = |enabled: bool,
                               csv_path: &Path,
                               data_type: &str|
     -> Result<(csv::StringRecord, Vec<csv::StringRecord>)> {
        if enabled {
            load_csv_with_headers(csv_path, data_type).with_context(|| {
                format!("配置要求比较{}，但对应 Python 基线缺失或不可读", data_type)
            })
        } else {
            Ok((csv::StringRecord::new(), Vec::new()))
        }
    };

    // 加载必需的数据
    let kl_input_records = load_csv(&kl_input_path, "K线输入")?;
    let (klc_state_headers, klc_state_records) =
        load_csv_with_headers(&klc_state_path, "K线组合状态")?;

    // 根据配置有条件地加载数据
    let (bi_state_headers, bi_state_records) =
        require_enabled_csv(test_config.compare_bi, &bi_state_path, "笔状态")?;

    let (seg_state_headers, seg_state_records) =
        require_enabled_csv(test_config.compare_seg, &seg_state_path, "线段状态")?;

    let (zs_state_headers, zs_state_records) =
        require_enabled_csv(test_config.compare_zs, &zs_state_path, "中枢状态")?;

    let (bsp_state_headers, bsp_state_records) =
        require_enabled_csv(test_config.compare_bsp, &bsp_state_path, "买卖点状态")?;

    let (segseg_state_headers, segseg_state_records) = require_enabled_csv(
        test_config.compare_segseg,
        &segseg_state_path,
        "线段线段状态",
    )?;

    let (segzs_state_headers, segzs_state_records) =
        require_enabled_csv(test_config.compare_segzs, &segzs_state_path, "线段中枢状态")?;

    let (segbsp_state_headers, segbsp_state_records) = require_enabled_csv(
        test_config.compare_segbsp,
        &segbsp_state_path,
        "线段买卖点状态",
    )?;

    let metric_state_records = match load_csv(&metric_state_path, "指标状态") {
        Ok(records) => records,
        Err(e) => {
            tracing::warn!("指标状态文件缺失或读取失败: {}", e);
            Vec::new()
        }
    };

    // 检查必需数据是否为空
    if kl_input_records.is_empty() || klc_state_records.is_empty() {
        return Err(anyhow!("必需的测试数据为空"));
    }

    if test_config.compare_bi && bi_state_records.is_empty() {
        return Err(anyhow!("笔状态数据为空，但配置要求比较笔"));
    }

    // 提取数据
    let klu_input_data = extract_klu_input_data(&kl_input_records)?;
    let klc_state_data = extract_klc_state_data(&klc_state_headers, &klc_state_records)?;
    let bi_state_data = if test_config.compare_bi {
        extract_bi_state_data(&bi_state_headers, &bi_state_records)?
    } else {
        Vec::new()
    };

    let seg_state_data = if test_config.compare_seg && !seg_state_records.is_empty() {
        extract_seg_state_data(&seg_state_headers, &seg_state_records)?
    } else {
        Vec::new()
    };

    let zs_state_data = if test_config.compare_zs && !zs_state_records.is_empty() {
        extract_zs_state_data(&zs_state_headers, &zs_state_records)?
    } else {
        Vec::new()
    };

    let bsp_state_data = if test_config.compare_bsp && !bsp_state_records.is_empty() {
        extract_bsp_state_data(&bsp_state_headers, &bsp_state_records)?
    } else {
        Vec::new()
    };

    let segseg_state_data = if test_config.compare_segseg && !segseg_state_records.is_empty() {
        extract_segseg_state_data(&segseg_state_headers, &segseg_state_records)?
    } else {
        Vec::new()
    };

    let segzs_state_data = if test_config.compare_segzs && !segzs_state_records.is_empty() {
        extract_segzs_state_data(&segzs_state_headers, &segzs_state_records)?
    } else {
        Vec::new()
    };

    let segbsp_state_data = if test_config.compare_segbsp && !segbsp_state_records.is_empty() {
        extract_segbsp_state_data(&segbsp_state_headers, &segbsp_state_records)?
    } else {
        Vec::new()
    };

    let metric_state_data = if !metric_state_records.is_empty() {
        extract_metric_state_data(&metric_state_records)?
    } else {
        Vec::new()
    };

    Ok((
        klu_input_data,
        klc_state_data,
        bi_state_data,
        seg_state_data,
        zs_state_data,
        bsp_state_data,
        segseg_state_data,
        segzs_state_data,
        segbsp_state_data,
        metric_state_data,
    ))
}

/// 加载一个最终数据的通用方法
fn load_final_data(csv_path: &Path, data_type: &str) -> Result<Vec<csv::StringRecord>> {
    // 尝试从CSV文件加载
    if csv_path.exists() {
        let file = std::fs::File::open(csv_path)?;
        let mut rdr = csv::ReaderBuilder::new()
            .has_headers(true)
            .from_reader(file);

        let records: Result<Vec<csv::StringRecord>, _> = rdr.records().collect();
        match records {
            Ok(recs) => Ok(recs),
            Err(e) => Err(anyhow!(
                "从CSV加载{}数据失败: {} - {}",
                data_type,
                csv_path.display(),
                e
            )),
        }
    } else {
        Err(anyhow!(
            "{} CSV文件不存在: {}",
            data_type,
            csv_path.display()
        ))
    }
}

/// 加载最终K线合并数据
pub fn load_final_klc_data() -> Result<Vec<super::test_utils::FinalKlcRow>> {
    let klc_path = get_data_path("../test_data/python_klc_1m.csv");
    super::test_utils::read_csv_to_final_klc(&klc_path)
}

/// 加载最终笔数据
pub fn load_final_bi_data() -> Result<Vec<FinalBiData>> {
    let csv_path = get_data_path("../test_data/python_bi_1m.csv");

    let mut rdr = csv::Reader::from_path(&csv_path)?;
    let headers = rdr
        .headers()
        .with_context(|| format!("无法读取笔 CSV 头: {}", csv_path.display()))?
        .clone();
    let mut records = Vec::new();
    for rec in rdr.records() {
        records.push(rec?);
    }
    let mut result = Vec::new();

    for (idx, record) in records.iter().enumerate() {
        // 必需列
        let idx_str = record
            .get(0)
            .ok_or_else(|| anyhow!("行{}缺少idx字段", idx + 1))?;
        let idx = usize::from_str(idx_str)
            .with_context(|| format!("行{}无法解析idx: '{}'", idx + 1, idx_str))?;

        let start_klc_idx = record
            .get(1)
            .ok_or_else(|| anyhow!("行{}缺少start_klc_idx字段", idx + 1))?
            .parse::<usize>()
            .with_context(|| format!("行{}无法解析start_klc_idx", idx + 1))?;
        let end_klc_idx = record
            .get(2)
            .ok_or_else(|| anyhow!("行{}缺少end_klc_idx字段", idx + 1))?
            .parse::<usize>()
            .with_context(|| format!("行{}无法解析end_klc_idx", idx + 1))?;
        let high = record
            .get(3)
            .ok_or_else(|| anyhow!("行{}缺少high字段", idx + 1))?
            .parse::<f64>()
            .with_context(|| format!("行{}无法解析high", idx + 1))?;
        let low = record
            .get(4)
            .ok_or_else(|| anyhow!("行{}缺少low字段", idx + 1))?
            .parse::<f64>()
            .with_context(|| format!("行{}无法解析low", idx + 1))?;

        let dir = record.get(5).map(|s| s.to_string()).unwrap_or_default();

        let is_sure = record
            .get(6)
            .ok_or_else(|| anyhow!("行{}缺少is_sure字段", idx + 1))?
            .to_string();

        // 可选列按表头名称解析
        let seg_idx = get_optional_usize(&headers, record, "seg_idx")?;
        let parent_seg_idx = get_optional_usize(&headers, record, "parent_seg_idx")?;
        let next_idx = get_optional_usize(&headers, record, "next_idx")?;
        let pre_idx = get_optional_usize(&headers, record, "pre_idx")?;
        let bsp_types = get_optional_string(&headers, record, "bsp_types");
        let sure_end_cnt = get_optional_usize(&headers, record, "sure_end_cnt")?;

        let bi_data = FinalBiData {
            idx,
            start_klc_idx,
            end_klc_idx,
            high,
            low,
            dir,
            start_dt: None, // 日期时间解析待实现
            end_dt: None,   // 日期时间解析待实现
            is_sure,
            seg_idx,
            parent_seg_idx,
            next_idx,
            pre_idx,
            bsp_types,
            sure_end_cnt,
        };
        result.push(bi_data);
    }

    //println!("成功加载 {} 笔数据记录", result.len());
    Ok(result)
}

/// 加载最终线段数据
pub fn load_final_seg_data() -> Result<Vec<FinalSegData>> {
    let csv_path = get_data_path("../test_data/python_seg_1m.csv");

    let mut rdr = csv::Reader::from_path(&csv_path)?;
    let headers = rdr
        .headers()
        .with_context(|| format!("无法读取线段 CSV 头: {}", csv_path.display()))?
        .clone();
    let mut records = Vec::new();
    for rec in rdr.records() {
        records.push(rec?);
    }
    let mut result = Vec::new();

    for (idx, record) in records.iter().enumerate() {
        // 检查记录是否为空或列数不足
        if record.len() < 7 {
            return Err(anyhow!("记录为空或列数不足，第{}行", idx + 1));
        }

        // 安全获取各列，按照Python实际的CSV格式
        // seg_idx,start_bi_idx,end_bi_idx,direction,high,low,is_sure,reason,zs_lst_count,seg_seg_idx,parent_seg_idx
        let seg_idx_str = record
            .get(0)
            .ok_or_else(|| anyhow!("行{}缺少seg_idx字段", idx + 1))?;
        let seg_idx = usize::from_str(seg_idx_str)
            .with_context(|| format!("行{}无法解析seg_idx: '{}'", idx + 1, seg_idx_str))?;

        let start_bi_idx_str = record
            .get(1)
            .ok_or_else(|| anyhow!("行{}缺少start_bi_idx字段", idx + 1))?;
        let start_bi_idx = usize::from_str(start_bi_idx_str).with_context(|| {
            format!("行{}无法解析start_bi_idx: '{}'", idx + 1, start_bi_idx_str)
        })?;

        let end_bi_idx_str = record
            .get(2)
            .ok_or_else(|| anyhow!("行{}缺少end_bi_idx字段", idx + 1))?;
        let end_bi_idx = usize::from_str(end_bi_idx_str)
            .with_context(|| format!("行{}无法解析end_bi_idx: '{}'", idx + 1, end_bi_idx_str))?;

        let direction = record
            .get(3)
            .ok_or_else(|| anyhow!("行{}缺少direction字段", idx + 1))?
            .to_string();

        let high_str = record
            .get(4)
            .ok_or_else(|| anyhow!("行{}缺少high字段", idx + 1))?;
        let high = f64::from_str(high_str)
            .with_context(|| format!("行{}无法解析high: '{}'", idx + 1, high_str))?;

        let low_str = record
            .get(5)
            .ok_or_else(|| anyhow!("行{}缺少low字段", idx + 1))?;
        let low = f64::from_str(low_str)
            .with_context(|| format!("行{}无法解析low: '{}'", idx + 1, low_str))?;

        let is_sure = record
            .get(6)
            .ok_or_else(|| anyhow!("行{}缺少is_sure字段", idx + 1))?
            .to_string();

        // reason字段在第7个位置（索引7）
        let reason = if record.len() > 7 {
            record.get(7).unwrap_or("").to_string()
        } else {
            String::new()
        };

        // zs_lst_count字段在第8个位置（索引8）
        let zs_lst_count_str = if record.len() > 8 {
            record.get(8).unwrap_or("0")
        } else {
            "0"
        };
        let zs_lst_count = usize::from_str(zs_lst_count_str).with_context(|| {
            format!("行{}无法解析zs_lst_count: '{}'", idx + 1, zs_lst_count_str)
        })?;

        // 该 CSV 口径未提供 start_k_idx 和 end_k_idx，统一置为 None。
        let start_k_idx = None;
        let end_k_idx = None;

        // 可选字段
        let seg_seg_idx = get_optional_usize(&headers, record, "seg_seg_idx")?;
        let parent_seg_idx = get_optional_usize(&headers, record, "parent_seg_idx")?;
        let next_idx = get_optional_usize(&headers, record, "next_idx")?;
        let pre_idx = get_optional_usize(&headers, record, "pre_idx")?;
        let eigen_dir = get_optional_string(&headers, record, "eigen_dir");
        let eigen_lv = get_optional_string(&headers, record, "eigen_lv");
        let eigen_ele0 = get_optional_string(&headers, record, "eigen_ele0");
        let eigen_ele1 = get_optional_string(&headers, record, "eigen_ele1");
        let eigen_ele1_gap = get_optional_bool(&headers, record, "eigen_ele1_gap");
        let eigen_ele2 = get_optional_string(&headers, record, "eigen_ele2");
        let eigen_lst = get_optional_string(&headers, record, "eigen_lst");
        let eigen_last_evidence_idx =
            get_optional_usize(&headers, record, "eigen_last_evidence_idx")?;

        let seg_data = FinalSegData {
            seg_idx,
            start_bi_idx,
            end_bi_idx,
            direction,
            high,
            low,
            is_sure,
            start_k_idx,
            end_k_idx,
            reason,
            zs_lst_count,
            seg_seg_idx,
            parent_seg_idx,
            next_idx,
            pre_idx,
            eigen_dir,
            eigen_lv,
            eigen_ele0,
            eigen_ele1,
            eigen_ele1_gap,
            eigen_ele2,
            eigen_lst,
            eigen_last_evidence_idx,
        };
        result.push(seg_data);
    }

    //println!("成功加载 {} 线段数据记录", result.len());
    Ok(result)
}

/// 重新编写买卖点数据加载函数，支持多类型买卖点，使用Result处理错误
pub fn load_final_bsp_data() -> Result<Vec<FinalBSPData>> {
    let csv_path = get_data_path("../test_data/python_bsp_1m.csv");

    let records = load_final_data(&csv_path, "买卖点")?;
    let mut result = Vec::new();

    // 处理记录数据
    for (idx, record) in records.iter().enumerate() {
        // 检查记录是否为空或列数不足
        if record.len() < 3 {
            return Err(anyhow!("记录为空或列数不足，第{}行", idx + 1));
        }

        // 按照Python实际的CSV格式解析字段
        // is_buy,bi_idx,types,klu_idx,relate_bsp1_idx
        let is_buy_str = record
            .get(0)
            .ok_or_else(|| anyhow!("行{}缺少is_buy字段", idx + 1))?;
        let is_buy = matches!(is_buy_str, "True" | "true" | "1");

        let bi_idx_str = record
            .get(1)
            .ok_or_else(|| anyhow!("行{}缺少bi_idx字段", idx + 1))?;
        let bi_idx = usize::from_str(bi_idx_str)
            .with_context(|| format!("行{}无法解析bi_idx: '{}'", idx + 1, bi_idx_str))?;

        let types_str = record
            .get(2)
            .ok_or_else(|| anyhow!("行{}缺少types字段", idx + 1))?;

        // 【新增】解析多类型买卖点（支持逗号分隔的类型，如"2,3b"）
        let bsp_types: Vec<String> = if types_str.contains(',') {
            // 多类型情况：分割并标准化每个类型
            types_str
                .split(',')
                .map(|t| {
                    let trimmed = t.trim();
                    match trimmed.to_lowercase().as_str() {
                        "1" => "T1".to_string(),
                        "1p" => "T1P".to_string(),
                        "2" => "T2".to_string(),
                        "2s" => "T2S".to_string(),
                        "3a" => "T3A".to_string(),
                        "3b" => "T3B".to_string(),
                        _ => trimmed.to_uppercase(), // 默认转为大写
                    }
                })
                .collect()
        } else {
            // 单类型情况：标准化单个类型
            let normalized = match types_str.to_lowercase().as_str() {
                "1" => "T1".to_string(),
                "1p" => "T1P".to_string(),
                "2" => "T2".to_string(),
                "2s" => "T2S".to_string(),
                "3a" => "T3A".to_string(),
                "3b" => "T3B".to_string(),
                _ => types_str.to_uppercase(), // 默认转为大写
            };
            vec![normalized]
        };

        // 可选字段: k_idx
        let k_idx = if record.len() > 3 {
            let k_idx_str = record.get(3).unwrap_or("0");
            if k_idx_str.is_empty() || k_idx_str == "0" {
                None
            } else {
                let val = usize::from_str(k_idx_str)
                    .with_context(|| format!("行{}无法解析k_idx: '{}'", idx + 1, k_idx_str))?;
                if val > 0 { Some(val) } else { None }
            }
        } else {
            None
        };

        // 可选字段: relate_bsp1_bi_idx
        let relate_bsp1_bi_idx = if record.len() > 4 {
            let rel_idx_str = record.get(4).unwrap_or("0");
            if rel_idx_str.is_empty() || rel_idx_str == "0" {
                None
            } else {
                let val = usize::from_str(rel_idx_str).with_context(|| {
                    format!("行{}无法解析relate_bsp1_bi_idx: '{}'", idx + 1, rel_idx_str)
                })?;
                if val > 0 { Some(val) } else { None }
            }
        } else {
            None
        };

        let features = if record.len() > 5 {
            record.get(5).map(|s| s.to_string())
        } else {
            None
        };

        let is_segbsp = if record.len() > 6 {
            match record.get(6).unwrap_or("") {
                "True" | "true" | "1" => Some(true),
                "False" | "false" | "0" => Some(false),
                _ => None,
            }
        } else {
            None
        };

        // 创建最终数据对象
        let bsp_data = FinalBSPData {
            bi_idx,
            is_buy,
            bsp_types,
            relate_bsp1_bi_idx,
            features,
            k_idx,
            is_segbsp,
        };

        result.push(bsp_data);
    }

    //println!("成功加载 {} 买卖点数据记录", result.len());
    Ok(result)
}

/// 加载最终线段的线段数据
pub fn load_final_seg_seg_data() -> Result<Vec<FinalSegSegData>> {
    let csv_path = get_data_path("../test_data/python_segseg_1m.csv");

    let records = load_final_data(&csv_path, "线段线段")?;
    let mut result = Vec::new();

    for (idx, record) in records.iter().enumerate() {
        // 检查记录是否为空或列数不足
        if record.len() < 7 {
            return Err(anyhow!("记录为空或列数不足，第{}行", idx + 1));
        }

        // 按照Python实际的CSV格式解析字段
        // seg_idx,start_bi_idx,end_bi_idx,direction,high,low,is_sure,reason,zs_lst_count,seg_seg_idx,parent_seg_idx
        let seg_idx_str = record
            .get(0)
            .ok_or_else(|| anyhow!("行{}缺少seg_idx字段", idx + 1))?;
        let seg_seg_idx = usize::from_str(seg_idx_str)
            .with_context(|| format!("行{}无法解析seg_idx: '{}'", idx + 1, seg_idx_str))?;

        let start_bi_idx_str = record
            .get(1)
            .ok_or_else(|| anyhow!("行{}缺少start_bi_idx字段", idx + 1))?;
        let start_seg_idx = usize::from_str(start_bi_idx_str).with_context(|| {
            format!("行{}无法解析start_bi_idx: '{}'", idx + 1, start_bi_idx_str)
        })?;

        let end_bi_idx_str = record
            .get(2)
            .ok_or_else(|| anyhow!("行{}缺少end_bi_idx字段", idx + 1))?;
        let end_seg_idx = usize::from_str(end_bi_idx_str)
            .with_context(|| format!("行{}无法解析end_bi_idx: '{}'", idx + 1, end_bi_idx_str))?;

        let direction = record
            .get(3)
            .ok_or_else(|| anyhow!("行{}缺少direction字段", idx + 1))?
            .to_string();

        let high_str = record
            .get(4)
            .ok_or_else(|| anyhow!("行{}缺少high字段", idx + 1))?;
        let high = f64::from_str(high_str)
            .with_context(|| format!("行{}无法解析high: '{}'", idx + 1, high_str))?;

        let low_str = record
            .get(5)
            .ok_or_else(|| anyhow!("行{}缺少low字段", idx + 1))?;
        let low = f64::from_str(low_str)
            .with_context(|| format!("行{}无法解析low: '{}'", idx + 1, low_str))?;

        let is_sure = record
            .get(6)
            .ok_or_else(|| anyhow!("行{}缺少is_sure字段", idx + 1))?
            .to_string();

        // Python CSV的线段的线段数据实际上就是线段数据，没有独立的必要字段验证
        // 因为数据是0索引的，0值是有效的
        if direction.is_empty() || high.is_nan() || low.is_nan() || is_sure.is_empty() {
            return Err(anyhow!("行{}缺少线段线段必要列或值无效", idx + 1));
        }

        let segseg_data = FinalSegSegData {
            seg_seg_idx,
            start_seg_idx,
            end_seg_idx,
            direction,
            high,
            low,
            is_sure,
        };
        result.push(segseg_data);
    }

    //println!("成功加载 {} 线段线段数据记录", result.len());
    Ok(result)
}

/// 加载最终线段买卖点数据
pub fn load_final_segbsp_data() -> Result<Vec<FinalSegBSPData>> {
    let csv_path = get_data_path("../test_data/python_segbsp_1m.csv");

    let records = load_final_data(&csv_path, "线段买卖点")?;
    let mut result = Vec::new();

    // 处理记录数据
    for (idx, record) in records.iter().enumerate() {
        // 检查记录是否为空或列数不足
        if record.len() < 3 {
            return Err(anyhow!("记录为空或列数不足，第{}行", idx + 1));
        }

        // 按照Python实际的CSV格式解析字段
        // is_buy,seg_idx,types,relate_bsp1_idx
        let is_buy_str = record
            .get(0)
            .ok_or_else(|| anyhow!("行{}缺少is_buy字段", idx + 1))?;
        let is_buy = matches!(is_buy_str, "True" | "true" | "1");

        let seg_idx_str = record
            .get(1)
            .ok_or_else(|| anyhow!("行{}缺少seg_idx字段", idx + 1))?;
        let seg_idx = usize::from_str(seg_idx_str)
            .with_context(|| format!("行{}无法解析seg_idx: '{}'", idx + 1, seg_idx_str))?;

        let types_str = record
            .get(2)
            .ok_or_else(|| anyhow!("行{}缺少types字段", idx + 1))?;

        // 【新增】解析多类型买卖点（支持逗号分隔的类型，如"2,3b"）
        let bsp_types: Vec<String> = if types_str.contains(',') {
            // 多类型情况：分割并标准化每个类型
            types_str
                .split(',')
                .map(|t| {
                    let trimmed = t.trim();
                    match trimmed.to_lowercase().as_str() {
                        "1" => "T1".to_string(),
                        "1p" => "T1P".to_string(),
                        "2" => "T2".to_string(),
                        "2s" => "T2S".to_string(),
                        "3a" => "T3A".to_string(),
                        "3b" => "T3B".to_string(),
                        _ => trimmed.to_uppercase(), // 默认转为大写
                    }
                })
                .collect()
        } else {
            // 单类型情况：标准化单个类型
            let normalized = match types_str.to_lowercase().as_str() {
                "1" => "T1".to_string(),
                "1p" => "T1P".to_string(),
                "2" => "T2".to_string(),
                "2s" => "T2S".to_string(),
                "3a" => "T3A".to_string(),
                "3b" => "T3B".to_string(),
                _ => types_str.to_uppercase(), // 默认转为大写
            };
            vec![normalized]
        };

        // 可选字段: relate_bsp1_seg_idx
        let relate_bsp1_seg_idx = if record.len() > 3 {
            let rel_idx_str = record.get(3).unwrap_or("0");
            if rel_idx_str.is_empty() || rel_idx_str == "0" {
                None
            } else {
                let val = usize::from_str(rel_idx_str).with_context(|| {
                    format!(
                        "行{}无法解析relate_bsp1_seg_idx: '{}'",
                        idx + 1,
                        rel_idx_str
                    )
                })?;
                if val > 0 { Some(val) } else { None }
            }
        } else {
            None
        };

        // 创建最终数据对象
        let segbsp_data = FinalSegBSPData {
            seg_idx,
            is_buy,
            bsp_types,
            relate_bsp1_seg_idx,
        };

        result.push(segbsp_data);
    }

    //println!("成功加载 {} 线段买卖点数据记录", result.len());
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::load_test_data_from_dir;
    use crate::bar_by_bar_test::test_types::TestConfig;
    use std::fs;
    use tempfile::TempDir;

    fn write_file(dir: &TempDir, name: &str, content: &str) {
        fs::write(dir.path().join(name), content).expect("测试文件写入失败");
    }

    fn prepare_minimal_common_files(dir: &TempDir) {
        write_file(
            dir,
            "klu_1m.csv",
            "time,open,high,low,close,volume\n2024-01-01 00:00:00,1,2,0.5,1.5,100\n",
        );
        write_file(
            dir,
            "python_bar_to_klc_state_1m.csv",
            "input_bar_id,input_bar_time,klc_count,klc_tail_json\n0,2024-01-01 00:00:00,1,[]\n",
        );
    }

    #[test]
    fn enabled_compare_item_requires_python_baseline_file() {
        let dir = TempDir::new().expect("临时目录创建失败");
        prepare_minimal_common_files(&dir);

        let config = TestConfig {
            compare_bi: false,
            compare_seg: true,
            ..TestConfig::default()
        };
        let err = load_test_data_from_dir(&config, Some(dir.path()))
            .expect_err("缺少线段状态基线时应直接失败");
        let message = format!("{err:#}");
        assert!(
            message.contains("线段状态"),
            "错误信息应指向缺失的线段状态基线，实际: {message}"
        );
    }

    #[test]
    fn disabled_compare_item_does_not_require_python_baseline_file() {
        let dir = TempDir::new().expect("临时目录创建失败");
        prepare_minimal_common_files(&dir);
        write_file(
            &dir,
            "python_bar_to_bi_state_1m.csv",
            "input_bar_id,input_bar_time,bi_count,bi_tail_json\n0,2024-01-01 00:00:00,0,[]\n",
        );

        let config = TestConfig {
            compare_bi: true,
            compare_seg: false,
            compare_zs: false,
            compare_bsp: false,
            compare_segseg: false,
            compare_segzs: false,
            compare_segbsp: false,
            ..TestConfig::default()
        };
        load_test_data_from_dir(&config, Some(dir.path()))
            .expect("未启用的比较项不应要求额外基线文件");
    }

    #[test]
    fn compare_bsp_does_not_require_seg_state_file() {
        let dir = TempDir::new().expect("临时目录创建失败");
        prepare_minimal_common_files(&dir);
        write_file(
            &dir,
            "python_bar_to_bsp_state_1m.csv",
            "input_bar_id,input_bar_time,last_sure_pos,last_sure_seg_idx,bsp_count,bsp_tail_json,relation_non1_count,relation_resolved_count,relation_missing_count,relation_signature\n0,2024-01-01 00:00:00,-1,-1,0,[],0,0,0,cbf29ce484222325\n",
        );

        let config = TestConfig {
            compare_bi: false,
            compare_seg: false,
            compare_zs: false,
            compare_bsp: true,
            compare_segseg: false,
            compare_segzs: false,
            compare_segbsp: false,
            ..TestConfig::default()
        };
        load_test_data_from_dir(&config, Some(dir.path()))
            .expect("仅比较买卖点时不应额外要求线段状态基线");
    }

    #[test]
    fn compare_bsp_requires_relation_summary_columns() {
        let dir = TempDir::new().expect("临时目录创建失败");
        prepare_minimal_common_files(&dir);
        write_file(
            &dir,
            "python_bar_to_bsp_state_1m.csv",
            "input_bar_id,input_bar_time,last_sure_pos,last_sure_seg_idx,bsp_count,bsp_tail_json\n0,2024-01-01 00:00:00,-1,-1,0,[]\n",
        );

        let config = TestConfig {
            compare_bi: false,
            compare_seg: false,
            compare_zs: false,
            compare_bsp: true,
            compare_segseg: false,
            compare_segzs: false,
            compare_segbsp: false,
            ..TestConfig::default()
        };
        let err = load_test_data_from_dir(&config, Some(dir.path()))
            .expect_err("启用买卖点比较时旧格式状态文件必须失败");
        let message = format!("{err:#}");
        assert!(
            message.contains("relation_non1_count"),
            "错误信息应指向缺失的 BSP 关系摘要列，实际: {message}"
        );
    }

    #[test]
    fn compare_segzs_does_not_require_seg_state_file() {
        let dir = TempDir::new().expect("临时目录创建失败");
        prepare_minimal_common_files(&dir);
        write_file(
            &dir,
            "python_bar_to_segzs_state_1m.csv",
            "input_bar_id,input_bar_time,segzs_count,segzs_last_sure_pos,segzs_last_seg_idx,segzs_free_item_lst,segzs_tail_json\n0,2024-01-01 00:00:00,0,-1,-1,[],[]\n",
        );

        let config = TestConfig {
            compare_bi: false,
            compare_seg: false,
            compare_zs: false,
            compare_bsp: false,
            compare_segseg: false,
            compare_segzs: true,
            compare_segbsp: false,
            ..TestConfig::default()
        };
        load_test_data_from_dir(&config, Some(dir.path()))
            .expect("仅比较线段中枢时不应额外要求线段状态基线");
    }
}
