use anyhow::{Context, Result};
use axum::{Json, Router, extract::State, http::StatusCode, routing::post};
use chan_core::{
    BarData, ChanConfig, ChanEngine,
    common::{BSPointType, CFreq, MACDAlgo},
    config::{BSPointTypeSet, ZSAlgo},
    domain::{CBi, CZS, Element},
};
use chrono::{DateTime, NaiveDateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path, sync::Arc};
use tokio_postgres::NoTls;
use tokio_postgres_rustls::MakeRustlsConnect;

const PORT: u16 = 8002;
const DEFAULT_ENV_FILE: &str = "/etc/default/chan-api.env";

#[derive(Clone)]
struct AppState {
    database_url: String,
}

struct DbKlineRow {
    dt: DateTime<Utc>,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
    volume: f64,
}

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
    code.trim()
        .to_uppercase()
        .split(['.', ':'])
        .next()
        .unwrap_or_default()
        .to_string()
}

fn parse_level(level: &str) -> Result<(CFreq, &'static str, &'static str)> {
    let normalized = level.trim().to_ascii_lowercase();
    let (db_level, resp_level) = match normalized.as_str() {
        "15m" => ("15m", "15M"),
        "30m" => ("30m", "30M"),
        "1h" => ("1h", "1H"),
        "2h" => ("2h", "2H"),
        "4h" => ("4h", "4H"),
        "1d" | "1day" | "d" => ("1d", "1D"),
        _ => anyhow::bail!("unsupported level: {level}"),
    };
    Ok((CFreq::parse(db_level)?, db_level, resp_level))
}

fn time_string(value: i64) -> String {
    DateTime::<Utc>::from_timestamp_millis(value)
        .map(|dt| dt.format("%Y/%m/%d %H:%M").to_string())
        .unwrap_or_default()
}

fn load_database_url() -> Result<String> {
    if let Ok(url) = std::env::var("DATABASE_URL") {
        let trimmed = url.trim().to_string();
        if !trimmed.is_empty() {
            return Ok(trimmed);
        }
    }

    for env_path in [DEFAULT_ENV_FILE, ".env"] {
        if !Path::new(env_path).exists() {
            continue;
        }
        let content = fs::read_to_string(env_path)
            .with_context(|| format!("failed to read env file: {env_path}"))?;
        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let line = line.strip_prefix("export ").unwrap_or(line).trim();
            if let Some((key, value)) = line.split_once('=') {
                if key.trim() == "DATABASE_URL" {
                    let val = value
                        .trim()
                        .trim_matches('"')
                        .trim_matches('\'')
                        .to_string();
                    if !val.is_empty() {
                        return Ok(val);
                    }
                }
            }
        }
    }

    anyhow::bail!("DATABASE_URL is not set in environment or {DEFAULT_ENV_FILE}")
}

fn should_use_tls(database_url: &str) -> bool {
    let lower = database_url.to_ascii_lowercase();
    if lower.contains("sslmode=disable") {
        return false;
    }
    if (lower.contains("@localhost") || lower.contains("@127.0.0.1"))
        && !lower.contains("sslmode=require")
    {
        return false;
    }
    true
}

fn build_rustls_connector() -> MakeRustlsConnect {
    let mut root_store = rustls::RootCertStore::empty();
    root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let config = rustls::ClientConfig::builder()
        .with_root_certificates(root_store)
        .with_no_client_auth();
    MakeRustlsConnect::new(config)
}

async fn query_kline_rows(
    client: &tokio_postgres::Client,
    symbol: &str,
    db_level: &str,
) -> Result<Vec<DbKlineRow>> {
    const SQL: &str = r#"
        SELECT
            "time",
            open::double precision AS open,
            high::double precision AS high,
            low::double precision AS low,
            close::double precision AS close,
            volume
        FROM kline
        WHERE code = $1 AND level = $2
        ORDER BY "time" ASC
    "#;

    let rows = client
        .query(SQL, &[&symbol, &db_level])
        .await
        .with_context(|| format!("failed to query kline for code={symbol}, level={db_level}"))?;

    let mut result = Vec::with_capacity(rows.len());
    for row in rows {
        let naive_dt: NaiveDateTime = row.get(0);
        let open: f64 = row.get(1);
        let high: f64 = row.get(2);
        let low: f64 = row.get(3);
        let close: f64 = row.get(4);
        let volume_i64: i64 = row.get(5);
        result.push(DbKlineRow {
            dt: naive_dt.and_utc(),
            open,
            high,
            low,
            close,
            volume: volume_i64 as f64,
        });
    }
    Ok(result)
}

async fn fetch_klines_from_db(
    database_url: &str,
    symbol: &str,
    db_level: &str,
) -> Result<Vec<DbKlineRow>> {
    if should_use_tls(database_url) {
        let tls = build_rustls_connector();
        let (client, connection) = tokio_postgres::connect(database_url, tls)
            .await
            .context("failed to connect to PostgreSQL with TLS")?;
        tokio::spawn(async move {
            if let Err(err) = connection.await {
                eprintln!("postgres TLS connection error: {err}");
            }
        });
        query_kline_rows(&client, symbol, db_level).await
    } else {
        let (client, connection) = tokio_postgres::connect(database_url, NoTls)
            .await
            .context("failed to connect to PostgreSQL without TLS")?;
        tokio::spawn(async move {
            if let Err(err) = connection.await {
                eprintln!("postgres connection error: {err}");
            }
        });
        query_kline_rows(&client, symbol, db_level).await
    }
}

