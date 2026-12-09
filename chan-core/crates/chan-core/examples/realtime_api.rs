//! 近似实时缠论 WebSocket 服务（TwelveData tick 驱动）。
//!
//! 数据流：
//!   TwelveData WS `/quotes/price`（tick price）
//!     -> 本地按 3 分钟窗口聚合成 OHLC（bar 标签 = 窗口开始时间，RTH 09:30–16:00 ET）
//!     -> 窗口收盘后 `ChanEngine::push_bar`
//!     -> 把笔 / 中枢 / 买卖点快照推给浏览器
//!
//! 引擎暖机：
//!   1. 调用离线 `/api/chan/analyze` 拿到全量 3m `raw_kline_list`，按顺序灌入引擎；
//!   2. 若离线数据落后于当前时间，再用 TwelveData REST 1min 补洞并本地重采样成 3m，
//!      保证图表已有 K 线与实时引擎在接缝处一致。
//!
//! 该服务与 `/api/chan/analyze` 共用同一份 `ChanConfig`（`chan_core::analyze_config`），
//! 因此同一批 K 线在离线和实时两条路径下的笔 / 中枢 / 买卖点完全一致。
//!
//! 实时服务支持串行订阅多个 symbol，以适配 TwelveData basic plan 限制（同时最多 1 个）：
//!   1. 连接建立后，先订阅第一个 desired symbol；
//!   2. 等到 `subscribe-status` success 后，再订阅队列中的下一个；
//!   3. 取消当前订阅后，如果队列非空，立即发下一个。

use anyhow::Context;
use axum::{
    extract::{
        Query, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    response::IntoResponse,
    routing::get,
    Router,
};
use chan_core::{
    analyze_config,
    common::CFreq,
    domain::Element,
    BarData, ChanEngine,
};
use chrono::{DateTime, LocalResult, NaiveDateTime, TimeZone, Timelike, Utc};
use chrono_tz::America::New_York;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    env,
    net::SocketAddr,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    net::TcpListener,
    sync::mpsc,
    time::MissedTickBehavior,
};
use tokio_postgres::{types::Type, Client, NoTls};
use tokio_tungstenite::{connect_async, tungstenite::Message as ClientMessage};
use tokio_tungstenite::WebSocketStream;

// ---------------------------------------------------------------------------
// 常量
// ---------------------------------------------------------------------------

/// 3 分钟窗口，单位毫秒。
const BAR_MS: i64 = 180_000;
/// 美股常规交易时段 09:30（含）– 16:00（不含），美东分钟数。
const RTH_OPEN_MINUTE: i64 = 9 * 60 + 30;
const RTH_CLOSE_MINUTE: i64 = 16 * 60;
/// 窗口收盘后额外等待的宽限时间：TwelveData tick 本身有几十秒延迟，
/// 留出足够时间让最后一批 tick 到达后再确认 bar。
const CLOSE_GRACE_MS: i64 = 90_000;
/// TwelveData 官方 WS 地址。
const TWELVEDATA_WS: &str = "wss://ws.twelvedata.com/v1/quotes/price";
/// TwelveData REST 基地址。
const TWELVEDATA_REST: &str = "https://api.twelvedata.com";

static NEXT_SUBSCRIBER_ID: AtomicU64 = AtomicU64::new(1);

// ---------------------------------------------------------------------------
// 对外协议
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct AppState {
    cmd_tx: mpsc::UnboundedSender<Cmd>,
}

#[derive(Deserialize)]
struct SubscribeQuery {
    symbol: String,
    #[serde(default = "default_resolution")]
    resolution: String,
}

fn default_resolution() -> String {
    "3".to_string()
}

/// 与离线 `/api/chan/analyze` 的 `data` 结构保持一致，
/// 前端可以直接复用同一套 `drawChanTheory` 绘制逻辑。
#[derive(Serialize)]
struct RealtimeResult {
    symbol: String,
    resolution: String,
    version: u64,
    summary: Summary,
    raw_kline_list: Vec<WireBar>,
    bi_list: Vec<BiOut>,
    zs_list: Vec<ZsOut>,
    bsp_list: Vec<BspOut>,
}

#[derive(Serialize)]
struct Summary {
    raw_kline_count: usize,
    bi_count: usize,
    zs_count: usize,
    bsp_count: usize,
}

#[derive(Serialize)]
struct WireBar {
    idx: usize,
    time: String,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
    volume: f64,
}

#[derive(Serialize)]
struct BiOut {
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
struct ZsOut {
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
struct BspOut {
    idx: usize,
    bi_idx: Option<usize>,
    klu_idx: Option<usize>,
    time: Option<String>,
    price: Option<f64>,
    is_buy: bool,
    types: Vec<String>,
    is_sure: Option<bool>,
}

// ---------------------------------------------------------------------------
// 内部数据结构
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct Bar {
    /// bar 开始时间（UTC 毫秒），同时也是窗口左端点。
    time_ms: i64,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
    volume: f64,
}

/// 正在形成的 3 分钟窗口。
#[derive(Debug, Clone, Copy)]
struct FormingWindow {
    start_ms: i64,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
}

impl FormingWindow {
    fn new(start_ms: i64, price: f64) -> Self {
        Self {
            start_ms,
            open: price,
            high: price,
            low: price,
            close: price,
        }
    }

