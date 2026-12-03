use anyhow::{Context, Result, bail};
use chan_core::{
    BarData, ChanConfig, ChanEngine,
    common::{BSPointType, CFreq, TrendType},
    domain::{BspInfo, KLineUnit},
};
use chrono::NaiveDateTime;
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::{fs::File, path::PathBuf, str::FromStr};

#[derive(Debug)]
struct InputBar {
    time: String,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
    volume: Option<f64>,
}

#[derive(Debug, Serialize)]
struct OutputBsp {
    bar_time: String,
    klu_idx: usize,
    bsp_type: String,
    is_buy: bool,
    types: Vec<String>,
    indicators: Map<String, Value>,
}

fn parse_args() -> Result<(PathBuf, PathBuf, PathBuf)> {
    let mut bars = None;
    let mut config = None;
    let mut output = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bars" => bars = args.next().map(PathBuf::from),
            "--config" => config = args.next().map(PathBuf::from),
            "--output" => output = args.next().map(PathBuf::from),
            _ => bail!("unknown argument: {arg}"),
        }
    }
    Ok((
        bars.context("--bars is required")?,
        config.context("--config is required")?,
        output.context("--output is required")?,
    ))
}

fn parse_json_string(raw: &str, pos: &mut usize) -> Result<String> {
    while raw
        .as_bytes()
        .get(*pos)
        .is_some_and(|b| b.is_ascii_whitespace())
    {
        *pos += 1;
    }
    if raw.as_bytes().get(*pos) != Some(&b'"') {
        bail!("expected JSON string at byte {}", *pos);
    }
    let start = *pos;
    *pos += 1;
    let mut escaped = false;
    while *pos < raw.len() {
        let b = raw.as_bytes()[*pos];
        *pos += 1;
        if escaped {
            escaped = false;
        } else if b == b'\\' {
            escaped = true;
        } else if b == b'"' {
            return serde_json::from_str(&raw[start..*pos]).context("parse JSON string");
        }
    }
    bail!("unterminated JSON string at byte {}", start)
}

fn parse_json_number_as_python_float(raw: &str, pos: &mut usize) -> Result<f64> {
    while raw
        .as_bytes()
        .get(*pos)
        .is_some_and(|b| b.is_ascii_whitespace())
    {
        *pos += 1;
    }
    let start = *pos;
    while let Some(b) = raw.as_bytes().get(*pos) {
        if b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'.' | b'e' | b'E') {
            *pos += 1;
        } else {
            break;
        }
    }
    if start == *pos {
        bail!("expected JSON number at byte {}", start);
    }
    f64::from_str(&raw[start..*pos]).with_context(|| format!("parse number {}", &raw[start..*pos]))
}

fn skip_json_value(raw: &str, pos: &mut usize) -> Result<()> {
    while raw
        .as_bytes()
        .get(*pos)
        .is_some_and(|b| b.is_ascii_whitespace())
    {
        *pos += 1;
    }
    match raw.as_bytes().get(*pos) {
        Some(b'"') => {
            let _ = parse_json_string(raw, pos)?;
        }
        Some(b'{') | Some(b'[') => {
            let open = raw.as_bytes()[*pos];
            let close = if open == b'{' { b'}' } else { b']' };
            *pos += 1;
            loop {
                while raw
                    .as_bytes()
                    .get(*pos)
                    .is_some_and(|b| b.is_ascii_whitespace())
                {
                    *pos += 1;
                }
                if raw.as_bytes().get(*pos) == Some(&close) {
                    *pos += 1;
                    break;
                }
                if open == b'{' {
                    let _ = parse_json_string(raw, pos)?;
                    while raw
                        .as_bytes()
                        .get(*pos)
                        .is_some_and(|b| b.is_ascii_whitespace())
                    {
                        *pos += 1;
                    }
                    if raw.as_bytes().get(*pos) != Some(&b':') {
                        bail!("expected object colon at byte {}", *pos);
                    }
                    *pos += 1;
                }
                skip_json_value(raw, pos)?;
                while raw
                    .as_bytes()
                    .get(*pos)
                    .is_some_and(|b| b.is_ascii_whitespace())
                {
                    *pos += 1;
                }
                match raw.as_bytes().get(*pos) {
                    Some(b',') => *pos += 1,
                    Some(b) if *b == close => {
                        *pos += 1;
                        break;
                    }
                    _ => bail!("expected comma or close delimiter at byte {}", *pos),
                }
            }
        }
        Some(b't') if raw[*pos..].starts_with("true") => *pos += 4,
        Some(b'f') if raw[*pos..].starts_with("false") => *pos += 5,
        Some(b'n') if raw[*pos..].starts_with("null") => *pos += 4,
        Some(_) => {
            let _ = parse_json_number_as_python_float(raw, pos)?;
        }
        None => bail!("unexpected end of JSON"),
    }
    Ok(())
}

