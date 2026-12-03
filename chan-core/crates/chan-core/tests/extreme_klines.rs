use chan_core::common::CFreq;
use chan_core::{BarData, CMultiChan, ChanConfig, ChanEngine};
use chrono::{NaiveDateTime, TimeZone, Utc};
use serde_json::{Value, json};
use std::{fs, io::Cursor};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn config(ratio: f64) -> ChanConfig {
    let mut config = ChanConfig::default();
    config.global_config.trigger_step = true;
    config.global_config.max_klc_range_ratio = ratio;
    config.bi_config.is_strict = false;
    config
}

fn bar(index: usize, high: f64, low: f64) -> BarData {
    BarData::new(
        Utc.timestamp_opt(1_700_000_000 + index as i64 * 60, 0)
            .unwrap(),
        (high + low) / 2.0,
        high,
        low,
        (high + low) / 2.0,
        0.0,
    )
}

fn wave_bars() -> Vec<BarData> {
    (0..560)
        .map(|i| {
            if i == 160 {
                return bar(i, 1000.0, 1.0);
            }
            let x = i as f64;
            let center = 100.0
                + (x * std::f64::consts::PI / 7.0).sin()
                    * (3.0 + (x * std::f64::consts::PI / 71.0).sin() * 2.0)
                + (x * std::f64::consts::PI / 47.0).sin() * 6.0;
            bar(i, center + 0.1, center - 0.1)
        })
        .collect()
}

#[test]
fn extreme_bar_releases_hundreds_of_following_bars_and_bis() -> TestResult {
    let freq = CFreq::parse("1m")?;
    let mut active = ChanEngine::new(config(100.0));
    let bars = wave_bars();
    let mut bis_before = 0;
    let mut klcs_before = 0;
    let mut segs_before = 0;
    for (index, input) in bars.iter().enumerate() {
        active.push_bar(freq, input)?;
        if index == 159 {
            bis_before = active.context().bis.len();
            klcs_before = active.context().klcs.len();
            segs_before = active.context().segs.len();
        }
    }
    assert!(active.context().klcs.iter().any(|klc| klc.is_extreme));
    assert!(active.context().bis.len() > bis_before + 8);
    assert!(active.context().klcs.len() > klcs_before + 200);
    assert!(active.context().segs.len() > segs_before);
    Ok(())
}

#[test]
fn containing_giant_does_not_absorb_hundreds_of_rising_bars() -> TestResult {
    let freq = CFreq::parse("1m")?;
    let mut active = ChanEngine::new(config(100.0));
    let mut disabled = ChanEngine::new(config(0.0));
    for index in 0..401 {
        let input = if index == 0 {
            bar(index, 1000.0, 1.0)
        } else {
            let center = 100.0 + index as f64 * 0.1;
            bar(index, center + 0.01, center - 0.01)
        };
        active.push_bar(freq, &input)?;
        disabled.push_bar(freq, &input)?;
    }
    assert_eq!(disabled.context().klcs.len(), 1);
    assert_eq!(active.context().klcs.len(), 401);
    assert!(active.context().klcs[0].is_extreme);
    Ok(())
}

#[test]
fn ordinary_bars_match_when_extension_is_enabled_but_not_triggered() -> TestResult {
    let freq = CFreq::parse("1m")?;
    let mut active = ChanEngine::new(config(100.0));
    let mut disabled = ChanEngine::new(config(0.0));
    for (index, input) in wave_bars().iter().enumerate() {
        if index == 160 {
            continue;
        }
        active.push_bar(freq, input)?;
        disabled.push_bar(freq, input)?;
        assert!(!active.context().klcs.iter().any(|klc| klc.is_extreme));
        assert_eq!(
            serde_json::to_value(active.capture_snapshot())?,
            serde_json::to_value(disabled.capture_snapshot())?
        );
    }
    Ok(())
}

#[test]
fn incremental_restore_removes_then_replays_extreme_mark() -> TestResult {
    let freq = CFreq::parse("1m")?;
    let mut engine = ChanEngine::new(config(100.0));
    engine.push_bar(freq, &bar(0, 210.0, 10.0))?;
    let before = engine.capture_snapshot();
    assert!(!engine.context().klcs[0].is_extreme);
    engine.push_bar(freq, &bar(1, 111.0, 110.0))?;
    assert!(engine.context().klcs[0].is_extreme);
    let after = serde_json::to_value(engine.capture_snapshot())?;
    engine.restore_snapshot(&before);
    assert_eq!(engine.context().klcs.len(), 1);
    assert!(!engine.context().klcs[0].is_extreme);
    engine.push_bar(freq, &bar(1, 111.0, 110.0))?;
    assert_eq!(serde_json::to_value(engine.capture_snapshot())?, after);
    Ok(())
}

