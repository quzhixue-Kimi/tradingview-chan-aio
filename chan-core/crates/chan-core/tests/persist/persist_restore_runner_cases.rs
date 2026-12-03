// 覆盖持久化恢复 runner 的案例驱动测试
use ::chan_core as chan_core_public;
use std::io::Cursor;

#[allow(unused_imports)]
mod chan_core {
    pub use super::chan_core_public::common;
    pub use super::chan_core_public::common::*;
    pub use super::chan_core_public::config;
    pub use super::chan_core_public::config::*;
    pub use super::chan_core_public::domain;
    pub use super::chan_core_public::domain::*;
    pub use super::chan_core_public::engine::ChanEngine;
    pub use super::chan_core_public::internal::engine::*;
    pub use super::chan_core_public::internal::persist::*;
    pub use super::chan_core_public::internal::pipeline;
    pub use super::chan_core_public::internal::pipeline::bar_generator;
    pub use super::chan_core_public::internal::pipeline::bar_generator::BarData;
    pub use super::chan_core_public::internal::pipeline::*;
    pub use super::chan_core_public::multi_chan::*;
    pub use super::chan_core_public::prelude;
}

use chan_core::prelude::*;
use chan_core::{BarData, ChanError, ErrCode, RestoreError};
use chrono::{TimeZone, Utc};

/// 构造指定序号的基础 bar（用于持久化回放测试）
fn make_bar(idx: usize) -> BarData {
    let dt = Utc.timestamp_opt((idx as i64) * 60, 0).unwrap();
    let base = 100.0 + idx as f64;
    BarData::new(dt, base, base + 1.0, base - 1.0, base + 0.5, 10.0)
}

/// 构建多周期引擎实例
fn build_multi(freqs: &[CFreq], base: CFreq, config: &ChanConfig) -> CMultiChan {
    let mut builder = CMultiChanBuilder::new(base);
    for freq in freqs {
        builder = builder.with_level(*freq, config.clone());
    }
    builder.build().expect("build multi")
}

/// 比较各周期快照是否一致
fn compare_snapshots(
    baseline: &mut CMultiChan,
    restored: &mut CMultiChan,
    freqs: &[CFreq],
) -> Result<()> {
    for freq in freqs {
        let lhs = baseline
            .get_engine_mut_by_freq(freq)
            .expect("baseline engine missing")
            .capture_snapshot();
        let rhs = restored
            .get_engine_mut_by_freq(freq)
            .expect("restored engine missing")
            .capture_snapshot();
        if let Some(diff) = lhs.diff(&rhs) {
            return Err(ChanError::Common(
                ErrCode::CommonError,
                format!("freq {} snapshot diff: {}", freq, diff),
            ));
        }
    }
    Ok(())
}

#[test]
fn persist_restore_multi_checkpoints() {
    let freqs = vec![CFreq::parse("1m").unwrap(), CFreq::parse("5m").unwrap()];
    let base = freqs[0];
    let config = ChanConfig::default();

    let bars: Vec<_> = (0..120).map(make_bar).collect();
    let checkpoints = [20usize, 60, 90];

    for &cp in &checkpoints {
        let mut baseline = build_multi(&freqs, base, &config);
        let mut working = build_multi(&freqs, base, &config);

        for (i, bar) in bars.iter().enumerate() {
            baseline.push_bar(bar).unwrap();
            if i < cp {
                working.push_bar(bar).unwrap();
            }
        }

        let snapshot = working.persist_state_to_bytes().unwrap();
        let mut restored = CMultiChan::restore_state(Cursor::new(snapshot), None).unwrap();

        for bar in bars.iter().skip(cp) {
            restored.push_bar(bar).unwrap();
        }

        compare_snapshots(&mut baseline, &mut restored, &freqs).unwrap();
    }
}

#[test]
fn restore_state_over_start_override_should_fail() {
    let freqs = vec![CFreq::parse("1m").unwrap()];
    let base = freqs[0];
    let config = ChanConfig::default();
    let mut working = build_multi(&freqs, base, &config);

    for bar in (0..10).map(make_bar) {
        working.push_bar(&bar).unwrap();
    }
    let snapshot = working.persist_state_to_bytes().unwrap();

    let err = CMultiChan::restore_state(Cursor::new(snapshot), Some(20)).unwrap_err();
    match err {
        RestoreError::StartOverrideBeyondSnapshot {
            override_target,
            snapshot_last_bar,
        } => {
            assert_eq!(override_target, 20);
            assert!(snapshot_last_bar < 20);
        }
        other => panic!("unexpected error: {:?}", other),
    }
}

#[test]
fn restore_state_version_mismatch_should_fail() {
    let freqs = vec![CFreq::parse("1m").unwrap()];
    let base = freqs[0];
    let config = ChanConfig::default();
    let mut working = build_multi(&freqs, base, &config);

    for bar in (0..5).map(make_bar) {
        working.push_bar(&bar).unwrap();
    }
    let bytes = working.persist_state_to_bytes().unwrap();
    let mut mutated = bytes.clone();
    // meta.version 位于前 4 字节（u32，小端）
    if mutated.len() >= 4 {
        let mut ver_bytes = [0u8; 4];
        ver_bytes.copy_from_slice(&mutated[0..4]);
        let v = u32::from_le_bytes(ver_bytes);
        let new_v = v.wrapping_add(1);
        mutated[0..4].copy_from_slice(&new_v.to_le_bytes());
    }

    let err = CMultiChan::restore_state(Cursor::new(mutated), None).unwrap_err();
    match err {
        RestoreError::VersionMismatch {
            snapshot_version,
            current_version,
        } => assert_ne!(snapshot_version, current_version),
        other => panic!("unexpected error: {:?}", other),
    }
}