fn parse_bars_python_float(path: &PathBuf) -> Result<Vec<InputBar>> {
    let raw = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    let mut pos = 0;
    while raw
        .as_bytes()
        .get(pos)
        .is_some_and(|b| b.is_ascii_whitespace())
    {
        pos += 1;
    }
    if raw.as_bytes().get(pos) != Some(&b'[') {
        bail!("bars JSON must be an array");
    }
    pos += 1;
    let mut bars = Vec::new();
    loop {
        while raw
            .as_bytes()
            .get(pos)
            .is_some_and(|b| b.is_ascii_whitespace())
        {
            pos += 1;
        }
        if raw.as_bytes().get(pos) == Some(&b']') {
            break;
        }
        if raw.as_bytes().get(pos) != Some(&b'{') {
            bail!("expected bar object at byte {}", pos);
        }
        pos += 1;
        let mut time = None;
        let mut open = None;
        let mut high = None;
        let mut low = None;
        let mut close = None;
        let mut volume = None;

        loop {
            while raw
                .as_bytes()
                .get(pos)
                .is_some_and(|b| b.is_ascii_whitespace())
            {
                pos += 1;
            }
            if raw.as_bytes().get(pos) == Some(&b'}') {
                pos += 1;
                break;
            }
            let key = parse_json_string(&raw, &mut pos)?;
            while raw
                .as_bytes()
                .get(pos)
                .is_some_and(|b| b.is_ascii_whitespace())
            {
                pos += 1;
            }
            if raw.as_bytes().get(pos) != Some(&b':') {
                bail!("expected colon after key {key}");
            }
            pos += 1;
            match key.as_str() {
                "time" => time = Some(parse_json_string(&raw, &mut pos)?),
                "open" => open = Some(parse_json_number_as_python_float(&raw, &mut pos)?),
                "high" => high = Some(parse_json_number_as_python_float(&raw, &mut pos)?),
                "low" => low = Some(parse_json_number_as_python_float(&raw, &mut pos)?),
                "close" => close = Some(parse_json_number_as_python_float(&raw, &mut pos)?),
                "volume" => volume = Some(parse_json_number_as_python_float(&raw, &mut pos)?),
                _ => skip_json_value(&raw, &mut pos)?,
            }
            while raw
                .as_bytes()
                .get(pos)
                .is_some_and(|b| b.is_ascii_whitespace())
            {
                pos += 1;
            }
            match raw.as_bytes().get(pos) {
                Some(b',') => pos += 1,
                Some(b'}') => {
                    pos += 1;
                    break;
                }
                _ => bail!("expected comma or object end at byte {}", pos),
            }
        }

        bars.push(InputBar {
            time: time.context("bar.time missing")?,
            open: open.context("bar.open missing")?,
            high: high.context("bar.high missing")?,
            low: low.context("bar.low missing")?,
            close: close.context("bar.close missing")?,
            volume,
        });

        while raw
            .as_bytes()
            .get(pos)
            .is_some_and(|b| b.is_ascii_whitespace())
        {
            pos += 1;
        }
        match raw.as_bytes().get(pos) {
            Some(b',') => pos += 1,
            Some(b']') => break,
            _ => bail!("expected comma or array end at byte {}", pos),
        }
    }
    Ok(bars)
}

fn type_label(bs_type: BSPointType) -> &'static str {
    bs_type.value()
}

fn first_type_label(info: &BspInfo) -> String {
    info.types
        .first()
        .map(|bs_type| {
            let prefix = if info.is_buy { "b" } else { "s" };
            format!("{prefix}{}", type_label(bs_type))
        })
        .unwrap_or_default()
}

