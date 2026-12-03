use anyhow::{Context, Result};
use axum::{Json, Router, extract::State, http::StatusCode, routing::post};
use chan_core::{BarData, ChanConfig, ChanEngine, common::CFreq, domain::Element};
use chrono::{DateTime, NaiveDateTime, Utc};
use chan_core::domain::{CBi, CZS};
use serde::{Deserialize, Serialize};
use std::{fs::File, io::{BufRead, BufReader}, path::Path, sync::Arc};

const PORT: u16 = 8002;
const INPUT_CSV: &str = "examples/TSLA_daily.csv";

#[derive(Deserialize)]
struct AnalyzeRequest {
    code: String,
    level: String,
}

#[derive(Serialize)]
struct ApiResponse {
    code: u16,
    message: String,
    data: AnalyzeData,
}

#[derive(Serialize)]
struct AnalyzeData {
    symbol: String,
    market: String,
    level: String,
    cache_file: String,
    summary: Summary,
    raw_kline_list: Vec<RawKline>,
    bi_list: Vec<BiItem>,
    zs_list: Vec<ZsItem>,
    bsp_list: Vec<BspItem>,
    macd_list: Vec<MacdItem>,
}

#[derive(Serialize)]
struct Summary {
    raw_kline_count: usize,
    bi_count: usize,
    zs_count: usize,
    bsp_count: usize,
}

#[derive(Serialize)]
struct RawKline {
    idx: usize,
    time: String,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
    volume: f64,
}

#[derive(Serialize)]
struct BiItem {
    idx: usize,
    dir: String,
    is_sure: bool,
    seg_idx: Option<usize>,
    begin_klu_idx: Option<usize>,
    end_klu_idx: Option<usize>,
    begin_time: Option<String>,
    end_time: Option<String>,
    begin_price: f64,
    end_price: f64,
}

#[derive(Serialize)]
struct ZsItem {
    idx: usize,
    begin_bi_idx: Option<usize>,
    end_bi_idx: Option<usize>,
    bi_in_idx: Option<usize>,
    bi_out_idx: Option<usize>,
    begin_time: Option<String>,
    end_time: Option<String>,
    low: f64,
    high: f64,
    peak_low: f64,
    peak_high: f64,
    bi_idx_list: Vec<usize>,
}

#[derive(Serialize)]
struct BspItem {
    idx: usize,
    bi_idx: Option<usize>,
    klu_idx: Option<usize>,
    time: Option<String>,
    price: Option<f64>,
    is_buy: bool,
    types: Vec<String>,
    is_sure: Option<bool>,
}

#[derive(Serialize)]
struct MacdItem {
    time: String,
    dif: f64,
    dea: f64,
    macd: f64,
}

fn normalize_code(code: &str) -> String {
    code.trim().to_uppercase().split(['.', ':']).next().unwrap_or_default().to_string()
}

fn parse_level(level: &str) -> Result<(CFreq, String)> {
    let normalized = level.trim().to_ascii_lowercase();
    let freq_name = match normalized.as_str() {
        "1d" | "1day" | "d" => "1d",
        "15m" | "30m" | "1h" | "2h" | "4h" => normalized.as_str(),
        _ => anyhow::bail!("unsupported level: {level}"),
    };
    Ok((CFreq::parse(freq_name)?, match freq_name {
        "1d" => "1D".to_string(),
        other => other.to_ascii_uppercase(),
    }))
}

fn find_input_csv() -> Result<&'static str> {
    [INPUT_CSV, "TSLA_daily.csv"]
        .into_iter()
        .find(|path| Path::new(path).exists())
        .context("TSLA_daily.csv not found; run from chan-core root or provide examples/TSLA_daily.csv")
}

fn parse_datetime(value: &str) -> Result<DateTime<Utc>> {
    if let Ok(dt) = NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S") {
        return Ok(dt.and_utc());
    }
    let date = chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .with_context(|| format!("invalid datetime: {value}"))?;
    Ok(date.and_hms_opt(0, 0, 0).context("invalid date")?.and_utc())
}

fn time_string(value: i64) -> String {
    DateTime::<Utc>::from_timestamp_millis(value)
        .map(|dt| dt.format("%Y/%m/%d 00:00").to_string())
        .unwrap_or_default()
}