    fn update(&mut self, price: f64) {
        self.high = self.high.max(price);
        self.low = self.low.min(price);
        self.close = price;
    }
}

enum Cmd {
    Subscribe {
        id: u64,
        symbol: String,
        sink: mpsc::UnboundedSender<String>,
    },
    Unsubscribe {
        id: u64,
    },
    Tick {
        symbol: String,
        price: f64,
        ts_ms: i64,
    },
}

enum SubCmd {
    Add(String),
    Remove(String),
}

struct Config {
    analyze_url: String,
    twelvedata_key: String,
    http: reqwest::Client,
    gapfill: bool,
    database_url: String,
}

/// 单个 symbol 的实时引擎状态。
struct SymbolState {
    symbol: String,
    engine: ChanEngine,
    freq: CFreq,
    /// 已确认的 bar（按时间升序），索引与引擎 `klu.idx` 一一对应。
    bars: Vec<Bar>,
    last_bar_time: Option<i64>,
    window: Option<FormingWindow>,
    version: u64,
    subscribers: BTreeMap<u64, mpsc::UnboundedSender<String>>,
}

impl SymbolState {
    fn new(symbol: String, bars: Vec<Bar>) -> anyhow::Result<Self> {
        let freq = CFreq::parse("3m")?;
        let mut engine = ChanEngine::new(analyze_config());
        for bar in &bars {
            let dt = DateTime::<Utc>::from_timestamp_millis(bar.time_ms)
                .with_context(|| format!("invalid bar timestamp: {}", bar.time_ms))?;
            engine.push_bar(
                freq,
                &BarData::new(dt, bar.open, bar.high, bar.low, bar.close, bar.volume),
            )?;
        }
        let last_bar_time = bars.last().map(|bar| bar.time_ms);
        Ok(Self {
            symbol,
            engine,
            freq,
            bars,
            last_bar_time,
            window: None,
            version: 1,
            subscribers: BTreeMap::new(),
        })
    }

    /// 处理一个 tick；返回 `true` 表示有一根 3m bar 已确认并写入引擎。
    fn on_tick(&mut self, price: f64, ts_ms: i64) -> bool {
        eprintln!(
            "[realtime] on_tick symbol={} price={} ts_ms={} last_bar_time={:?}",
            self.symbol, price, ts_ms, self.last_bar_time
        );
        
        if !price.is_finite() || price <= 0.0 {
            eprintln!("[realtime] on_tick rejected: invalid price");
            return false;
        }
        if !in_rth(ts_ms) {
            eprintln!("[realtime] on_tick rejected: not in RTH");
            return false;
        }

        let start_ms = ts_ms - ts_ms.rem_euclid(BAR_MS);
        eprintln!(
            "[realtime] on_tick: ts_ms={} BAR_MS={} rem={} start_ms={}",
            ts_ms, BAR_MS, ts_ms.rem_euclid(BAR_MS), start_ms
        );
        
        if let Some(last) = self.last_bar_time {
            if start_ms <= last {
                eprintln!(
                    "[realtime] on_tick rejected: already confirmed start_ms={} last={}",
                    start_ms, last
                );
                // 已经确认过的窗口，忽略迟到 tick。
                return false;
            }
        }

        if self.window.is_none() {
            eprintln!("[realtime] on_tick: new window start_ms={}", start_ms);
            self.window = Some(FormingWindow::new(start_ms, price));
            return false;
        }

        let window = self
            .window
            .as_mut()
            .expect("window was initialized above");
        if window.start_ms == start_ms {
            eprintln!("[realtime] on_tick: update window start_ms={}", start_ms);
            window.update(price);
            return false;
        }
        if start_ms < window.start_ms {
            eprintln!(
                "[realtime] on_tick rejected: out of order start_ms={} window_start={}",
                start_ms, window.start_ms
            );
            // 乱序 tick（时间早于当前窗口），忽略。
            return false;
        }

        eprintln!(
            "[realtime] on_tick: closing window start_ms={} -> new_window_start_ms={}",
            window.start_ms, start_ms
        );
        let closed = std::mem::replace(window, FormingWindow::new(start_ms, price));
        self.commit(closed)
    }

    /// 若当前窗口已经超过宽限期仍未收到下一窗口的 tick，则按最后价格收盘。
    fn flush_stale(&mut self, now_ms: i64) -> bool {
        let Some(window) = self.window else {
            return false;
        };
        if now_ms < window.start_ms + BAR_MS + CLOSE_GRACE_MS {
            return false;
        }
        self.window = None;
        self.commit(window)
    }