fn multi(ratio: f64, freqs: &[CFreq]) -> Result<CMultiChan, Box<dyn std::error::Error>> {
    Ok(CMultiChan::builder(freqs[0])
        .with_shared_config(freqs.iter().copied(), config(ratio))
        .enable_auto_snapshot(true)
        .with_timeline_stride(16)
        .build()?)
}

fn contexts(multi: &CMultiChan, freqs: &[CFreq]) -> Result<Vec<Value>, Box<dyn std::error::Error>> {
    freqs
        .iter()
        .map(|freq| {
            Ok(serde_json::to_value(
                multi.get_engine_by_freq(freq).unwrap().context(),
            )?)
        })
        .collect()
}

fn resume_matches(bars: &[BarData], freqs: &[CFreq], ratio: f64, checkpoint: usize) -> TestResult {
    let mut uninterrupted = multi(ratio, freqs)?;
    for input in &bars[..checkpoint] {
        uninterrupted.push_bar(input)?;
    }
    let mut bytes = Vec::new();
    uninterrupted.persist_state(&mut bytes)?;
    let mut resumed = CMultiChan::restore_state(Cursor::new(bytes), None)?;
    assert_eq!(contexts(&uninterrupted, freqs)?, contexts(&resumed, freqs)?);
    for (index, input) in bars[checkpoint..].iter().enumerate() {
        uninterrupted.push_bar(input)?;
        resumed.push_bar(input)?;
        if index % 16 == 0 {
            assert_eq!(
                contexts(&uninterrupted, freqs)?,
                contexts(&resumed, freqs)?,
                "resume mismatch at offset {index}"
            );
        }
    }
    assert_eq!(contexts(&uninterrupted, freqs)?, contexts(&resumed, freqs)?);
    Ok(())
}

#[test]
fn persistence_resumes_extreme_multi_timeframe_state() -> TestResult {
    let freqs = CFreq::from_str_list("1m,5m,15m")?;
    let bars = wave_bars();
    // Persist during the shock and during the following oscillations, including
    // provisional parent bars, so future processing must restore all flags.
    for checkpoint in [161, 174, 301] {
        resume_matches(&bars, &freqs, 100.0, checkpoint)?;
    }
    Ok(())
}

#[test]
fn usdchf_bid_ask_window_and_resume() -> TestResult {
    let input_path = std::env::var("CHAN_EXTREME_CSV")
        .expect("run local/check.py to prepare the registered USDCHF fixture");
    let rows = csv::Reader::from_path(input_path)?
        .records()
        .collect::<Result<Vec<_>, _>>()?;
    let mut measured = Vec::new();
    for (side, offset) in [("bid", 1), ("ask", 5)] {
        let mut bars = Vec::new();
        for row in &rows {
            let dt = NaiveDateTime::parse_from_str(&row[0], "%Y-%m-%d %H:%M:%S")?.and_utc();
            // Source volume is absent; zero is only a placeholder for this OHLC
            // structure test. No volume metric or trading conclusion is tested.
            bars.push(BarData::new(
                dt,
                row[offset].parse()?,
                row[offset + 1].parse()?,
                row[offset + 2].parse()?,
                row[offset + 3].parse()?,
                0.0,
            ));
        }
        assert!(!bars.is_empty());
        for ratio in [0.0, 100.0] {
            let freq = CFreq::parse("15m")?;
            let mut engine = ChanEngine::new(config(ratio));
            for input in &bars {
                engine.push_bar(freq, input)?;
            }
            let ctx = engine.context();
            for klu in &ctx.klus {
                let parent = &ctx.klcs[klu.parent_klc_idx.expect("KLU parent")];
                assert!(parent.klu_start_idx <= klu.idx && klu.idx <= parent.klu_end_idx);
            }
            measured.push(json!({"side":side, "ratio":ratio, "bars":bars.len(),
                "extreme_klcs":ctx.klcs.iter().filter(|klc|klc.is_extreme).count(),
                "klcs":ctx.klcs.len(), "bis":ctx.bis.len(), "segments":ctx.segs.len(),
                "bsps":engine.get_bsp_list().len()}));
            let freqs = CFreq::from_str_list("15m,1h")?;
            resume_matches(&bars, &freqs, ratio, bars.len() / 2)?;
        }
    }
    let path = std::env::var("CHAN_EXTREME_METRICS").expect("metrics artifact path");
    fs::write(path, serde_json::to_vec_pretty(&measured)?)?;
    Ok(())
}
