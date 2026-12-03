use anyhow::{Context, Result};
use chan_core::{BarData, ChanConfig, ChanEngine, common::CFreq, domain::Element};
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
    symbol: String,
    timeframe: String,
    total_bars: usize,
    klu_count: usize,
    bi_count: usize,
    seg_count: usize,
    bzs_count: usize,
    szs_count: usize,
    bsp_count: usize,
    bis: Vec<BiExport>,
    bzs: Vec<ZsExport>,
    szs: Vec<ZsExport>,
    bsps: Vec<BspExport>,
}

fn main() -> Result<()> {
    let input = ["examples/TSLA_daily.csv", "TSLA_daily.csv"]
        .into_iter()
        .find(|path| Path::new(path).exists())
        .context("TSLA_daily.csv not found (expected in the repository's examples directory)")?;
    let output = "examples/TSLA_daily_result.json";

    let mut engine = ChanEngine::new(ChanConfig::default());
    let freq = CFreq::parse("1d")?;
    let reader = BufReader::new(File::open(input)?);
    let mut total_bars = 0;

    for (line_idx, line) in reader.lines().enumerate() {
        let line = line?;
        if line_idx == 0 || line.trim().is_empty() {
            continue;
        }
        let columns: Vec<_> = line.split(',').map(str::trim).collect();
        anyhow::ensure!(columns.len() >= 6, "invalid CSV row {}", line_idx + 1);
        let time = NaiveDateTime::parse_from_str(columns[0], "%Y-%m-%d %H:%M:%S")
            .with_context(|| format!("invalid datetime on CSV row {}", line_idx + 1))?
            .and_utc();
        let open = columns[1].parse::<f64>()?;
        let high = columns[2].parse::<f64>()?;
        let low = columns[3].parse::<f64>()?;
        let close = columns[4].parse::<f64>()?;
        let volume = columns[5].parse::<f64>()?;
        engine.push_bar(freq, &BarData::new(time, open, high, low, close, volume))?;
        total_bars += 1;
    }

    let ctx = engine.context();
    let bis = ctx.core.bis.iter().map(|bi| {
        let begin_klu = bi.get_begin_klu(&ctx.core).ok();
        let end_klu = bi.get_end_klu(&ctx.core).ok();
        BiExport {
            idx: bi.idx,
            is_up: bi.is_up(),
            begin_price: bi.get_begin_val(&ctx.core),
            begin_time: begin_klu.map(|klu| klu.time.to_string()).unwrap_or_default(),
            end_price: bi.get_end_val(&ctx.core),
            end_time: end_klu.map(|klu| klu.time.to_string()).unwrap_or_default(),
        }
    }).collect();

    let export_zs = |zs_list: &[chan_core::domain::CZS<chan_core::domain::CBi>]| {
        zs_list.iter().map(|zs| ZsExport {
            is_sure: zs.is_sure,
            high: zs.high,
            low: zs.low,
            mid: zs.mid,
            begin_klu_id: zs.begin_klu_id,
            end_klu_id: zs.end_klu_id,
            element_count: zs.element_list.len(),
        }).collect::<Vec<_>>()
    };
    let bzs = export_zs(&ctx.core.bzs);
    let szs: Vec<_> = ctx.core.szs.iter().map(|zs| ZsExport {
        is_sure: zs.is_sure,
        high: zs.high,
        low: zs.low,
        mid: zs.mid,
        begin_klu_id: zs.begin_klu_id,
        end_klu_id: zs.end_klu_id,
        element_count: zs.element_list.len(),
    }).collect();
    let raw_bsps = engine.get_bsp_list();
    let bsps: Vec<_> = raw_bsps.iter().map(|bsp| {
        let klu = ctx.klus.get(bsp.klu_idx);
        BspExport {
            klu_idx: bsp.klu_idx,
            is_buy: bsp.is_buy,
            types: bsp.types.iter().map(|kind| format!("{kind:?}")).collect(),
            price: klu.map(|item| item.close).unwrap_or_default(),
            time: klu.map(|item| item.time.to_string()).unwrap_or_default(),
        }
    }).collect();

    let report = ReportExport {
        symbol: "TSLA".into(),
        timeframe: "1D".into(),
        total_bars,
        klu_count: ctx.kline_units_len(),
        bi_count: ctx.bis_len(),
        seg_count: ctx.core.segs.len(),
        bzs_count: bzs.len(),
        szs_count: szs.len(),
        bsp_count: bsps.len(),
        bis,
        bzs,
        szs,
        bsps,
    };

    std::fs::write(output, serde_json::to_string_pretty(&report)?)?;
    println!("Processed {total_bars} TSLA daily bars; JSON written to {output}");
    Ok(())
}