fn indicators_for_klu(klu: &KLineUnit) -> Map<String, Value> {
    let mut indicators = Map::new();

    if let Some(rsi) = klu.metrics.rsi {
        indicators.insert("rsi".to_string(), json!(rsi));
    }
    if let Some(macd) = klu.metrics.macd {
        indicators.insert("macd_dif".to_string(), json!(macd.dif));
        indicators.insert("macd_dea".to_string(), json!(macd.dea));
        indicators.insert("macd_macd".to_string(), json!(macd.macd));
    }
    if let Some(kdj) = klu.metrics.kdj {
        indicators.insert("kdj_k".to_string(), json!(kdj.k));
        indicators.insert("kdj_d".to_string(), json!(kdj.d));
        indicators.insert("kdj_j".to_string(), json!(kdj.j));
    }
    if let Some(boll) = klu.metrics.boll {
        indicators.insert("boll_up".to_string(), json!(boll.up));
        indicators.insert("boll_mid".to_string(), json!(boll.mid));
        indicators.insert("boll_down".to_string(), json!(boll.down));
    }

    for period in [5, 10, 20, 60] {
        let mean = klu
            .metrics
            .trend
            .get(&TrendType::Mean)
            .and_then(|values| values.get(&period))
            .copied()
            .unwrap_or(0.0);
        indicators.insert(format!("trend_mean_{period}"), json!(mean));
    }
    for period in [5, 10, 20, 60] {
        let max = klu
            .metrics
            .trend
            .get(&TrendType::Max)
            .and_then(|values| values.get(&period))
            .copied()
            .unwrap_or(0.0);
        indicators.insert(format!("trend_max_{period}"), json!(max));
    }
    for period in [5, 10, 20, 60] {
        let min = klu
            .metrics
            .trend
            .get(&TrendType::Min)
            .and_then(|values| values.get(&period))
            .copied()
            .unwrap_or(0.0);
        indicators.insert(format!("trend_min_{period}"), json!(min));
    }

    indicators
}

fn output_bsp(info: BspInfo, engine: &ChanEngine, bar_time: String) -> Result<OutputBsp> {
    let klu = engine
        .context()
        .klus
        .get(info.klu_idx)
        .with_context(|| format!("missing KLineUnit for BSP klu_idx={}", info.klu_idx))?;
    Ok(OutputBsp {
        bar_time,
        klu_idx: info.klu_idx,
        bsp_type: first_type_label(&info),
        is_buy: info.is_buy,
        types: info
            .types
            .iter()
            .map(|bs_type| type_label(bs_type).to_string())
            .collect(),
        indicators: indicators_for_klu(klu),
    })
}

fn main() -> Result<()> {
    let (bars_path, config_path, output_path) = parse_args()?;
    let bars = parse_bars_python_float(&bars_path)?;
    let config = ChanConfig::from_path(&config_path)
        .with_context(|| format!("load {}", config_path.display()))?;
    let mut engine = ChanEngine::new(config);
    let mut previous_latest_key: Option<(usize, String, bool, Vec<BSPointType>)> = None;
    let mut output = Vec::new();

    for bar in bars.iter() {
        let dt = NaiveDateTime::parse_from_str(&bar.time, "%Y-%m-%d %H:%M:%S")
            .with_context(|| format!("parse bar time {}", bar.time))?
            .and_utc();
        let input_bar = BarData::new(
            dt,
            bar.open,
            bar.high,
            bar.low,
            bar.close,
            bar.volume.unwrap_or(0.0),
        );
        engine.push_bar(CFreq::parse("15m")?, &input_bar)?;

        if let Some(info) = engine.latest_bsp() {
            let key = (
                info.klu_idx,
                first_type_label(&info),
                info.is_buy,
                info.types.to_vec(),
            );
            if previous_latest_key.as_ref() != Some(&key) {
                output.push(output_bsp(info, &engine, bar.time.clone())?);
                previous_latest_key = Some(key);
            }
        }
    }

    serde_json::to_writer_pretty(
        File::create(&output_path).with_context(|| format!("create {}", output_path.display()))?,
        &output,
    )?;
    Ok(())
}