fn analyze(req: AnalyzeRequest) -> Result<ApiResponse> {
    let symbol = normalize_code(&req.code);
    anyhow::ensure!(!symbol.is_empty(), "code must not be empty");
    let (freq, level) = parse_level(&req.level)?;
    // This API demo deliberately uses the supplied daily TSLA CSV for all accepted levels.
    anyhow::ensure!(freq == CFreq::parse("1d")?, "demo CSV only contains daily bars; request level 1d");
    let input = find_input_csv()?;
    let mut engine = ChanEngine::new(ChanConfig::default());
    let reader = BufReader::new(File::open(input)?);
    let mut raw = Vec::new();

    for (line_idx, line) in reader.lines().enumerate() {
        let line = line?;
        if line_idx == 0 || line.trim().is_empty() { continue; }
        let c: Vec<_> = line.split(',').map(str::trim).collect();
        anyhow::ensure!(c.len() >= 6, "invalid CSV row {}", line_idx + 1);
        let dt = parse_datetime(c[0]).with_context(|| format!("CSV row {}", line_idx + 1))?;
        let open = c[1].parse::<f64>()?;
        let high = c[2].parse::<f64>()?;
        let low = c[3].parse::<f64>()?;
        let close = c[4].parse::<f64>()?;
        let volume = c[5].parse::<f64>()?;
        let idx = raw.len();
        raw.push(RawKline { idx, time: time_string(dt.timestamp_millis()), open, high, low, close, volume });
        engine.push_bar(freq, &BarData::new(dt, open, high, low, close, volume))?;
    }

    let ctx = engine.context();
    let bis: Vec<_> = ctx.core.bis.iter().map(|bi| {
        let begin = bi.get_begin_klu(&ctx.core).ok();
        let end = bi.get_end_klu(&ctx.core).ok();
        BiItem {
            idx: bi.idx,
            dir: format!("{:?}", bi.dir()),
            is_sure: bi.is_sure,
            seg_idx: bi.seg_idx,
            begin_klu_idx: begin.map(|klu| klu.idx),
            end_klu_idx: end.map(|klu| klu.idx),
            begin_time: begin.map(|klu| time_string(klu.time)),
            end_time: end.map(|klu| time_string(klu.time)),
            begin_price: bi.get_begin_val(&ctx.core),
            end_price: bi.get_end_val(&ctx.core),
        }
    }).collect();

    let export_zs = |items: &[CZS<CBi>]| items.iter().enumerate().map(|(idx, item)| ZsItem {
        idx,
        begin_bi_idx: Some(item.begin_element_id),
        end_bi_idx: Some(item.end_element_id),
        bi_in_idx: item.bi_in_id,
        bi_out_idx: item.bi_out_id,
        begin_time: ctx.klus.get(item.begin_klu_id).map(|klu| time_string(klu.time)),
        end_time: ctx.klus.get(item.end_klu_id).map(|klu| time_string(klu.time)),
        low: item.low,
        high: item.high,
        peak_low: item.peak_low,
        peak_high: item.peak_high,
        bi_idx_list: item.element_list.iter().map(|&i| i as usize).collect(),
    }).collect::<Vec<_>>();
    let zs = export_zs(&ctx.core.bzs);

    let raw_bsps = engine.get_bsp_list();
    let seg_bsp_offset = raw_bsps.len();
    let mut raw_bsps = raw_bsps;
    raw_bsps.extend(engine.get_seg_bsp_list());
    let bsps: Vec<_> = raw_bsps.iter().enumerate().map(|(idx, bsp)| {
        let klu = ctx.klus.get(bsp.klu_idx);
        let is_segment = idx >= seg_bsp_offset;
        BspItem {
            idx,
            bi_idx: (!is_segment).then_some(bsp.element),
            klu_idx: Some(bsp.klu_idx),
            time: klu.map(|item| time_string(item.time)),
            price: klu.map(|item| item.close),
            is_buy: bsp.is_buy,
            types: bsp.types.iter().map(|kind| format!("{kind:?}")).collect(),
            is_sure: (!is_segment).then(|| ctx.core.bis.get(bsp.element).map(|bi| bi.is_sure)).flatten(),
        }
    }).collect();

    let response = ApiResponse {
        code: 0,
        message: "ok".to_string(),
        data: AnalyzeData {
            symbol: symbol.clone(),
            market: "US".to_string(),
            level,
            cache_file: format!("kline://{symbol}/{}", req.level.to_ascii_lowercase()),
            summary: Summary {
                raw_kline_count: raw.len(),
                bi_count: bis.len(),
                zs_count: zs.len(),
                bsp_count: bsps.len(),
            },
            raw_kline_list: raw,
            bi_list: bis,
            zs_list: zs,
            bsp_list: bsps,
            macd_list: Vec::new(),
        },
    };
    Ok(response)
}

async fn analyze_handler(
    State(_state): State<Arc<()>>,
    Json(payload): Json<AnalyzeRequest>,
) -> Result<Json<ApiResponse>, (StatusCode, Json<serde_json::Value>)> {
    analyze(payload)
        .map(Json)
        .map_err(|error| (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "code": 400,
                "message": error.to_string(),
                "data": null
            })),
        ))
}

#[tokio::main]
async fn main() -> Result<()> {
    let app = Router::new()
        .route("/api/chan/analyze", post(analyze_handler))
        .with_state(Arc::new(()));
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", PORT)).await?;
    println!("analyze API demo listening on http://127.0.0.1:{PORT}");
    axum::serve(listener, app).await?;
    Ok(())
}
