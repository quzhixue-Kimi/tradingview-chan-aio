use anyhow::{Context, Result};
use axum::{Json, Router, extract::State, http::StatusCode, routing::post};
use chan_core::{
    BarData, ChanEngine,
    common::CFreq,
    domain::{CBi, CZS, Element},
    analyze_config,
};
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone, Timelike, Utc};
use reqwest::Client as HttpClient;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, path::Path, sync::Arc};
use tokio_postgres::{types::{ToSql, Type}, Client, NoTls};
use tokio_postgres_rustls::MakeRustlsConnect;

const PORT: u16 = 8002;
const CACHE_ENDPOINT: &str = "analyze";
const DEFAULT_ENV_FILE: &str = "/etc/default/chan-api.env";
const REAGG_WINDOW_DAYS: i64 = 5;

#[derive(Deserialize)]
struct YahooChartResponse {
    chart: YahooChartResult,
}

#[derive(Deserialize)]
struct YahooChartResult {
    result: Option<Vec<YahooChartData>>,
    error: Option<Value>,
}

#[derive(Deserialize)]
struct YahooChartData {
    timestamp: Option<Vec<i64>>,
    indicators: YahooIndicators,
}

#[derive(Deserialize)]
struct YahooIndicators {
    quote: Vec<YahooQuote>,
}

#[derive(Deserialize)]
struct YahooQuote {
    open: Vec<Option<f64>>,
    high: Vec<Option<f64>>,
    low: Vec<Option<f64>>,
    close: Vec<Option<f64>>,
    volume: Vec<Option<i64>>,
}

#[derive(Clone)]
struct KlineUpsert {
    time: NaiveDateTime,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
    volume: i64,
}

#[derive(Clone)]
struct AppState {
    database_url: String,
    db_client: Arc<tokio::sync::RwLock<Option<Arc<Client>>>>,
}

fn format_pg_error(err: &tokio_postgres::Error) -> String {
    if let Some(db_err) = err.as_db_error() {
        let mut msg = format!(
            "pg {} [{}]: {}",
            db_err.severity(),
            db_err.code().code(),
            db_err.message()
        );
        if let Some(detail) = db_err.detail() {
            msg.push_str(&format!(" | detail: {detail}"));
        }
        if let Some(hint) = db_err.hint() {
            msg.push_str(&format!(" | hint: {hint}"));
        }
        if let Some(where_) = db_err.where_() {
            msg.push_str(&format!(" | where: {where_}"));
        }
        msg
    } else {
        format!("{err:?}")
    }
}