fn build_chan_config() -> ChanConfig {
    let mut config = ChanConfig::default();
    // 对齐 Python shared_chan_config.py: 必须开启 trigger_step 才会在 push_bar 时计算线段、中枢与买卖点
    config.global_config.trigger_step = true;
    config.zs_config.zs_algo = ZSAlgo::OverSeg;

    let target_types = BSPointTypeSet::from_slice(&[
        BSPointType::T1,
        BSPointType::T2,
        BSPointType::T3A,
        BSPointType::T3B,
    ]);
    config.bs_point_config.b_conf.target_types = target_types;
    config.bs_point_config.s_conf.target_types = target_types;
    config.bs_point_config.set_divergence_rate(f64::INFINITY);
    config.bs_point_config.set_bsp2_follow_1(true);
    config.bs_point_config.set_bsp3_follow_1(false);
    config.bs_point_config.set_strict_bsp3(false);
    config.bs_point_config.set_bsp3_peak(false);
    config.bs_point_config.set_bsp2s_follow_2(false);
    config.bs_point_config.set_max_bs2_rate(0.9999);
    config.bs_point_config.set_macd_algo(MACDAlgo::Peak);
    config.bs_point_config.set_bs1_peak(false);
    config.bs_point_config.b_conf.bsp1_only_multibi_zs = false;
    config.bs_point_config.s_conf.bsp1_only_multibi_zs = false;
    config.bs_point_config.set_min_zs_cnt(0);

    config
}

fn run_chan_analyze(
    symbol: String,
    freq: CFreq,
    db_level: &str,
    resp_level: &str,
    rows: Vec<DbKlineRow>,
) -> Result<ApiResponse> {
    anyhow::ensure!(
        !rows.is_empty(),
        "no kline data found in DB for code={symbol}, level={db_level}"
    );

    let mut engine = ChanEngine::new(build_chan_config());
    let mut raw = Vec::with_capacity(rows.len());

    for (idx, row) in rows.into_iter().enumerate() {
        raw.push(RawKline {
            idx,
            time: time_string(row.dt.timestamp_millis()),
            open: row.open,
            high: row.high,
            low: row.low,
            close: row.close,
            volume: row.volume,
        });
        engine.push_bar(
            freq,
            &BarData::new(row.dt, row.open, row.high, row.low, row.close, row.volume),
        )?;
    }

    let ctx = engine.context();
    let bis: Vec<_> = ctx
        .core
        .bis
        .iter()
        .map(|bi| {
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
        })
        .collect();

    let export_zs = |items: &[CZS<CBi>]| {
        items
            .iter()
            .enumerate()
            .map(|(idx, item)| ZsItem {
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
            })
            .collect::<Vec<_>>()
    };
    let zs = export_zs(&ctx.core.bzs);

    let mut raw_bsps = engine.get_bsp_list();
    let seg_bsp_offset = raw_bsps.len();
    // raw_bsps.extend(engine.get_seg_bsp_list());
    let bsps: Vec<_> = raw_bsps
        .iter()
        .enumerate()
        .map(|(idx, bsp)| {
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
                is_sure: (!is_segment)
                    .then(|| ctx.core.bis.get(bsp.element).map(|bi| bi.is_sure))
                    .flatten(),
            }
        })
        .collect();

    let macd_list: Vec<_> = ctx
        .klus
        .iter()
        .filter_map(|klu| {
            klu.metrics.macd.as_ref().map(|m| MacdItem {
                time: time_string(klu.time),
                dif: m.dif,
                dea: m.dea,
                macd: m.macd,
            })
        })
        .collect();

    Ok(ApiResponse {
        code: 0,
        message: "ok".to_string(),
        data: AnalyzeData {
            symbol: symbol.clone(),
            market: "US".to_string(),
            level: resp_level.to_string(),
            cache_file: format!("kline://{symbol}/{db_level}"),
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
            macd_list,
        },
    })
}

async fn analyze(state: &AppState, req: AnalyzeRequest) -> Result<ApiResponse> {
    let symbol = normalize_code(&req.code);
    anyhow::ensure!(!symbol.is_empty(), "code must not be empty");
    let (freq, db_level, resp_level) = parse_level(&req.level)?;

    let rows = fetch_klines_from_db(&state.database_url, &symbol, db_level).await?;
    tokio::task::spawn_blocking(move || {
        run_chan_analyze(symbol, freq, db_level, resp_level, rows)
    })
    .await
    .context("chan analyze task panicked")?
}

async fn analyze_handler(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<AnalyzeRequest>,
) -> Result<Json<ApiResponse>, (StatusCode, Json<serde_json::Value>)> {
    analyze(&state, payload)
        .await
        .map(Json)
        .map_err(|error| {
            (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({
                    "code": 400,
                    "message": error.to_string(),
                    "data": null
                })),
            )
        })
}

#[tokio::main]
async fn main() -> Result<()> {
    let database_url = load_database_url()?;
    let state = Arc::new(AppState { database_url });
    let app = Router::new()
        .route("/api/chan/analyze", post(analyze_handler))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", PORT)).await?;
    println!("analyze API (DB mode) listening on http://127.0.0.1:{PORT}");
    axum::serve(listener, app).await?;
    Ok(())
}
