//! Separate in-memory approximate-real-time Chan endpoint.
//!
//! This deliberately does not touch the offline `/api/chan/analyze` service or DB.
use axum::{
    extract::{Query, State, WebSocketUpgrade, ws::{Message, WebSocket}},
    response::IntoResponse,
    routing::get,
    Router,
};
use chan_core::{BarData, ChanConfig, ChanEngine, common::CFreq, config::ZSAlgo, domain::Element};
use chrono::{DateTime, Utc};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{collections::BTreeMap, env, net::SocketAddr};
use tokio::net::TcpListener;
use tokio_tungstenite::{connect_async, tungstenite::Message as ClientMessage};

#[derive(Clone)]
struct AppState { tv_ws_url: String, max_history: usize }

#[derive(Deserialize)]
struct SubscribeQuery { symbol: String, resolution: String, #[serde(default = "default_count")] count: usize }
fn default_count() -> usize { 500 }

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
struct WireBar { time: i64, open: f64, high: f64, low: f64, close: f64, #[serde(default)] volume: f64 }

#[derive(Deserialize)]
struct TvMessage { #[serde(rename = "type")] kind: String, symbol: Option<String>, resolution: Option<String>, bars: Option<Vec<WireBar>>, bar: Option<WireBar>, status: Option<String>, message: Option<String> }

#[derive(Serialize)]
struct BiOut { idx: usize, begin_time: i64, end_time: i64, begin_price: f64, end_price: f64, is_up: bool, is_sure: bool }
#[derive(Serialize)]
struct ZsOut { idx: usize, begin_time: i64, end_time: i64, low: f64, high: f64, is_sure: bool }
#[derive(Serialize)]
struct BspOut { time: i64, price: f64, is_buy: bool, is_segment: bool, kind: String }
#[derive(Serialize)]
struct ResultOut { symbol: String, resolution: String, version: u64, bars: Vec<WireBar>, bis: Vec<BiOut>, zss: Vec<ZsOut>, bsps: Vec<BspOut> }

async fn health() -> &'static str { "ok" }
async fn stream(State(state): State<AppState>, Query(query): Query<SubscribeQuery>, ws: WebSocketUpgrade) -> impl IntoResponse {
    ws.on_upgrade(move |socket| async move {
        // ChanEngine contains Rc/RefCell and is intentionally thread-local.
        // Keep all calculations on a dedicated OS thread; only the socket
        // handoff crosses Axum's Send boundary.
        let _ = std::thread::Builder::new().name("chan-realtime-session".into()).spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
            if let Ok(runtime) = runtime { runtime.block_on(run_session(socket, state, query)); }
        });
    })
}

async fn run_session(mut browser: WebSocket, state: AppState, query: SubscribeQuery) {
    let symbol = query.symbol.trim().to_uppercase();
    let resolution = query.resolution.trim().to_string();
    let count = query.count.clamp(1, state.max_history);
    eprintln!("realtime client connected symbol={symbol} resolution={resolution} count={count}");
    let freq_string = match resolution.as_str() {
        "D" | "1D" => "1d".to_string(),
        "W" | "1W" => "1w".to_string(),
        "M" | "1M" => "1mo".to_string(),
        value if value.chars().all(|c| c.is_ascii_digit()) => format!("{value}m"),
        value => value.to_lowercase(),
    };
    let freq = match CFreq::parse(&freq_string) {
        Ok(f) => f,
        Err(e) => { let _ = browser.send(Message::Text(json!({"type":"error","message":e.to_string()}).to_string().into())).await; return; }
    };
    let (mut tv, _) = match connect_async(&state.tv_ws_url).await {
        Ok(pair) => {
            eprintln!("TV WS connected url={} symbol={symbol} resolution={resolution}", redact_url(&state.tv_ws_url));
            pair
        }
        Err(e) => {
            eprintln!("TV WS connect failed url={} symbol={symbol} resolution={resolution}: {e}", redact_url(&state.tv_ws_url));
            let _ = browser.send(Message::Text(json!({"type":"error","message":format!("TV WS connect failed: {e}")}).to_string().into())).await;
            return;
        }
    };
    if tv.send(ClientMessage::Text(json!({"action":"subscribe","symbol":symbol,"resolution":tv_resolution(&resolution),"count":count}).to_string().into())).await.is_err() {
        eprintln!("TV WS subscribe send failed symbol={symbol} resolution={resolution}");
        return;
    }
    eprintln!("TV WS subscribe sent symbol={symbol} resolution={} count={count}", tv_resolution(&resolution));

    let mut config = ChanConfig::default();
    config.global_config.trigger_step = true;
    config.zs_config.zs_algo = ZSAlgo::OverSeg;
    let mut engine = ChanEngine::new(config);
    let mut bars = BTreeMap::<i64, WireBar>::new();
    let mut snapshots = BTreeMap::<i64, chan_core::domain::EngineSnapshot>::new();
    let mut version = 0u64;
    let mut got_history = false;
    let mut browser_gone = false;
    let mut disconnect_reason = "unknown";
    loop {
        tokio::select! {
            incoming = tv.next() => {
                let Some(message) = incoming else {
                    disconnect_reason = "upstream TV WS stream ended";
                    eprintln!("TV WS stream ended symbol={symbol} resolution={resolution}");
                    break;
                };
                let message = match message {
                    Ok(ClientMessage::Text(text)) => text,
                    Ok(ClientMessage::Close(frame)) => {
                        disconnect_reason = "upstream TV WS sent close";
                        eprintln!("TV WS sent close symbol={symbol} resolution={resolution} frame={frame:?}");
                        break;
                    }
                    Ok(other) => {
                        if matches!(other, ClientMessage::Ping(_) | ClientMessage::Pong(_)) { continue; }
                        continue;
                    }
                    Err(error) => {
                        disconnect_reason = "upstream TV WS error";
                        eprintln!("TV WS read error symbol={symbol} resolution={resolution}: {error}");
                        break;
                    }
                };
                let Ok(msg) = serde_json::from_str::<TvMessage>(&message) else { continue; };
                match msg.kind.as_str() {
                    "history" => {
                        if got_history { continue; }
                        let mut initial = msg.bars.unwrap_or_default();
                        let history_count = initial.len();
                        initial.sort_by_key(|b| b.time);
                        for bar in initial {
                            if let Some(dt) = DateTime::<Utc>::from_timestamp(bar.time / 1000, ((bar.time % 1000).max(0) as u32) * 1_000_000) {
                                let before = engine.capture_snapshot();
                                if engine.push_bar(freq, &BarData::new(dt, bar.open, bar.high, bar.low, bar.close, bar.volume)).is_ok() {
                                    snapshots.clear();
                                    snapshots.insert(bar.time, before);
                                    bars.insert(bar.time, bar);
                                }
                            }
                        }
                        got_history = true;
                        eprintln!("TV WS history received symbol={symbol} resolution={resolution} bars={history_count}");
                        let payload = make_result(&engine, &symbol, &resolution, version, &bars);
                        send_browser(&mut browser, &payload).await;
                    }
                    "bar" => {
                        let Some(bar) = msg.bar else { continue; };
                        if !got_history { continue; }
                        let Some((&last_time, _)) = bars.last_key_value() else { continue; };
                        if bar.time < last_time { continue; }

                        if bar.time == last_time {
                            // 同一时间戳的进行中 bar 只更新当前临时值，不推进确认态引擎
                            bars.insert(bar.time, bar);
                            continue;
                        }

                        // bar.time > last_time: 说明上一根 bar (last_time) 已确认收盘！
                        // 1. 把上一根 bar 的最终值提交到引擎
                        if let Some(old_bar) = bars.get(&last_time).cloned() {
                            if let Some(snapshot) = snapshots.get(&last_time) {
                                engine.restore_snapshot(snapshot);
                                if let Some(dt) = DateTime::<Utc>::from_timestamp(old_bar.time / 1000, ((old_bar.time % 1000).max(0) as u32) * 1_000_000) {
                                    let _ = engine.push_bar(freq, &BarData::new(dt, old_bar.open, old_bar.high, old_bar.low, old_bar.close, old_bar.volume));
                                }
                            }
                        }

                        // 2. 将新 bar 作为新的 forming bar 推入引擎并记录快照
                        let before = engine.capture_snapshot();
                        if let Some(dt) = DateTime::<Utc>::from_timestamp(bar.time / 1000, ((bar.time % 1000).max(0) as u32) * 1_000_000) {
                            if engine.push_bar(freq, &BarData::new(dt, bar.open, bar.high, bar.low, bar.close, bar.volume)).is_ok() {
                                snapshots.clear();
                                snapshots.insert(bar.time, before);
                            }
                        }

                        bars.insert(bar.time, bar);
                        version += 1;
                        eprintln!("TV WS bar confirmed and processed symbol={symbol} resolution={resolution} version={version} bars={}", bars.len());
                        let payload = make_result(&engine, &symbol, &resolution, version, &bars);
                        send_browser(&mut browser, &payload).await;
                    }
                    "status" if msg.status.as_deref() == Some("reconnecting") => {
                        let _ = browser.send(Message::Text(json!({"type":"status","status":"tv_reconnecting","message":msg.message}).to_string().into())).await;
                    }
                    "error" => { let _ = browser.send(Message::Text(json!({"type":"error","message":msg.message}).to_string().into())).await; }
                    _ => {}
                }
            }
            outgoing = browser.next() => {
                match outgoing {
                    Some(Ok(Message::Close(frame))) => {
                        browser_gone = true;
                        disconnect_reason = "browser sent close";
                        eprintln!("browser sent close symbol={symbol} resolution={resolution} frame={frame:?}");
                        break;
                    }
                    None => {
                        browser_gone = true;
                        disconnect_reason = "browser websocket ended";
                        eprintln!("browser websocket ended symbol={symbol} resolution={resolution}");
                        break;
                    }
                    Some(Err(error)) => {
                        browser_gone = true;
                        disconnect_reason = "browser websocket error";
                        eprintln!("browser websocket error symbol={symbol} resolution={resolution}: {error}");
                        break;
                    }
                    _ => {}
                }
            }
        }
    }
    let _ = browser_gone;
    eprintln!("realtime client disconnected symbol={symbol} resolution={resolution} reason={disconnect_reason}");
    let _ = tv.send(ClientMessage::Text(json!({"action":"unsubscribe","symbol":symbol,"resolution":tv_resolution(&resolution)}).to_string().into())).await;
}

fn redact_url(url: &str) -> String {
    let Some((base, query)) = url.split_once('?') else { return url.into(); };
    let safe = query.split('&').map(|item| {
        let (key, value) = item.split_once('=').unwrap_or((item, ""));
        if key.eq_ignore_ascii_case("token") { format!("{key}=***") }
        else { format!("{key}={value}") }
    }).collect::<Vec<_>>().join("&");
    format!("{base}?{safe}")
}

fn tv_resolution(resolution: &str) -> String {
    match resolution {
        "1D" => "D".into(),
        "1W" => "W".into(),
        "1M" => "M".into(),
        value => value.to_string(),
    }
}

async fn send_browser(socket: &mut WebSocket, payload: &ResultOut) {
    if let Ok(text) = serde_json::to_string(payload) {
        match socket.send(Message::Text(text.into())).await {
            Ok(()) => eprintln!("realtime result sent symbol={} resolution={} version={} bars={} bis={} zss={} bsps={}", payload.symbol, payload.resolution, payload.version, payload.bars.len(), payload.bis.len(), payload.zss.len(), payload.bsps.len()),
            Err(error) => eprintln!("realtime result send failed symbol={} resolution={} version={}: {error}", payload.symbol, payload.resolution, payload.version),
        }
    }
}

fn make_result(engine: &ChanEngine, symbol: &str, resolution: &str, version: u64, bars: &BTreeMap<i64, WireBar>) -> ResultOut {
    let ctx = engine.context();
    let bis = ctx.core.bis.iter().filter_map(|bi| {
        let begin = bi.get_begin_klu(&ctx.core).ok()?;
        let end = bi.get_end_klu(&ctx.core).ok()?;
        Some(BiOut { idx: bi.idx, begin_time: begin.time, end_time: end.time, begin_price: bi.get_begin_val(&ctx.core), end_price: bi.get_end_val(&ctx.core), is_up: bi.is_up(), is_sure: bi.is_sure })
    }).collect();
    let zss = ctx.core.bzs.iter().enumerate().filter_map(|(idx, zs)| Some(ZsOut { idx, begin_time: ctx.core.klus.get(zs.begin_klu_id)?.time, end_time: ctx.core.klus.get(zs.end_klu_id)?.time, low: zs.low, high: zs.high, is_sure: zs.is_sure })).collect();
    let bsps = engine.get_bsp_list().into_iter().chain(engine.get_seg_bsp_list()).filter_map(|bsp| Some(BspOut { time: ctx.core.klus.get(bsp.klu_idx)?.time, price: ctx.core.klus.get(bsp.klu_idx)?.close, is_buy: bsp.is_buy, is_segment: bsp.is_segbsp, kind: bsp.type2str() })).collect();
    ResultOut { symbol: symbol.into(), resolution: resolution.into(), version, bars: bars.values().cloned().collect(), bis, zss, bsps }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut tv_ws_url = env::var("TV_WS_URL").unwrap_or_else(|_| "ws://127.0.0.1:8080".into());
    if let Ok(token) = env::var("TV_WS_TOKEN") {
        let separator = if tv_ws_url.contains('?') { '&' } else { '?' };
        tv_ws_url = format!("{tv_ws_url}{separator}token={token}");
    }
    let max_history = env::var("REALTIME_MAX_HISTORY").ok().and_then(|v| v.parse().ok()).unwrap_or(1000usize).clamp(1, 5000);
    let addr: SocketAddr = env::var("REALTIME_BIND").unwrap_or_else(|_| "127.0.0.1:8003".into()).parse()?;
    let state = AppState { tv_ws_url, max_history };
    let app = Router::new().route("/health", get(health)).route("/ws/chan/realtime", get(stream)).with_state(state);
    let listener = TcpListener::bind(addr).await?;
    println!("realtime Chan service listening on {addr}");
    axum::serve(listener, app).await?;
    Ok(())
}