fn format_anyhow_error(err: &anyhow::Error) -> String {
    let mut base = format!("{err:#}");
    for cause in err.chain() {
        if let Some(pg_err) = cause.downcast_ref::<tokio_postgres::Error>() {
            let detail = format_pg_error(pg_err);
            if !base.contains(&detail) {
                base.push_str(&format!(" ({detail})"));
            }
        }
    }
    base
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
        "1m" => ("1m", "1M"),
        "3m" => ("3m", "3M"),
        "5m" => ("5m", "5M"),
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

/// 把 kline 时间戳格式化成 **美东墙钟** 字符串（如 "2026/12/08 09:30"）。
///
/// 注意：DB 里 kline."time" 存的是 naive 的美东墙钟时间，`query_kline_rows`
/// 用 `naive_dt.and_utc()` 把它当成 UTC 继续传递，因此这里绝不能再做时区转换，
/// 否则会额外减去 4/5 小时。前端 `parseTimeToUnixSec` / `parseTimeToUnixMs`
/// 会负责把美东墙钟时间换算成真正的 UTC 时间戳。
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

fn yahoo_interval_period(level: &str) -> Result<(&'static str, &'static str, i64)> {
    Ok(match level {
        "1d" => ("1d", "20y", 5),
        "1h" => ("60m", "730d", 5),
        "5m" => ("5m", "60d", 3),
        "30m" => ("30m", "60d", 3),
        "15m" => ("15m", "60d", 3),
        "1m" => anyhow::bail!("1m is fetched through the chunked Yahoo endpoint"),
        "3m" => anyhow::bail!("3m is provided by offline resampling, not Yahoo"),
        _ => anyhow::bail!("{level} is a derived interval, not a Yahoo source interval"),
    })
}

fn market_naive_datetime(timestamp: i64) -> Result<NaiveDateTime> {
    // kline_store stores US exchange wall time without a timezone. Yahoo timestamps are UTC;
    // convert to New York time first, preserving DST, before dropping the timezone.
    let utc = DateTime::<Utc>::from_timestamp(timestamp, 0)
        .context("invalid Yahoo Finance timestamp")?;
    Ok(utc.with_timezone(&chrono_tz::America::New_York).naive_local())
}

async fn fetch_yahoo_klines(
    http: &HttpClient,
    code: &str,
    level: &str,
    start: Option<NaiveDateTime>,
) -> Result<Vec<KlineUpsert>> {
    let (interval, period, _) = yahoo_interval_period(level)?;
    let period1 = match start {
        Some(dt) => {
            let local = chrono_tz::America::New_York
                .from_local_datetime(&dt)
                .earliest()
                .context("cannot convert database timestamp to New York time")?;
            local.with_timezone(&Utc).timestamp()
        }
        None => 0,
    };
    let period2 = Utc::now().timestamp();
    let url = if start.is_some() {
        format!(
            "https://query1.finance.yahoo.com/v8/finance/chart/{code}?period1={period1}&period2={period2}&interval={interval}&events=history"
        )
    } else {
        format!(
            "https://query1.finance.yahoo.com/v8/finance/chart/{code}?range={period}&interval={interval}&events=history"
        )
    };
    let response = http
        .get(&url)
        .header("User-Agent", "Mozilla/5.0 chan-core analyze-api")
        .send()
        .await
        .with_context(|| format!("Yahoo Finance request failed: {code} {level}"))?
        ;
    let status = response.status();
    let response_text = response
        .text()
        .await
        .with_context(|| format!("failed reading Yahoo Finance response: {code} {level}"))?;
    anyhow::ensure!(
        status.is_success(),
        "Yahoo Finance returned HTTP {status} for {code} {level}: {response_text}"
    );
    let response: YahooChartResponse = serde_json::from_str(&response_text)
        .with_context(|| format!("invalid Yahoo Finance response: {code} {level}"))?;

    if let Some(error) = response.chart.error {
        anyhow::bail!("Yahoo Finance API error for {code} {level}: {error}");
    }
    let chart = response
        .chart
        .result
        .and_then(|mut entries| (!entries.is_empty()).then(|| entries.remove(0)))
        .with_context(|| format!("Yahoo Finance returned no data for {code} {level}"))?;
    let timestamps = chart
        .timestamp
        .context("Yahoo Finance response is missing timestamps")?;
    let quote = chart
        .indicators
        .quote
        .into_iter()
        .next()
        .context("Yahoo Finance response is missing quote data")?;

    let mut rows = Vec::with_capacity(timestamps.len());
    for idx in 0..timestamps.len() {
        let (Some(open), Some(high), Some(low), Some(close)) = (
            quote.open.get(idx).copied().flatten(),
            quote.high.get(idx).copied().flatten(),
            quote.low.get(idx).copied().flatten(),
            quote.close.get(idx).copied().flatten(),
        ) else {
            continue;
        };
        let mut time = market_naive_datetime(timestamps[idx])?;

        if level == "1d" {
            // Match Python's daily natural key instead of keeping Yahoo's
            // market-open timestamp as a distinct row for the same day.
            time = time
                .date()
                .and_hms_opt(0, 0, 0)
                .context("invalid daily timestamp")?;
        }

        // Yahoo intraday timestamps are bar starts, while kline stores bar ends.
        if matches!(level, "15m" | "30m" | "1h") {
            let (hour, minute) = (time.hour(), time.minute());
            let aligned = (level == "1h" && matches!(minute, 30))
                || (level == "30m" && matches!(minute, 0 | 30))
                || (level == "15m" && minute % 15 == 0);
            let after_session = hour > 15
                || (hour == 15
                    && minute
                        > if level == "15m" { 45 } else { 30 });
            if !aligned || hour < 9 || (hour == 9 && minute < 30) || after_session {
                continue;
            }
            // Python's _apply_intraday_bar_end_time maps each accepted Yahoo timestamp
            // to the identical HH:MM bar-end value; it does not add the interval.
        }

        rows.push(KlineUpsert {
            time,
            open,
            high,
            low,
            close,
            volume: quote.volume.get(idx).copied().flatten().unwrap_or(0),
        });
    }
    rows.sort_by_key(|row| row.time);
    anyhow::ensure!(!rows.is_empty(), "Yahoo Finance returned no usable bars for {code} {level}");
    Ok(rows)
}

async fn latest_kline_time(client: &Client, code: &str, level: &str) -> Result<Option<NaiveDateTime>> {
    let rows = client
        .query_typed(
            "SELECT MAX(\"time\") FROM kline WHERE code = $1 AND level = $2",
            &[
                (&code as &(dyn ToSql + Sync), Type::TEXT),
                (&level as &(dyn ToSql + Sync), Type::TEXT),
            ],
        )
        .await?;
    Ok(rows
        .into_iter()
        .next()
        .and_then(|r| r.get::<_, Option<NaiveDateTime>>(0)))
}

async fn upsert_klines(client: &Client, code: &str, level: &str, rows: &[KlineUpsert]) -> Result<u64> {
    if rows.is_empty() {
        return Ok(0);
    }

    // Deduplicate by timestamp (keeping the last row for each time) so PostgreSQL
    // ON CONFLICT DO UPDATE does not fail with "cannot affect row a second time".
    let mut deduped = std::collections::BTreeMap::new();
    for row in rows {
        deduped.insert(row.time, row);
    }

    let mut times = Vec::with_capacity(deduped.len());
    let mut opens = Vec::with_capacity(deduped.len());
    let mut highs = Vec::with_capacity(deduped.len());
    let mut lows = Vec::with_capacity(deduped.len());
    let mut closes = Vec::with_capacity(deduped.len());
    let mut volumes = Vec::with_capacity(deduped.len());

    for row in deduped.values() {
        times.push(row.time);
        opens.push(row.open);
        highs.push(row.high);
        lows.push(row.low);
        closes.push(row.close);
        volumes.push(row.volume);
    }

    const SQL: &str = r#"
        INSERT INTO kline (code, level, "time", open, high, low, close, volume)
        SELECT
            $1,
            $2,
            u.t,
            u.o::numeric,
            u.h::numeric,
            u.l::numeric,
            u.c::numeric,
            u.v
        FROM UNNEST(
            $3::timestamp[],
            $4::double precision[],
            $5::double precision[],
            $6::double precision[],
            $7::double precision[],
            $8::bigint[]
        ) AS u(t, o, h, l, c, v)
        ON CONFLICT (code, level, "time") DO UPDATE SET
            open = EXCLUDED.open, high = EXCLUDED.high, low = EXCLUDED.low,
            close = EXCLUDED.close, volume = EXCLUDED.volume, updated_at = now()
        RETURNING 1
        "#;

    let times_s = times.as_slice();
    let opens_s = opens.as_slice();
    let highs_s = highs.as_slice();
    let lows_s = lows.as_slice();
    let closes_s = closes.as_slice();
    let volumes_s = volumes.as_slice();
    // query_typed 使用匿名语句，避免连接池(PgBouncer 事务模式)下的 prepared statement 冲突；
    // RETURNING 1 让返回行数等于受影响行数。
    let affected_rows = client
        .query_typed(
            SQL,
            &[
                (&code as &(dyn ToSql + Sync), Type::TEXT),
                (&level as &(dyn ToSql + Sync), Type::TEXT),
                (&times_s as &(dyn ToSql + Sync), Type::TIMESTAMP_ARRAY),
                (&opens_s as &(dyn ToSql + Sync), Type::FLOAT8_ARRAY),
                (&highs_s as &(dyn ToSql + Sync), Type::FLOAT8_ARRAY),
                (&lows_s as &(dyn ToSql + Sync), Type::FLOAT8_ARRAY),
                (&closes_s as &(dyn ToSql + Sync), Type::FLOAT8_ARRAY),
                (&volumes_s as &(dyn ToSql + Sync), Type::INT8_ARRAY),
            ],
        )
        .await
        .with_context(|| format!("failed upserting klines for code={code} level={level}"))?;

    Ok(affected_rows.len() as u64)
}

async fn update_yahoo_level(
    http: &HttpClient,
    client: &Client,
    code: &str,
    level: &str,
) -> Result<()> {
    let (_, _, backfill_days) = yahoo_interval_period(level)?;
    let latest = latest_kline_time(client, code, level).await?;
    let start = latest.map(|latest| {
        let backfill_date = latest.date() - chrono::Duration::days(backfill_days);
        backfill_date.and_hms_opt(0, 0, 0).expect("midnight is valid")
    });
    let rows = fetch_yahoo_klines(http, code, level, start).await?;
    let upserted = upsert_klines(client, code, level, &rows).await?;
    println!("[UPDATE] code={code} level={level} fetched={} upserted={upserted}", rows.len());
    Ok(())
}

/// Pull recent Yahoo 1m bars in bounded chunks and store them as level=1m.
/// Yahoo's 1m history is limited to roughly 30 days and each request to about 7 days.
async fn update_yahoo_level_1m(http: &HttpClient, client: &Client, code: &str) -> Result<()> {
    let now_et = Utc::now()
        .with_timezone(&chrono_tz::America::New_York)
        .naive_local();
    let window_start = (now_et.date() - chrono::Duration::days(YAHOO_1M_MAX_DAYS))
        .and_hms_opt(0, 0, 0)
        .context("invalid 1m window start")?;
    let latest = latest_kline_time(client, code, "1m").await?;
    let start = latest
        .map(|latest| {
            let backfill_date = latest.date() - chrono::Duration::days(5);
            backfill_date.and_hms_opt(0, 0, 0).expect("midnight is valid")
        })
        .unwrap_or(window_start)
        .max(window_start);

    if start >= now_et {
        return Ok(());
    }

    let mut one_minute: std::collections::BTreeMap<NaiveDateTime, KlineUpsert> =
        std::collections::BTreeMap::new();
    let mut cursor = start;
    while cursor < now_et {
        let end = (cursor + chrono::Duration::days(YAHOO_1M_CHUNK_DAYS)).min(now_et);
        match fetch_yahoo_1m_chunk(http, code, cursor, end).await {
            Ok(rows) => {
                for row in rows {
                    one_minute.insert(row.time, row);
                }
            }
            Err(error) => {
                eprintln!("[UPDATE] 1m chunk {code} {cursor}..{end} failed: {error:#}");
            }
        }
        cursor = end;
    }
    anyhow::ensure!(!one_minute.is_empty(), "Yahoo Finance returned no usable 1m bars for {code}");

    let rows: Vec<KlineUpsert> = one_minute.into_values().collect();
    let upserted = upsert_klines(client, code, "1m", &rows).await?;
    println!("[UPDATE] code={code} level=1m fetched={} upserted={upserted}", rows.len());
    Ok(())
}

// ---------------------------------------------------------------------------
// 3m：Yahoo 1m -> 本地重采样
// ---------------------------------------------------------------------------

/// Yahoo 1m 只保留最近约 30 天，单次请求最多约 7~8 天；
/// 与 Python `fetch_kline_csv.fetch_1m_from_yfinance` 的分段策略保持一致。
const YAHOO_1M_MAX_DAYS: i64 = 29;
const YAHOO_1M_CHUNK_DAYS: i64 = 7;
/// 每次刷新 3m 时向前多取几天，顺带修正库里可能残留的错误尾部 bar。
const THREE_MIN_BACKFILL_DAYS: i64 = 5;

/// 请求一段（<= 7 天）Yahoo 1m 数据，并把时间转换成美东墙钟。
async fn fetch_yahoo_1m_chunk(
    http: &HttpClient,
    code: &str,
    start: NaiveDateTime,
    end: NaiveDateTime,
) -> Result<Vec<KlineUpsert>> {
    let period1 = chrono_tz::America::New_York
        .from_local_datetime(&start)
        .earliest()
        .context("cannot convert 1m start to New York time")?
        .with_timezone(&Utc)
        .timestamp();
    let period2 = chrono_tz::America::New_York
        .from_local_datetime(&end)
        .earliest()
        .context("cannot convert 1m end to New York time")?
        .with_timezone(&Utc)
        .timestamp();
    let url = format!(
        "https://query1.finance.yahoo.com/v8/finance/chart/{code}?period1={period1}&period2={period2}&interval=1m&events=history"
    );
    let response = http
        .get(&url)
        .header("User-Agent", "Mozilla/5.0 chan-core analyze-api")
        .send()
        .await
        .with_context(|| format!("Yahoo Finance 1m request failed: {code}"))?;
    let status = response.status();
    let response_text = response
        .text()
        .await
        .with_context(|| format!("failed reading Yahoo Finance 1m response: {code}"))?;
    anyhow::ensure!(
        status.is_success(),
        "Yahoo Finance returned HTTP {status} for {code} 1m: {response_text}"
    );
    let parsed: YahooChartResponse = serde_json::from_str(&response_text)
        .with_context(|| format!("invalid Yahoo Finance 1m response: {code}"))?;
    if let Some(error) = parsed.chart.error {
        anyhow::bail!("Yahoo Finance 1m API error for {code}: {error}");
    }
    let chart = parsed
        .chart
        .result
        .and_then(|mut entries| (!entries.is_empty()).then(|| entries.remove(0)))
        .with_context(|| format!("Yahoo Finance returned no 1m data for {code}"))?;
    let Some(timestamps) = chart.timestamp else {
        return Ok(Vec::new());
    };
    let quote = chart
        .indicators
        .quote
        .into_iter()
        .next()
        .context("Yahoo Finance 1m response is missing quote data")?;

    let mut rows = Vec::with_capacity(timestamps.len());
    for idx in 0..timestamps.len() {
        let (Some(open), Some(high), Some(low), Some(close)) = (
            quote.open.get(idx).copied().flatten(),
            quote.high.get(idx).copied().flatten(),
            quote.low.get(idx).copied().flatten(),
            quote.close.get(idx).copied().flatten(),
        ) else {
            continue;
        };
        rows.push(KlineUpsert {
            time: market_naive_datetime(timestamps[idx])?,
            open,
            high,
            low,
            close,
            volume: quote.volume.get(idx).copied().flatten().unwrap_or(0),
        });
    }
    Ok(rows)
}

/// 1 分钟 bar 重采样成 3 分钟 bar。
///
/// 与 Python 的 `resample_ohlcv(..., "3min")` 对齐：以当天 00:00 为锚点、
/// 左闭左开、标签取左端（bar 开始时间）。额外做两件事：
/// - 只保留美股常规时段 09:30（含）– 16:00（不含），与实时聚合一致；
/// - 丢弃尚未收盘的最后一个 3m 桶，避免把半截 bar 固化进离线数据。
fn resample_1m_to_3m(bars: &[KlineUpsert], now_et: NaiveDateTime) -> Vec<KlineUpsert> {
    let mut buckets: std::collections::BTreeMap<NaiveDateTime, KlineUpsert> =
        std::collections::BTreeMap::new();
    for bar in bars {
        let minutes = i64::from(bar.time.hour()) * 60 + i64::from(bar.time.minute());
        // 09:30 正好落在 3 分钟边界上（570 % 3 == 0）。
        if !(9 * 60 + 30..16 * 60).contains(&minutes) {
            continue;
        }
        let bucket_minutes = minutes - minutes.rem_euclid(3);
        let bucket_start = bar
            .time
            .date()
            .and_hms_opt(0, 0, 0)
            .expect("midnight is valid")
            + chrono::Duration::minutes(bucket_minutes);
        if bucket_start + chrono::Duration::minutes(3) > now_et {
            continue;
        }
        buckets
            .entry(bucket_start)
            .and_modify(|aggregated| {
                aggregated.high = aggregated.high.max(bar.high);
                aggregated.low = aggregated.low.min(bar.low);
                aggregated.close = bar.close;
                aggregated.volume = aggregated.volume.saturating_add(bar.volume);
            })
            .or_insert(KlineUpsert {
                time: bucket_start,
                open: bar.open,
                high: bar.high,
                low: bar.low,
                close: bar.close,
                volume: bar.volume,
            });
    }
    buckets.into_values().collect()
}

/// 拉取最近约 29 天的 1m 数据，重采样为 3m 并 UPSERT 到 kline（level='3m'）。
///
/// 库里已有 3m 数据时从 `latest - THREE_MIN_BACKFILL_DAYS` 开始增量刷新；
/// 没有数据或数据太旧时退回 Yahoo 1m 的最长窗口（约 29 天）。
async fn update_yahoo_level_3m(http: &HttpClient, client: &Client, code: &str) -> Result<()> {
    let now_et = Utc::now()
        .with_timezone(&chrono_tz::America::New_York)
        .naive_local();
    let window_start = (now_et.date() - chrono::Duration::days(YAHOO_1M_MAX_DAYS))
        .and_hms_opt(0, 0, 0)
        .expect("midnight is valid");
    let start = match latest_kline_time(client, code, "3m").await? {
        Some(latest) => {
            let backfill = (latest.date() - chrono::Duration::days(THREE_MIN_BACKFILL_DAYS))
                .and_hms_opt(0, 0, 0)
                .expect("midnight is valid");
            backfill.max(window_start)
        }
        None => window_start,
    };
    if start >= now_et {
        return Ok(());
    }

    // 分段请求 1m；单段失败只跳过该段（与 Python 行为一致）。
    // 用 BTreeMap 按时间去重，避免分段边界重复的 1m bar 把 volume 加两次。
    let mut one_minute: std::collections::BTreeMap<NaiveDateTime, KlineUpsert> =
        std::collections::BTreeMap::new();
    let mut cursor = start;
    while cursor < now_et {
        let end = (cursor + chrono::Duration::days(YAHOO_1M_CHUNK_DAYS)).min(now_et);
        match fetch_yahoo_1m_chunk(http, code, cursor, end).await {
            Ok(rows) => {
                for row in rows {
                    one_minute.insert(row.time, row);
                }
            }
            Err(error) => {
                eprintln!("[UPDATE] 1m chunk {code} {cursor}..{end} failed: {error:#}");
            }
        }
        cursor = end;
    }
    anyhow::ensure!(
        !one_minute.is_empty(),
        "Yahoo Finance returned no usable 1m bars for {code}"
    );

    let one_minute: Vec<KlineUpsert> = one_minute.into_values().collect();
    let three_minute = resample_1m_to_3m(&one_minute, now_et);
    anyhow::ensure!(!three_minute.is_empty(), "no closed 3m bars resampled for {code}");

    let upserted = upsert_klines(client, code, "3m", &three_minute).await?;

    // 盘中刷新时清理当前正在形成的 3m 桶：它可能被 Python 侧盘中导入写过，
    // 但这里不会重新生成（未收盘），留在库里会被当成完整 bar 参与计算。
    let now_minutes = i64::from(now_et.hour()) * 60 + i64::from(now_et.minute());
    if (9 * 60 + 30..16 * 60).contains(&now_minutes) {
        let current_bucket = now_et
            .date()
            .and_hms_opt(0, 0, 0)
            .expect("midnight is valid")
            + chrono::Duration::minutes(now_minutes - now_minutes.rem_euclid(3));
        client
            .query_typed(
                "DELETE FROM kline WHERE code = $1 AND level = '3m' AND \"time\" = $2",
                &[
                    (&code as &(dyn ToSql + Sync), Type::TEXT),
                    (&current_bucket as &(dyn ToSql + Sync), Type::TIMESTAMP),
                ],
            )
            .await?;
    }

    println!(
        "[UPDATE] code={code} level=3m source=1m fetched={} resampled={} upserted={upserted}",
        one_minute.len(),
        three_minute.len()
    );
    Ok(())
}

async fn read_1h_rows(client: &Client, code: &str) -> Result<Vec<KlineUpsert>> {
    let rows = client
        .query_typed(
            r#"SELECT "time", open::double precision, high::double precision,
                      low::double precision, close::double precision, volume
               FROM kline WHERE code = $1 AND level = '1h' ORDER BY "time" ASC"#,
            &[(&code as &(dyn ToSql + Sync), Type::TEXT)],
        )
        .await?;
    rows.into_iter().map(|row| Ok(KlineUpsert {
        time: row.get(0),
        open: row.get(1),
        high: row.get(2),
        low: row.get(3),
        close: row.get(4),
        volume: row.get(5),
    }))
    .collect()
}

fn aggregate_us_bars(hourly: &[KlineUpsert], target: &str) -> Result<Vec<KlineUpsert>> {
    let bucket_map: &[(&str, usize)] = match target {
        "2h" => &[("09:30", 0), ("10:30", 0), ("11:30", 1), ("12:30", 1), ("13:30", 2), ("14:30", 2), ("15:30", 3)],
        "4h" => &[("09:30", 0), ("10:30", 0), ("11:30", 0), ("12:30", 0), ("13:30", 1), ("14:30", 1), ("15:30", 1)],
        _ => anyhow::bail!("unsupported derived level {target}"),
    };
    let mut grouped: std::collections::BTreeMap<(NaiveDate, usize), Vec<&KlineUpsert>> = std::collections::BTreeMap::new();
    for row in hourly {
        let time_key = row.time.format("%H:%M").to_string();
        if let Some((_, bucket)) = bucket_map.iter().find(|(time, _)| *time == time_key) {
            grouped.entry((row.time.date(), *bucket)).or_default().push(row);
        }
    }
    let mut result = Vec::with_capacity(grouped.len());
    for ((date, bucket), bars) in grouped {
        if bars.is_empty() { continue; }
        let _start = bars[0].time;
        let end_minutes = match target {
            "2h" => match bucket { 0 => 9 * 60 + 30, 1 => 11 * 60 + 30, 2 => 13 * 60 + 30, _ => 15 * 60 + 30 },
            _ => if bucket == 0 { 9 * 60 + 30 } else { 13 * 60 + 30 },
        };
        let time = date.and_hms_opt(end_minutes / 60, end_minutes % 60, 0).context("invalid aggregate timestamp")?;
        result.push(KlineUpsert {
            time,
            open: bars[0].open,
            high: bars.iter().map(|bar| bar.high).fold(f64::NEG_INFINITY, f64::max),
            low: bars.iter().map(|bar| bar.low).fold(f64::INFINITY, f64::min),
            close: bars[bars.len() - 1].close,
            volume: bars.iter().map(|bar| bar.volume).sum(),
        });
    }
    Ok(result)
}

async fn reaggregate_level(client: &Client, code: &str, level: &str) -> Result<()> {
    anyhow::ensure!(level == "2h" || level == "4h", "unsupported derived level {level}");
    let hourly = read_1h_rows(client, code).await?;
    anyhow::ensure!(!hourly.is_empty(), "no 1h data available to aggregate {code} 2h/4h");
    let cutoff = Local::now().naive_local() - chrono::Duration::days(REAGG_WINDOW_DAYS);
    let latest = latest_kline_time(client, code, level).await?;
    let recompute_from = if latest.is_some() {
        Some(cutoff.date().and_hms_opt(0, 0, 0).context("invalid reaggregation cutoff")?)
    } else {
        None
    };
    if let Some(from) = recompute_from {
        client.query_typed(
            "DELETE FROM kline WHERE code = $1 AND level = $2 AND \"time\" >= $3",
            &[
                (&code as &(dyn ToSql + Sync), Type::TEXT),
                (&level as &(dyn ToSql + Sync), Type::TEXT),
                (&from as &(dyn ToSql + Sync), Type::TIMESTAMP),
            ],
        ).await?;
    }
    let mut aggregates = aggregate_us_bars(&hourly, level)?;
    if let Some(from) = recompute_from {
        aggregates.retain(|bar| bar.time >= from);
    }
    let count = upsert_klines(client, code, level, &aggregates).await?;
    println!("[REAGG] code={code} level={level} upserted={count}");
    Ok(())
}

async fn refresh_requested_level(
    http: &HttpClient,
    client: &Client,
    code: &str,
    level: &str,
) -> Result<()> {
    match level {
        "3m" => {
            // Yahoo 不直接提供 3m：用 1m 数据本地重采样后写入 kline，
            // 与 Python 离线流水线（fetch_kline_csv + import_kline_standalone）一致。
            // 刷新失败时退回“库里有历史数据就继续用”的语义，避免临时网络故障
            // 让 /api/chan/analyze 直接失败。
            if let Err(error) = update_yahoo_level_3m(http, client, code).await {
                eprintln!("[UPDATE] 3m refresh failed for {code}: {error:#}");
            }
            let exists = client
                .query_typed(
                    "SELECT 1 FROM kline WHERE code = $1 AND level = $2 LIMIT 1",
                    &[
                        (&code as &(dyn ToSql + Sync), Type::TEXT),
                        (&level as &(dyn ToSql + Sync), Type::TEXT),
                    ],
                )
                .await?;
            anyhow::ensure!(!exists.is_empty(), "no offline 3m kline data found for {code}");
        }
        "1m" => {
            update_yahoo_level_1m(http, client, code)
                .await
                .with_context(|| format!("failed refreshing requested kline {code} 1m"))?;
        }
        "5m" | "15m" | "30m" | "1h" | "1d" => {
            update_yahoo_level(http, client, code, level)
                .await
                .with_context(|| format!("failed refreshing requested kline {code} {level}"))?;
        }
        "2h" | "4h" => {
            // Derived levels depend only on 1h bars. Refresh them if present;
            // if the table has no 1h data yet, download the available Yahoo history first.
            if latest_kline_time(client, code, "1h").await?.is_none() {
                update_yahoo_level(http, client, code, "1h")
                    .await
                    .with_context(|| format!("failed bootstrapping 1h source data for {code}"))?;
            }
            reaggregate_level(client, code, level).await?;
        }
        _ => anyhow::bail!("unsupported refresh level: {level}"),
    }
    Ok(())
}

async fn connect_db(database_url: &str) -> Result<Client> {
    let config = database_url.parse::<tokio_postgres::Config>()?;
    let client = if should_use_tls(database_url) {
        let tls = build_rustls_connector();
        let (client, connection) = config
            .connect(tls)
            .await
            .context("failed to connect to PostgreSQL")?;
        tokio::spawn(async move {
            if let Err(err) = connection.await {
                eprintln!("postgres connection error: {err}");
            }
        });
        client
    } else {
        let (client, connection) = config
            .connect(tokio_postgres::NoTls)
            .await
            .context("failed to connect to PostgreSQL")?;
        tokio::spawn(async move {
            if let Err(err) = connection.await {
                eprintln!("postgres connection error: {err}");
            }
        });
        client
    };
    Ok(client)
}

async fn get_db_client(state: &AppState) -> Result<Arc<Client>> {
    {
        let guard = state.db_client.read().await;
        if let Some(client) = guard.as_ref() {
            if !client.is_closed() {
                return Ok(Arc::clone(client));
            }
        }
    }

    let mut guard = state.db_client.write().await;
    if let Some(client) = guard.as_ref() {
        if !client.is_closed() {
            return Ok(Arc::clone(client));
        }
    }

    let client = Arc::new(connect_db(&state.database_url).await?);
    *guard = Some(Arc::clone(&client));
    Ok(client)
}

async fn get_cached(
    client: &Client,
    code: &str,
    level: &str,
    endpoint: &str,
    today: NaiveDate,
) -> Option<Value> {
    const SQL: &str = r#"
        SELECT content::text
        FROM api_response_cache
        WHERE code = $1 AND level = $2 AND endpoint = $3 AND today = $4
        LIMIT 1
    "#;

    let result = client
        .query_typed(
            SQL,
            &[
                (&code as &(dyn ToSql + Sync), Type::TEXT),
                (&level as &(dyn ToSql + Sync), Type::TEXT),
                (&endpoint as &(dyn ToSql + Sync), Type::TEXT),
                (&today as &(dyn ToSql + Sync), Type::DATE),
            ],
        )
        .await
        .map(|rows| rows.into_iter().next());

    match result {
        Ok(Some(row)) => {
            let raw_json: String = row.get(0);
            match serde_json::from_str::<Value>(&raw_json) {
                Ok(val) => Some(val),
                Err(err) => {
                    eprintln!("Cache JSON parse error: {err}");
                    None
                }
            }
        }
        Ok(None) => None,
        Err(err) => {
            eprintln!(
                "Cache read error (code={code}, level={level}, today={today}): {}",
                format_pg_error(&err)
            );
            None
        }
    }
}

async fn delete_old_cache_for_code(client: &Client, code: &str, today: NaiveDate) {
    const SQL: &str = r#"
        DELETE FROM api_response_cache
        WHERE code = $1 AND today < $2
    "#;

    if let Err(err) = client
        .query_typed(
            SQL,
            &[
                (&code as &(dyn ToSql + Sync), Type::TEXT),
                (&today as &(dyn ToSql + Sync), Type::DATE),
            ],
        )
        .await
    {
        eprintln!(
            "Cache cleanup error (code={code}, today={today}): {}",
            format_pg_error(&err)
        );
    }
}

async fn set_cached(
    client: &Client,
    code: &str,
    level: &str,
    endpoint: &str,
    today: NaiveDate,
    content: &Value,
) {
    const SQL: &str = r#"
        INSERT INTO api_response_cache (code, level, endpoint, today, content)
        VALUES ($1, $2, $3, $4, $5::text::jsonb)
        ON CONFLICT (code, level, endpoint, today)
        DO UPDATE SET content = EXCLUDED.content, created_at = now()
    "#;

    let content_str = match serde_json::to_string(content) {
        Ok(s) => s,
        Err(err) => {
            eprintln!("Cache serialize error: {err}");
            return;
        }
    };

    println!("INSERT cache: code={code} level={level} endpoint={endpoint} today={today}");
    if let Err(err) = client
        .query_typed(
            SQL,
            &[
                (&code as &(dyn ToSql + Sync), Type::TEXT),
                (&level as &(dyn ToSql + Sync), Type::TEXT),
                (&endpoint as &(dyn ToSql + Sync), Type::TEXT),
                (&today as &(dyn ToSql + Sync), Type::DATE),
                (&content_str as &(dyn ToSql + Sync), Type::TEXT),
            ],
        )
        .await
    {
        eprintln!(
            "Cache write error (code={code}, level={level}, today={today}): {}",
            format_pg_error(&err)
        );
    }
}

async fn query_kline_rows(
    client: &Client,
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
        .query_typed(
            SQL,
            &[
                (&symbol as &(dyn ToSql + Sync), Type::TEXT),
                (&db_level as &(dyn ToSql + Sync), Type::TEXT),
            ],
        )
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

    let mut engine = ChanEngine::new(analyze_config());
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

    let raw_bsps = engine.get_bsp_list();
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

async fn analyze(state: &AppState, req: AnalyzeRequest) -> Result<Value> {
    let symbol = normalize_code(&req.code);
    anyhow::ensure!(!symbol.is_empty(), "code must not be empty");
    let (freq, db_level, resp_level) = parse_level(&req.level)?;
    let today = Local::now().date_naive();

    let client = get_db_client(state).await?;

    // ---- 1. 查询当天 api_response_cache ----
    if let Some(cached) = get_cached(&client, &symbol, resp_level, CACHE_ENDPOINT, today).await {
        return Ok(cached);
    }

    // 清理该股票早于今天的旧缓存
    delete_old_cache_for_code(&client, &symbol, today).await;

    // ---- 2. 缓存未命中时，只刷新本次请求所需的周期数据 ----
    let http = HttpClient::builder()
        .timeout(std::time::Duration::from_secs(45))
        .build()
        .context("failed to initialize Yahoo Finance HTTP client")?;
    refresh_requested_level(&http, &client, &symbol, db_level).await?;

    // ---- 3. 从已更新的 kline 表读取请求周期并运行 chan-core 计算 ----
    let rows = query_kline_rows(&client, &symbol, db_level).await?;
    let symbol_for_calc = symbol.clone();
    let response = tokio::task::spawn_blocking(move || {
        run_chan_analyze(symbol_for_calc, freq, db_level, resp_level, rows)
    })
    .await
    .context("chan analyze task panicked")??;

    let response_json =
        serde_json::to_value(&response).context("failed to serialize analyze response")?;

    // ---- 4. 写入当天 api_response_cache ----
    set_cached(
        &client,
        &symbol,
        resp_level,
        CACHE_ENDPOINT,
        today,
        &response_json,
    )
    .await;

    Ok(response_json)
}

async fn analyze_handler(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<AnalyzeRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let code = payload.code.clone();
    let level = payload.level.clone();
    analyze(&state, payload)
        .await
        .map(Json)
        .map_err(|error| {
            let detail = format_anyhow_error(&error);
            eprintln!("Analyze error (code={code}, level={level}): {detail}");
            (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({
                    "code": 400,
                    "message": detail,
                    "data": null
                })),
            )
        })
}

#[tokio::main]
async fn main() -> Result<()> {
    let database_url = load_database_url()?;
    let state = Arc::new(AppState {
        database_url,
        db_client: Arc::new(tokio::sync::RwLock::new(None)),
    });
    let app = Router::new()
        .route("/api/chan/analyze", post(analyze_handler))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", PORT)).await?;
    println!("analyze API (DB mode) listening on http://127.0.0.1:{PORT}");
    axum::serve(listener, app).await?;
    Ok(())
}