    fn commit(&mut self, window: FormingWindow) -> bool {
        eprintln!(
            "[realtime] commit start_ms={} symbol={}",
            window.start_ms, self.symbol
        );
        if let Some(last) = self.last_bar_time {
            if window.start_ms <= last {
                eprintln!(
                    "[realtime] commit rejected: already confirmed start_ms={} last={}",
                    window.start_ms, last
                );
                return false;
            }
        }
        let bar = Bar {
            time_ms: window.start_ms,
            open: window.open,
            high: window.high,
            low: window.low,
            close: window.close,
            volume: 0.0,
        };
        let Some(dt) = DateTime::<Utc>::from_timestamp_millis(bar.time_ms) else {
            eprintln!(
                "[realtime] skip bar with invalid timestamp symbol={} time={}",
                self.symbol, bar.time_ms
            );
            return false;
        };
        match self
            .engine
            .push_bar(self.freq, &BarData::new(dt, bar.open, bar.high, bar.low, bar.close, bar.volume))
        {
            Ok(()) => {
                eprintln!(
                    "[realtime] commit success symbol={} time={} open={} high={} low={} close={}",
                    self.symbol,
                    et_time_string(bar.time_ms),
                    bar.open, bar.high, bar.low, bar.close
                );
                self.bars.push(bar);
                self.last_bar_time = Some(bar.time_ms);
                self.version += 1;
                true
            }
            Err(error) => {
                eprintln!(
                    "[realtime] push_bar failed symbol={} time={}: {error}",
                    self.symbol,
                    et_time_string(bar.time_ms)
                );
                false
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 内部：TwelveData 订阅状态（已移至模块级以供 handle_twelvedata_text 使用）
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// 时间工具
// ---------------------------------------------------------------------------

fn et_time_string(ms: i64) -> String {
    DateTime::<Utc>::from_timestamp_millis(ms)
        .map(|dt| dt.with_timezone(&New_York).format("%Y/%m/%d %H:%M").to_string())
        .unwrap_or_default()
}

fn et_minute_of_day(ms: i64) -> Option<i64> {
    let dt = DateTime::<Utc>::from_timestamp_millis(ms)?;
    let et = dt.with_timezone(&New_York);
    Some(i64::from(et.hour()) * 60 + i64::from(et.minute()))
}

fn in_rth(ms: i64) -> bool {
    matches!(et_minute_of_day(ms), Some(minute) if minute >= RTH_OPEN_MINUTE && minute < RTH_CLOSE_MINUTE)
}

/// 把「美东墙钟时间」解释为真实时间戳（跨夏令时安全）。
fn et_wall_to_utc_ms(naive: NaiveDateTime) -> Option<i64> {
    match New_York.from_local_datetime(&naive) {
        LocalResult::Single(dt) => Some(dt.timestamp_millis()),
        LocalResult::Ambiguous(earliest, _) => Some(earliest.timestamp_millis()),
        LocalResult::None => None,
    }
}

/// 解析离线接口 / TwelveData 返回的美东时间字符串。
fn parse_et_time_string(text: &str) -> Option<i64> {
    let text = text.trim();
    let naive = NaiveDateTime::parse_from_str(text, "%Y/%m/%d %H:%M")
        .or_else(|_| NaiveDateTime::parse_from_str(text, "%Y/%m/%d %H:%M:%S"))
        .or_else(|_| NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S"))
        .or_else(|_| NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M"))
        .ok()?;
    et_wall_to_utc_ms(naive)
}

fn json_f64(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// 内部：TwelveData 订阅状态（模块级以供 twelvedata_supervisor 使用）
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
enum NextSubscribeState {
    None,
    Failed,
    Success,
}

struct NextSubscribe {
    state: NextSubscribeState,
    pending: Vec<String>,
}

// ---------------------------------------------------------------------------
// 暖机：离线全量 + REST 补洞
// ---------------------------------------------------------------------------

async fn warm_up(config: &Config, symbol: &str) -> anyhow::Result<SymbolState> {
    // 优先从数据库读取 3m 数据
    let mut bars = match connect_db(&config.database_url).await {
        Ok(client) => match fetch_kline_from_db(&client, symbol).await {
            Ok(bars) => bars,
            Err(error) => {
                eprintln!("[warmup] database fetch failed symbol={symbol}: {error:#}");
                Vec::new()
            }
        },
        Err(error) => {
            eprintln!("[warmup] database connection failed symbol={symbol}: {error:#}");
            Vec::new()
        }
    };
    
    let last_offline = bars.last().map(|bar| bar.time_ms);
    println!("[warmup] database loaded symbol={symbol} bars={} last={}", 
        bars.len(),
        last_offline.map(|t| et_time_string(t)).unwrap_or_default()
    );

    // 不再通过 TwelveData REST 补全 gap：
    // 1. TwelveData REST 1m 本身有延迟，不如直接用 DB 已重采好的 3m
    // 2. WebSocket tick 会实时更新 3m bar（通过 on_tick）
    // 3. warm_up 后，WebSocket 连接会自动订阅并接收 tick，驱动 3m bar 更新

    bars.sort_by_key(|bar| bar.time_ms);
    bars.dedup_by_key(|bar| bar.time_ms);

    println!(
        "[warmup] symbol={symbol} total_bars={} last={}",
        bars.len(),
        bars.last().map(|bar| et_time_string(bar.time_ms)).unwrap_or_default()
    );

    SymbolState::new(symbol.to_string(), bars)
}

async fn fetch_offline_bars(
    http: &reqwest::Client,
    analyze_url: &str,
    symbol: &str,
) -> anyhow::Result<Vec<Bar>> {
    let body = json!({ "code": symbol, "level": "3M" });
    let response = http
        .post(analyze_url)
        .json(&body)
        .timeout(Duration::from_secs(60))
        .send()
        .await
        .with_context(|| format!("analyze request failed for {symbol}"))?;
    let status = response.status();
    let text = response
        .text()
        .await
        .context("failed to read analyze response body")?;
    anyhow::ensure!(status.is_success(), "analyze HTTP {status}: {text}");

    let payload: Value = serde_json::from_str(&text).context("invalid analyze JSON")?;
    let code = payload.get("code").and_then(Value::as_i64).unwrap_or(-1);
    anyhow::ensure!(
        code == 0,
        "analyze error: {}",
        payload
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("unknown error")
    );

    let rows = payload
        .pointer("/data/raw_kline_list")
        .and_then(Value::as_array)
        .context("analyze response missing data.raw_kline_list")?;

    let mut bars = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(time) = row.get("time").and_then(Value::as_str) else {
            continue;
        };
        let (Some(open), Some(high), Some(low), Some(close)) = (
            json_f64(row.get("open")),
            json_f64(row.get("high")),
            json_f64(row.get("low")),
            json_f64(row.get("close")),
        ) else {
            continue;
        };
        let Some(time_ms) = parse_et_time_string(time) else {
            continue;
        };
        bars.push(Bar {
            time_ms,
            open,
            high,
            low,
            close,
            volume: json_f64(row.get("volume")).unwrap_or(0.0),
        });
    }
    bars.sort_by_key(|bar| bar.time_ms);
    Ok(bars)
}

// ---------------------------------------------------------------------------
// 从数据库直接读取 3m K 线数据
// ---------------------------------------------------------------------------

/// 从 kline 表读取指定 symbol 的 3m 数据。
async fn fetch_kline_from_db(client: &Client, symbol: &str) -> anyhow::Result<Vec<Bar>> {
    println!("[warmup] fetching 3m kline from database for symbol={symbol}");
    
    let now_et = Utc::now().with_timezone(&New_York).naive_local();
    
    const SQL: &str = r#"
        SELECT "time", 
               open::double precision, 
               high::double precision, 
               low::double precision, 
               close::double precision, 
               volume
        FROM kline
        WHERE code = $1 AND level = '3m'
          AND "time" + interval '3 minutes' <= $2
        ORDER BY "time" ASC
    "#;
    
    let rows = client
        .query_typed(SQL, &[(&symbol, Type::TEXT), (&now_et, Type::TIMESTAMP)])
        .await
        .with_context(|| format!("failed to query kline for {symbol}"))?;
    
    let count = rows.len();
    println!("[warmup] fetched {count} closed bars from database for symbol={symbol}");
    
    let mut bars = Vec::with_capacity(count);
    for row in rows {
        let time: NaiveDateTime = row.get("time");
        // kline."time" 存的是美东墙钟 naive 时间，必须先换算成真实 UTC 毫秒，
        // 否则和 TwelveData tick（真 UTC）不在同一时间轴上，
        // 输出给前端的 et_time_string 也会整体偏移 4/5 小时。
        let Some(time_ms) = et_wall_to_utc_ms(time) else {
            eprintln!(
                "[warmup] skip ambiguous kline time symbol={symbol} time={time}"
            );
            continue;
        };
        
        let open: f64 = row.get(1);
        let high: f64 = row.get(2);
        let low: f64 = row.get(3);
        let close: f64 = row.get(4);
        let volume: i64 = row.get(5);
        
        bars.push(Bar {
            time_ms,
            open,
            high,
            low,
            close,
            volume: volume as f64,
        });
    }
    
    Ok(bars)
}

async fn connect_db(database_url: &str) -> anyhow::Result<Client> {
    let config = database_url.parse::<tokio_postgres::Config>()?;
    let (client, connection) = config
        .connect(tokio_postgres::NoTls)
        .await
        .context("failed to connect to PostgreSQL")?;
    
    // Spawn the connection in background
    tokio::spawn(async move {
        if let Err(err) = connection.await {
            eprintln!("postgres connection error: {err}");
        }
    });
    
    Ok(client)
}

async fn fetch_rest_1m(
    http: &reqwest::Client,
    api_key: &str,
    symbol: &str,
) -> anyhow::Result<Vec<Bar>> {
    println!("[twelvedata] fetching 1m data for symbol={symbol}");
    let response = http
        .get(format!("{TWELVEDATA_REST}/time_series"))
        .query(&[
            ("symbol", symbol),
            ("interval", "1min"),
            ("outputsize", "5000"),
            ("timezone", "America/New_York"),
            ("format", "JSON"),
            ("apikey", api_key),
        ])
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .context("twelveData time_series request failed")?;
    let status = response.status();
    let text = response
        .text()
        .await
        .context("failed to read twelveData response body")?;
    println!("[twelvedata] 1m fetch status={status} symbol={symbol} len={}", text.len());
    anyhow::ensure!(status.is_success(), "twelveData HTTP {status}: {text}");

    let payload: Value = serde_json::from_str(&text).context("invalid twelveData JSON")?;
    anyhow::ensure!(
        payload.get("status").and_then(Value::as_str) == Some("ok"),
        "twelveData error: {text}"
    );

    let rows = payload
        .get("values")
        .and_then(Value::as_array)
        .context("twelveData response missing values")?;
    println!("[twelvedata] 1m rows={}", rows.len());

    let mut bars = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(datetime) = row.get("datetime").and_then(Value::as_str) else {
            continue;
        };
        let (Some(open), Some(high), Some(low), Some(close)) = (
            json_f64(row.get("open")),
            json_f64(row.get("high")),
            json_f64(row.get("low")),
            json_f64(row.get("close")),
        ) else {
            continue;
        };
        let Some(time_ms) = parse_et_time_string(datetime) else {
            continue;
        };
        bars.push(Bar {
            time_ms,
            open,
            high,
            low,
            close,
            volume: json_f64(row.get("volume")).unwrap_or(0.0),
        });
    }
    bars.sort_by_key(|bar| bar.time_ms);
    println!("[twelvedata] 1m bars={}", bars.len());
    Ok(bars)
}

// ---------------------------------------------------------------------------
// 结果快照
// ---------------------------------------------------------------------------

fn make_result(state: &SymbolState, resolution: &str) -> RealtimeResult {
    let ctx = state.engine.context();

    let raw_kline_list = state
        .bars
        .iter()
        .enumerate()
        .map(|(idx, bar)| WireBar {
            idx,
            time: et_time_string(bar.time_ms),
            open: bar.open,
            high: bar.high,
            low: bar.low,
            close: bar.close,
            volume: bar.volume,
        })
        .collect::<Vec<_>>();

    let bi_list = ctx
        .core
        .bis
        .iter()
        .map(|bi| {
            let begin = bi.get_begin_klu(&ctx.core).ok();
            let end = bi.get_end_klu(&ctx.core).ok();
            BiOut {
                idx: bi.idx,
                dir: format!("{:?}", bi.dir()),
                is_sure: bi.is_sure,
                seg_idx: bi.seg_idx,
                begin_klu_idx: begin.map(|klu| klu.idx),
                end_klu_idx: end.map(|klu| klu.idx),
                begin_time: begin.map(|klu| et_time_string(klu.time)),
                end_time: end.map(|klu| et_time_string(klu.time)),
                begin_price: bi.get_begin_val(&ctx.core),
                end_price: bi.get_end_val(&ctx.core),
            }
        })
        .collect::<Vec<_>>();

    let zs_list = ctx
        .core
        .bzs
        .iter()
        .enumerate()
        .map(|(idx, zs)| ZsOut {
            idx,
            begin_bi_idx: Some(zs.begin_element_id),
            end_bi_idx: Some(zs.end_element_id),
            bi_in_idx: zs.bi_in_id,
            bi_out_idx: zs.bi_out_id,
            begin_time: ctx.klus.get(zs.begin_klu_id).map(|klu| et_time_string(klu.time)),
            end_time: ctx.klus.get(zs.end_klu_id).map(|klu| et_time_string(klu.time)),
            low: zs.low,
            high: zs.high,
            peak_low: zs.peak_low,
            peak_high: zs.peak_high,
            bi_idx_list: zs.element_list.iter().map(|&item| item as usize).collect(),
        })
        .collect::<Vec<_>>();

    let bsp_list = state
        .engine
        .get_bsp_list()
        .iter()
        .enumerate()
        .map(|(idx, bsp)| {
            let klu = ctx.klus.get(bsp.klu_idx);
            BspOut {
                idx,
                bi_idx: Some(bsp.element),
                klu_idx: Some(bsp.klu_idx),
                time: klu.map(|item| et_time_string(item.time)),
                price: klu.map(|item| item.close),
                is_buy: bsp.is_buy,
                types: bsp.types.iter().map(|kind| format!("{kind:?}")).collect(),
                is_sure: ctx.core.bis.get(bsp.element).map(|bi| bi.is_sure),
            }
        })
        .collect::<Vec<_>>();

    RealtimeResult {
        symbol: state.symbol.clone(),
        resolution: resolution.to_string(),
        version: state.version,
        summary: Summary {
            raw_kline_count: raw_kline_list.len(),
            bi_count: bi_list.len(),
            zs_count: zs_list.len(),
            bsp_count: bsp_list.len(),
        },
        raw_kline_list,
        bi_list,
        zs_list,
        bsp_list,
    }
}

fn broadcast(state: &mut SymbolState) {
    let payload = match serde_json::to_string(&make_result(state, "3m")) {
        Ok(payload) => payload,
        Err(error) => {
            eprintln!("[realtime] serialize failed symbol={}: {error}", state.symbol);
            return;
        }
    };

    let mut stale = Vec::new();
    for (id, sink) in &state.subscribers {
        if sink.send(payload.clone()).is_err() {
            stale.push(*id);
        }
    }
    for id in stale {
        state.subscribers.remove(&id);
    }

    println!(
        "[realtime] pushed symbol={} version={} bars={}",
        state.symbol,
        state.version,
        state.bars.len()
    );
}

fn error_payload(message: &str) -> String {
    json!({ "type": "error", "message": message }).to_string()
}

// ---------------------------------------------------------------------------
// 浏览器会话
// ---------------------------------------------------------------------------

async fn health() -> &'static str {
    "ok"
}

async fn stream(
    State(state): State<AppState>,
    Query(query): Query<SubscribeQuery>,
    ws: WebSocketUpgrade,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_browser(socket, state, query))
}

async fn handle_browser(socket: WebSocket, state: AppState, query: SubscribeQuery) {
    use tokio::time::{self, Instant};

    // 每 25 秒发送一次 WebSocket Ping；60 秒未收到 Pong 则断开连接。
    const HEARTBEAT_INTERVAL_SECS: u64 = 25;
    const HEARTBEAT_TIMEOUT_SECS: u64 = 60;

    let symbol = normalize_symbol(&query.symbol);

    if symbol.is_empty() {
        let (mut sender, _) = socket.split();
        let _ = sender
            .send(Message::Text(error_payload("symbol is required").into()))
            .await;
        return;
    }

    if !is_realtime_resolution(&query.resolution) {
        let (mut sender, _) = socket.split();
        let _ = sender
            .send(Message::Text(
                error_payload("only 3m resolution is supported by the realtime API").into(),
            ))
            .await;
        return;
    }

    let resolution = "3";
    let id = NEXT_SUBSCRIBER_ID.fetch_add(1, Ordering::Relaxed);
    let (sink, mut updates) = mpsc::unbounded_channel::<String>();

    if state
        .cmd_tx
        .send(Cmd::Subscribe {
            id,
            symbol: symbol.clone(),
            sink,
        })
        .is_err()
    {
        eprintln!(
            "[realtime] subscribe command failed id={id} symbol={symbol}"
        );
        return;
    }

    println!(
        "[realtime] browser connected id={id} symbol={symbol} resolution={resolution}"
    );

    // 将 WebSocket 拆分为独立的发送端和接收端，避免 select! 中同时借用 socket。
    let (mut sender, mut receiver) = socket.split();

    let mut heartbeat = time::interval_at(
        Instant::now() + Duration::from_secs(HEARTBEAT_INTERVAL_SECS),
        Duration::from_secs(HEARTBEAT_INTERVAL_SECS),
    );
    heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);

    let mut last_pong = Instant::now();

    loop {
        tokio::select! {
            // 接收行情更新并推送给浏览器。
            update = updates.recv() => {
                match update {
                    Some(text) => {
                        if let Err(error) = sender.send(Message::Text(text.into())).await {
                            eprintln!(
                                "[realtime] send update failed id={id} symbol={symbol} error={error}"
                            );
                            break;
                        }
                    }
                    None => {
                        eprintln!(
                            "[realtime] update channel closed id={id} symbol={symbol}"
                        );
                        break;
                    }
                }
            }

            // 接收浏览器发来的 WebSocket 控制帧和其他消息。
            incoming = receiver.next() => {
                match incoming {
                    Some(Ok(Message::Close(frame))) => {
                        if let Some(frame) = frame {
                            println!(
                                "[realtime] browser close frame id={id} symbol={symbol} code={} reason={}",
                                frame.code,
                                frame.reason
                            );
                        } else {
                            println!(
                                "[realtime] browser sent close id={id} symbol={symbol}"
                            );
                        }
                        break;
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        if let Err(error) = sender.send(Message::Pong(payload)).await {
                            eprintln!(
                                "[realtime] pong response failed id={id} symbol={symbol} error={error}"
                            );
                            break;
                        }
                    }
                    Some(Ok(Message::Pong(_))) => {
                        last_pong = Instant::now();
                    }
                    Some(Ok(_)) => {}
                    Some(Err(error)) => {
                        eprintln!(
                            "[realtime] websocket receive error id={id} symbol={symbol} error={error}"
                        );
                        break;
                    }
                    None => {
                        println!(
                            "[realtime] websocket stream ended id={id} symbol={symbol}"
                        );
                        break;
                    }
                }
            }

            // 定时发送 Ping，并检查最近一次 Pong 是否超时。
            _ = heartbeat.tick() => {
                let elapsed = last_pong.elapsed();
                if elapsed > Duration::from_secs(HEARTBEAT_TIMEOUT_SECS) {
                    eprintln!(
                        "[realtime] heartbeat timeout id={id} symbol={symbol} last_pong_ago={}s",
                        elapsed.as_secs()
                    );
                    break;
                }

                if let Err(error) = sender.send(Message::Ping(Vec::new().into())).await {
                    eprintln!(
                        "[realtime] ping send failed id={id} symbol={symbol} error={error}"
                    );
                    break;
                }

                println!(
                    "[realtime] heartbeat ping sent id={id} symbol={symbol}"
                );
            }
        }
    }

    let _ = state.cmd_tx.send(Cmd::Unsubscribe { id });
    println!("[realtime] browser disconnected id={id} symbol={symbol}");
}

fn normalize_symbol(raw: &str) -> String {
    let upper = raw.trim().to_ascii_uppercase();
    let bare = upper.rsplit(':').next().unwrap_or(&upper);
    bare.split('.').next().unwrap_or(bare).to_string()
}

fn is_realtime_resolution(resolution: &str) -> bool {
    matches!(
        resolution.trim().to_ascii_lowercase().as_str(),
        "3" | "3m" | "3min" | "3minutes"
    )
}

// ---------------------------------------------------------------------------
// 引擎 Actor（ChanEngine 含 Rc/RefCell，必须固定在单线程上）
// ---------------------------------------------------------------------------

async fn actor_main(
    mut cmd_rx: mpsc::UnboundedReceiver<Cmd>,
    sub_tx: mpsc::UnboundedSender<SubCmd>,
    config: Arc<Config>,
) {
    let mut symbols: HashMap<String, SymbolState> = HashMap::new();
    let mut subscriber_symbol: HashMap<u64, String> = HashMap::new();
    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            command = cmd_rx.recv() => {
                let Some(command) = command else { break };
                match command {
                    Cmd::Subscribe { id, symbol, sink } => {
                        if !symbols.contains_key(&symbol) {
                            match warm_up(&config, &symbol).await {
                                Ok(state) => {
                                    symbols.insert(symbol.clone(), state);
                                }
                                Err(error) => {
                                    eprintln!("[realtime] warmup failed symbol={symbol}: {error:#}");
                                    let _ = sink.send(error_payload(&format!("warmup failed: {error:#}")));
                                    continue;
                                }
                            }
                        }
                        let Some(state) = symbols.get_mut(&symbol) else { continue };
                        let first_subscriber = state.subscribers.is_empty();
                        state.subscribers.insert(id, sink.clone());
                        subscriber_symbol.insert(id, symbol.clone());
                        if first_subscriber {
                            let _ = sub_tx.send(SubCmd::Add(symbol.clone()));
                        }
                        if let Ok(payload) = serde_json::to_string(&make_result(state, "3m")) {
                            let _ = sink.send(payload);
                        }
                        println!(
                            "[realtime] subscriber added id={id} symbol={symbol} subscribers={}",
                            state.subscribers.len()
                        );
                    }
                    Cmd::Unsubscribe { id } => {
                        if let Some(symbol) = subscriber_symbol.remove(&id) {
                            if let Some(state) = symbols.get_mut(&symbol) {
                                state.subscribers.remove(&id);
                                // 不再自动取消 TwelveData 订阅，保持 WS 连接持续接收 tick
                                // 移除自动 unsubscribe，避免浏览器重连时重新 warmup
                                println!(
                                    "[realtime] subscriber removed id={id} symbol={symbol} subscribers={}",
                                    state.subscribers.len()
                                );
                            }
                        }
                    }
                    Cmd::Tick { symbol, price, ts_ms } => {
                        eprintln!(
                            "[realtime] actor received tick symbol={} price={} ts_ms={}",
                            symbol, price, ts_ms
                        );
                        if let Some(state) = symbols.get_mut(&symbol) {
                            if state.on_tick(price, ts_ms) {
                                eprintln!("[realtime] tick produced new bar, broadcasting symbol={}", symbol);
                                broadcast(state);
                            }
                        }
                    }
                }
            }
            _ = ticker.tick() => {
                let now_ms = Utc::now().timestamp_millis();
                for state in symbols.values_mut() {
                    if state.flush_stale(now_ms) {
                        broadcast(state);
                    }
                }
            }
            else => break,
        }
    }
}

// ---------------------------------------------------------------------------
// TwelveData 共享 WebSocket（tick fan-out）
// ---------------------------------------------------------------------------

async fn twelvedata_supervisor(
    api_key: String,
    cmd_tx: mpsc::UnboundedSender<Cmd>,
    mut sub_rx: mpsc::UnboundedReceiver<SubCmd>,
) {
    if api_key.is_empty() {
        eprintln!("[twelvedata] TWELVEDATA_APIKEY is not set; realtime ticks are disabled");
        return;
    }

    let url = format!("{TWELVEDATA_WS}?apikey={api_key}");
    let mut desired: BTreeSet<String> = BTreeSet::new();
    let mut backoff_secs = 1u64;

    loop {
        eprintln!("[twelvedata] connecting");
        let (socket, _) = match connect_async(url.as_str()).await {
            Ok(pair) => pair,
            Err(error) => {
                eprintln!("[twelvedata] connect failed: {error}");
                tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
                backoff_secs = (backoff_secs * 2).min(30);
                continue;
            }
        };
        eprintln!("[twelvedata] connected");
        backoff_secs = 1;

        let (mut sink, mut stream) = socket.split();

        // TwelveData basic plan 只允许同时订阅 1 个 symbol，串行订阅。
        // 用 channel 传递订阅指令，确保一次只发一个。
        let (subscribe_tx, mut subscribe_rx) = mpsc::unbounded_channel::<String>();

        // 先把当前 desired 里的 symbol 加入订阅队列
        for symbol in &desired {
            let _ = subscribe_tx.send(symbol.clone());
        }

        let mut current_subscribed: Option<String> = None;
        let mut heartbeat = tokio::time::interval(Duration::from_secs(10));
        heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);

        // 用于在 handle_twelvedata_text 中通知主循环发下一个
        let mut next_subscribe = NextSubscribe {
            state: NextSubscribeState::None,
            pending: Vec::new(),
        };

        loop {
            tokio::select! {
                // 发送待订阅的 symbol（如果有）
                maybe_symbol = subscribe_rx.recv() => {
                    if let Some(symbol) = maybe_symbol {
                        send_subscribe(&mut sink, &symbol).await;
                        current_subscribed = Some(symbol);
                        next_subscribe.state = NextSubscribeState::None;
                    }
                },
                command = sub_rx.recv() => match command {
                    Some(SubCmd::Add(symbol)) => {
                        if desired.insert(symbol.clone()) {
                            // 新增的 symbol 加入订阅队列
                            let _ = subscribe_tx.send(symbol.clone());
                        }
                    }
                    Some(SubCmd::Remove(symbol)) => {
                        if desired.remove(&symbol) {
                            if current_subscribed.as_ref() == Some(&symbol) {
                                current_subscribed = None;
                                // 取消当前订阅后，不自动发下一个，等队列里的
                            } else {
                                // 取消的不是当前正在订阅的，从队列移除（简单跳过，下次处理）
                            }
                            send_unsubscribe(&mut sink, &symbol).await;
                        }
                    }
                    None => return,
                },
                message = stream.next() => match message {
                    Some(Ok(ClientMessage::Text(text))) => {
                        handle_twelvedata_text(&text, &cmd_tx, &mut current_subscribed, &mut next_subscribe);
                        // 根据订阅状态发送下一个
                        match next_subscribe.state {
                            NextSubscribeState::Failed | NextSubscribeState::Success => {
                                if let Some(symbol) = next_subscribe.pending.first() {
                                    if let Err(error) = sink.send(ClientMessage::Text(json!({ "action": "subscribe", "params": { "symbols": [symbol] } }).to_string().into())).await {
                                        eprintln!("[twelvedata] send subscribe failed: {error:?}");
                                    } else {
                                        println!("[twelvedata] sent subscribe for {symbol}");
                                    }
                                }
                                next_subscribe.state = NextSubscribeState::None;
                            }
                            NextSubscribeState::None => {}
                        }
                    }
                    Some(Ok(ClientMessage::Ping(payload))) => {
                        let _ = sink.send(ClientMessage::Pong(payload)).await;
                    }
                    Some(Ok(ClientMessage::Close(frame))) => {
                        eprintln!("[twelvedata] server closed connection: {frame:?}");
                        break;
                    }
                    Some(Ok(_)) => {}
                    Some(Err(error)) => {
                        eprintln!("[twelvedata] stream error: {error}");
                        break;
                    }
                    None => {
                        eprintln!("[twelvedata] stream ended");
                        break;
                    }
                },
                _ = heartbeat.tick() => {
                    let payload = json!({ "action": "heartbeat" }).to_string();
                    let _ = sink.send(ClientMessage::Text(payload.into())).await;
                }
            }

            // 处理订阅状态后的操作
            if let NextSubscribeState::Failed = next_subscribe.state {
                // 订阅失败，发队列中的下一个
                next_subscribe.state = NextSubscribeState::None;
                loop {
                    match subscribe_rx.try_recv() {
                        Ok(symbol) => {
                            let _ = subscribe_tx.send(symbol);
                            break;
                        }
                        Err(mpsc::error::TryRecvError::Empty) => break,
                        Err(mpsc::error::TryRecvError::Disconnected) => return,
                    }
                }
            } else if let NextSubscribeState::Success = next_subscribe.state {
                // 订阅成功，发队列中的下一个
                next_subscribe.state = NextSubscribeState::None;
                loop {
                    match subscribe_rx.try_recv() {
                        Ok(symbol) => {
                            let _ = subscribe_tx.send(symbol);
                            break;
                        }
                        Err(mpsc::error::TryRecvError::Empty) => break,
                        Err(mpsc::error::TryRecvError::Disconnected) => return,
                    }
                }
            }
        }

        eprintln!("[twelvedata] disconnected; reconnecting in 2s");
        tokio::time::sleep(Duration::from_secs(2)).await;
        // 重连后按 `desired` 重新订阅。
    }
}

async fn send_subscribe<S>(sink: &mut S, symbol: &str)
where
    S: futures_util::Sink<ClientMessage> + Unpin,
    <S as futures_util::Sink<ClientMessage>>::Error: std::fmt::Debug,
{
    let payload = json!({"action":"subscribe","params":{"symbols":symbol}}).to_string();
    eprintln!("[twelvedata] sending subscribe: {}", payload);
    if let Err(error) = sink.send(ClientMessage::Text(payload.into())).await {
        eprintln!("[twelvedata] subscribe send failed symbol={symbol}: {error:?}");
    } else {
        println!("[twelvedata] subscribed symbol={symbol}");
    }
}

async fn send_unsubscribe<S>(sink: &mut S, symbol: &str)
where
    S: futures_util::Sink<ClientMessage> + Unpin,
    <S as futures_util::Sink<ClientMessage>>::Error: std::fmt::Debug,
{
    let payload = json!({"type":"unsubscribe","symbol":symbol}).to_string();
    if let Err(error) = sink.send(ClientMessage::Text(payload.into())).await {
        eprintln!("[twelvedata] unsubscribe send failed symbol={symbol}: {error:?}");
    } else {
        println!("[twelvedata] unsubscribed symbol={symbol}");
    }
}

fn handle_twelvedata_text(
    text: &str,
    cmd_tx: &mpsc::UnboundedSender<Cmd>,
    current_subscribed: &mut Option<String>,
    next_subscribe: &mut NextSubscribe,
) {
    eprintln!("[twelvedata] raw message: {}", text);
    let Ok(payload) = serde_json::from_str::<Value>(text) else {
        eprintln!("[twelvedata] failed to parse JSON: {text}");
        return;
    };
    
    eprintln!("[twelvedata] parsed event: {:?}", payload.get("event"));
    
    match payload.get("event").and_then(Value::as_str) {
        Some("price") | Some("quote") => {
            // TwelveData basic plan 可能发送 quote 而不是 price
            let event_name = payload.get("event").and_then(Value::as_str).unwrap_or("unknown");
            let Some(symbol) = payload.get("symbol").and_then(Value::as_str) else {
                eprintln!("[twelvedata] {event_name} event missing symbol: {text}");
                return;
            };
            // 尝试不同的字段名：price 或 ask_price/ask_price（quote）
            let price = if event_name == "price" {
                json_f64(payload.get("price"))
            } else {
                // quote 事件可能有 ask_price, bid_price, 或 price
                json_f64(payload.get("ask_price"))
                    .or_else(|| json_f64(payload.get("price")))
                    .or_else(|| json_f64(payload.get("bid_price")))
            };
            let Some(price) = price else {
                eprintln!("[twelvedata] {event_name} event missing price fields: {text}");
                return;
            };
            let Some(ts) = payload.get("timestamp").and_then(Value::as_i64) else {
                eprintln!("[twelvedata] {event_name} event missing timestamp: {text}");
                return;
            };
            // TwelveData 的 timestamp 是真实的 Unix 秒（UTC）。
            let ts_ms = if ts > 10_000_000_000 { ts } else { ts * 1000 };
            let sym = symbol.trim().to_ascii_uppercase();
            eprintln!(
                "[twelvedata] received {event_name} symbol={} price={} ts={} ts_ms={}",
                sym, price, ts, ts_ms
            );
            let _ = cmd_tx.send(Cmd::Tick { symbol: sym, price, ts_ms });
        }
        Some("subscribe-status") => {
            // TwelveData WebSocket API 的 subscribe-status 响应格式：
            // - 成功: {"event":"subscribe-status","status":"ok","success":null,"fails":null}
            // - 失败: {"event":"subscribe-status","status":"error","messages":[...]}
            let status = payload.get("status").and_then(Value::as_str);
            if let Some("error") = status {
                let messages = payload.get("messages").and_then(Value::as_array);
                eprintln!("[twelvedata] subscription failed: {messages:?}");
                next_subscribe.state = NextSubscribeState::Failed;
            } else if let Some("ok") = status {
                println!("[twelvedata] subscription success: status=ok");
                // status=ok 表示订阅成功，设置 current_subscribed
                *current_subscribed = next_subscribe.pending.first().cloned();
                next_subscribe.state = NextSubscribeState::Success;
            } else {
                eprintln!("[twelvedata] subscribe-status unknown: {text}");
            }
        }
        Some("error") => {
            eprintln!("[twelvedata] error: {text}");
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// main
// ---------------------------------------------------------------------------

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let addr: SocketAddr = env::var("REALTIME_BIND")
        .unwrap_or_else(|_| "127.0.0.1:8003".into())
        .parse()?;
    let analyze_url = env::var("CHAN_ANALYZE_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:8002/api/chan/analyze".into());
    let twelvedata_key = env::var("TWELVEDATA_APIKEY").unwrap_or_default();
    let gapfill = env::var("REALTIME_GAPFILL")
        .map(|value| !matches!(value.trim().to_ascii_lowercase().as_str(), "0" | "false" | "no"))
        .unwrap_or(true);
    let database_url = env::var("DATABASE_URL")
        .context("DATABASE_URL is required for fetching 3m kline from database")?;
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .build()
        .context("failed to build HTTP client")?;
    let config = Arc::new(Config {
        analyze_url,
        twelvedata_key,
        http,
        gapfill,
        database_url,
    });

    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel::<Cmd>();
    let (sub_tx, sub_rx) = mpsc::unbounded_channel::<SubCmd>();

    {
        let api_key = config.twelvedata_key.clone();
        let cmd_tx = cmd_tx.clone();
        tokio::spawn(twelvedata_supervisor(api_key, cmd_tx, sub_rx));
    }

    {
        // ChanEngine 内部是 Rc/RefCell，不能跨线程；固定在独立 OS 线程的单线程 runtime 上。
        let config = Arc::clone(&config);
        std::thread::Builder::new()
            .name("chan-realtime-actor".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("failed to build actor runtime");
                runtime.block_on(actor_main(cmd_rx, sub_tx, config));
            })?;
    }

    let app = Router::new()
        .route("/health", get(health))
        .route("/ws/chan/realtime", get(stream))
        .with_state(AppState { cmd_tx });

    let listener = TcpListener::bind(addr).await?;
    println!("realtime Chan API (TwelveData) listening on {addr}");
    axum::serve(listener, app).await?;
    Ok(())
}
