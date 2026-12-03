use anyhow::{Context, Result};
use chan_core::{
    BarData, ChanConfig, ChanEngine,
    common::CFreq,
    domain::Element,
};
use chrono::NaiveDateTime;
use serde::Serialize;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

#[derive(Serialize)]
struct BiExport {
    idx: usize,
    is_up: bool,
    begin_price: f64,
    begin_time: String,
    end_price: f64,
    end_time: String,
}

#[derive(Serialize)]
struct SegExport {
    id: usize,
    is_up: bool,
    start_element_id: usize,
    end_element_id: usize,
    element_count: usize,
}

#[derive(Serialize)]
struct ZsExport {
    is_sure: bool,
    high: f64,
    low: f64,
    mid: f64,
    begin_klu_id: usize,
    end_klu_id: usize,
    element_count: usize,
}

#[derive(Serialize)]
struct BspExport {
    klu_idx: usize,
    is_buy: bool,
    types: Vec<String>,
    price: f64,
    time: String,
}

#[derive(Serialize)]
struct ReportExport {
    total_bars: usize,
    klu_count: usize,
    bi_count: usize,
    seg_count: usize,
    bzs_count: usize,
    szs_count: usize,
    bsp_count: usize,
    bis: Vec<BiExport>,
    segs: Vec<SegExport>,
    bzs: Vec<ZsExport>,
    szs: Vec<ZsExport>,
    bsps: Vec<BspExport>,
}

fn main() -> Result<()> {
    let mut engine = ChanEngine::new(ChanConfig::default());
    let freq = CFreq::parse("5m")?;

    let csv_path = if Path::new("QQQ_5m.csv").exists() {
        "QQQ_5m.csv"
    } else if Path::new("examples/QQQ_5m.csv").exists() {
        "examples/QQQ_5m.csv"
    } else if Path::new("../QQQ_5m.csv").exists() {
        "../QQQ_5m.csv"
    } else if Path::new("../../QQQ_5m.csv").exists() {
        "../../QQQ_5m.csv"
    } else {
        anyhow::bail!("QQQ_5m.csv not found");
    };

    println!("正在加载数据文件: {}", csv_path);
    let file = File::open(csv_path)?;
    let reader = BufReader::new(file);

    let mut bar_count = 0;

    for (idx, line_result) in reader.lines().enumerate() {
        let line = line_result?;
        if idx == 0 {
            continue;
        }

        let cols: Vec<&str> = line.split(',').collect();
        if cols.len() < 6 {
            continue;
        }

        let time_str = cols[0].trim();
        let dt = NaiveDateTime::parse_from_str(time_str, "%Y-%m-%d %H:%M:%S")
            .with_context(|| format!("解析时间失败: {}", time_str))?
            .and_utc();
        let open = cols[1].parse::<f64>()?;
        let high = cols[2].parse::<f64>()?;
        let low = cols[3].parse::<f64>()?;
        let close = cols[4].parse::<f64>()?;
        let volume = cols[5].parse::<f64>().unwrap_or(0.0);

        let bar = BarData::new(dt, open, high, low, close, volume);
        engine.push_bar(freq, &bar)?;
        bar_count += 1;
    }

    let ctx = engine.context();

    // 1. 导出笔 (Bis)
    let mut bis_export = Vec::new();
    for bi in &ctx.core.bis {
        let begin_klu = bi.get_begin_klu(&ctx.core).ok();
        let end_klu = bi.get_end_klu(&ctx.core).ok();
        let begin_time = begin_klu.map(|k| k.time.to_string()).unwrap_or_default();
        let end_time = end_klu.map(|k| k.time.to_string()).unwrap_or_default();

        bis_export.push(BiExport {
            idx: bi.idx,
            is_up: bi.is_up(),
            begin_price: bi.get_begin_val(&ctx.core),
            begin_time,
            end_price: bi.get_end_val(&ctx.core),
            end_time,
        });
    }

    // 2. 导出线段 (Segs)
    let mut segs_export = Vec::new();
    for seg in &ctx.core.segs {
        segs_export.push(SegExport {
            id: seg.id,
            is_up: seg.dir.is_up(),
            start_element_id: seg.start_element_id,
            end_element_id: seg.end_element_id,
            element_count: seg.element_list.len(),
        });
    }

    // 3. 导出笔中枢 (BZS)
    let mut bzs_export = Vec::new();
    for bzs in &ctx.core.bzs {
        bzs_export.push(ZsExport {
            is_sure: bzs.is_sure,
            high: bzs.high,
            low: bzs.low,
            mid: bzs.mid,
            begin_klu_id: bzs.begin_klu_id,
            end_klu_id: bzs.end_klu_id,
            element_count: bzs.element_list.len(),
        });
    }

    // 4. 导出线段中枢 (SZS)
    let mut szs_export = Vec::new();
    for szs in &ctx.core.szs {
        szs_export.push(ZsExport {
            is_sure: szs.is_sure,
            high: szs.high,
            low: szs.low,
            mid: szs.mid,
            begin_klu_id: szs.begin_klu_id,
            end_klu_id: szs.end_klu_id,
            element_count: szs.element_list.len(),
        });
    }

    // 5. 导出买卖点 (BSPs)
    let raw_bsps = engine.get_bsp_list();
    let mut bsps_export = Vec::new();
    for bsp in raw_bsps {
        let types = bsp.types.iter()
            .map(|t| format!("{:?}", t))
            .collect();
        let klu_info = ctx.klus.get(bsp.klu_idx);
        let (time_str, price_val) = match klu_info {
            Some(klu) => (klu.time.to_string(), klu.close),
            None => ("未知时间".to_string(), 0.0),
        };
        bsps_export.push(BspExport {
            klu_idx: bsp.klu_idx,
            is_buy: bsp.is_buy,
            types,
            price: price_val,
            time: time_str,
        });
    }

    let report = ReportExport {
        total_bars: bar_count,
        klu_count: ctx.kline_units_len(),
        bi_count: ctx.bis_len(),
        seg_count: ctx.core.segs.len(),
        bzs_count: ctx.core.bzs.len(),
        szs_count: ctx.core.szs.len(),
        bsp_count: bsps_export.len(),
        bis: bis_export,
        segs: segs_export,
        bzs: bzs_export,
        szs: szs_export,
        bsps: bsps_export,
    };

    let json_output_path = "qqq_result.json";
    let json_str = serde_json::to_string_pretty(&report)?;
    std::fs::write(json_output_path, json_str)?;

    println!("计算完成！结果已成功导出至 JSON 文件: {}", json_output_path);
    println!("- 总 K 线数: {}", bar_count);
    println!("- 有效 KLU 数: {}", report.klu_count);
    println!("- 笔总数: {}", report.bi_count);
    println!("- 线段总数: {}", report.seg_count);
    println!("- 笔中枢总数: {}", report.bzs_count);
    println!("- 线段中枢总数: {}", report.szs_count);
    println!("- 买卖点总数: {}", report.bsp_count);

    Ok(())
}
