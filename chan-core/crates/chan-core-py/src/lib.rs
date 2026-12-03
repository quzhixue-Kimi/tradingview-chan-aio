#![allow(non_snake_case)]
use std::collections::HashMap;

use chan_core::common::{BSPointType, CFreq, ChanError, KLineType, MACDAlgo, TrendType};
use chan_core::config::{
    BiAlgo, ChanConfig, ConfigFormat, ConfigLoader, DefaultConfigLoader, LeftSegMethod, SegAlgo,
    ZSAlgo, ZSCombineMode,
};
use chan_core::domain::structs::{BspInfo, CBi, CSeg, CZS, KLineUnit};
use chan_core::domain::Element;
use chan_core::engine::ChanEngine;
use chan_core::multi_chan::{CMultiChan, CMultiChanBuilder};
use chan_core::{BarData, BarGenerator};
use chan_core::internal::engine::ChanEngineInternalExt;

use chrono::{DateTime, TimeZone, Utc};
use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyDict;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn chan_error_to_py(err: ChanError) -> PyErr {
    PyRuntimeError::new_err(err.to_string())
}

fn dt_to_py(py: Python<'_>, dt: &DateTime<Utc>) -> PyResult<Py<PyAny>> {
    Ok(dt.into_pyobject(py)?.unbind().into_any())
}

fn py_dt_to_utc(py_dt: &Bound<'_, PyAny>) -> PyResult<DateTime<Utc>> {
    if py_dt.getattr("tzinfo")?.is_none() || py_dt.call_method0("utcoffset")?.is_none() {
        return Err(PyValueError::new_err("timezone-aware datetime required"));
    }
    Ok(py_dt.extract::<DateTime<chrono::FixedOffset>>()?.with_timezone(&Utc))
}

fn validate_bar(o: f64, h: f64, l: f64, c: f64, v: f64) -> PyResult<()> {
    if ![o,h,l,c,v].iter().all(|x| x.is_finite()) || v < 0.0 || h < l || h < o.max(c) || l > o.min(c) {
        return Err(PyValueError::new_err("invalid OHLCV: finite prices, high>=open/close>=low, volume>=0 required"));
    }
    Ok(())
}

fn checked_on_bar(engine: &mut ChanEngine, klu: &KLineUnit) -> PyResult<()> {
    if Utc.timestamp_millis_opt(klu.time).single().is_none() {
        return Err(PyValueError::new_err("timestamp outside supported UTC range"));
    }
    let ctx = engine.context();
    if klu.idx != ctx.kline_units_len() || ctx.klus.last().is_some_and(|last| last.time >= klu.time) {
        return Err(PyValueError::new_err("contiguous index and strictly increasing time required"));
    }
    engine.on_bar(klu).map_err(chan_error_to_py)
}

// ---------------------------------------------------------------------------
// PyBarData
// ---------------------------------------------------------------------------

#[pyclass(name = "BarData", module = "chan_core_py")]
#[derive(Clone)]
struct PyBarData {
    inner: BarData,
}

#[pymethods]
impl PyBarData {
    #[new]
    #[pyo3(signature = (dt, open, high, low, close, volume=0.0))]
    fn new(dt: Bound<'_, PyAny>, open: f64, high: f64, low: f64, close: f64, volume: f64) -> PyResult<Self> {
        validate_bar(open, high, low, close, volume)?;
        let dt = py_dt_to_utc(&dt)?;
        Ok(PyBarData {
            inner: BarData::new(dt, open, high, low, close, volume),
        })
    }

    #[getter]
    fn dt(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        dt_to_py(py, &self.inner.dt)
    }

    #[getter]
    fn open(&self) -> f64 { self.inner.open }

    #[getter]
    fn high(&self) -> f64 { self.inner.high }

    #[getter]
    fn low(&self) -> f64 { self.inner.low }

    #[getter]
    fn close(&self) -> f64 { self.inner.close }

    #[getter]
    fn volume(&self) -> f64 { self.inner.volume }

    fn __repr__(&self) -> String {
        format!(
            "BarData(open={}, high={}, low={}, close={}, volume={})",
            self.inner.open, self.inner.high, self.inner.low, self.inner.close, self.inner.volume
        )
    }
}

impl From<BarData> for PyBarData {
    fn from(inner: BarData) -> Self {
        PyBarData { inner }
    }
}

// ---------------------------------------------------------------------------
// PyKLineUnit — K-line unit wrapper
// ---------------------------------------------------------------------------

#[pyclass(name = "KLineUnit", module = "chan_core_py")]
#[derive(Clone)]
struct PyKLineUnit {
    inner: KLineUnit,
}

#[pymethods]
impl PyKLineUnit {
    #[new]
    #[pyo3(signature = (idx, freq, timestamp_ms, open, high, low, close, volume=0.0, autofix=false))]
    fn new(
        idx: usize,
        freq: &PyCFreq,
        timestamp_ms: i64,
        open: f64,
        high: f64,
        low: f64,
        close: f64,
        volume: f64,
        autofix: bool,
    ) -> PyResult<Self> {
        let trade_info = chan_core::domain::structs::TradeInfo::with_volume(volume);
        validate_bar(open, high, low, close, volume)?;
        if autofix { return Err(PyValueError::new_err("autofix is disabled; provide validated OHLC")); }
        let klu = KLineUnit::new(idx, freq.inner, timestamp_ms, open, high, low, close, Some(trade_info), autofix)
            .map_err(chan_error_to_py)?;
        Ok(PyKLineUnit { inner: klu })
    }

    #[getter]
    fn idx(&self) -> usize { self.inner.idx }

    #[getter]
    fn time(&self) -> i64 { self.inner.time }

    #[getter]
    fn open(&self) -> f64 { self.inner.open }

    #[getter]
    fn high(&self) -> f64 { self.inner.high }

    #[getter]
    fn low(&self) -> f64 { self.inner.low }

    #[getter]
    fn close(&self) -> f64 { self.inner.close }

    #[getter]
    fn volume(&self) -> Option<f64> { self.inner.trade_info.volume() }

    fn get_parent_klc_idx(&self) -> Option<usize> {
        self.inner.get_parent_klc_idx()
    }

    fn __repr__(&self) -> String {
        format!(
            "KLineUnit(idx={}, time={}, open={}, high={}, low={}, close={})",
            self.inner.idx, self.inner.time, self.inner.open, self.inner.high, self.inner.low, self.inner.close
        )
    }
}

// ---------------------------------------------------------------------------
// PyCFreq
// ---------------------------------------------------------------------------

#[pyclass(from_py_object, name = "CFreq", module = "chan_core_py")]
#[derive(Clone, Copy)]
struct PyCFreq {
    inner: CFreq,
}

#[pymethods]
impl PyCFreq {
    #[new]
    fn py_new(seconds: u32) -> PyResult<Self> {
        if seconds == 0 { return Err(PyValueError::new_err("frequency must be positive")); }
        Ok(PyCFreq { inner: CFreq::new(seconds) })
    }

    #[staticmethod]
    fn parse(s: &str) -> PyResult<Self> {
        let freq = CFreq::parse(s).map_err(chan_error_to_py)?;
        Ok(PyCFreq { inner: freq })
    }

    #[staticmethod]
    fn from_str_list(s: &str) -> PyResult<Vec<PyCFreq>> {
        let freqs = CFreq::from_str_list(s).map_err(chan_error_to_py)?;
        Ok(freqs.into_iter().map(|f| PyCFreq { inner: f }).collect())
    }

    #[staticmethod]
    fn from_kl_type(kl_type: &str) -> PyResult<Self> {
        let kt = match kl_type {
            "Min1" | "1m" => KLineType::Min1,
            "Min3" | "3m" => KLineType::Min3,
            "Min5" | "5m" => KLineType::Min5,
            "Min15" | "15m" => KLineType::Min15,
            "Min30" | "30m" => KLineType::Min30,
            "Min60" | "60m" | "1h" => KLineType::Min60,
            "Hour4" | "4h" => KLineType::Hour4,
            "Day" | "1d" => KLineType::Day,
            _ => return Err(PyValueError::new_err(format!("unknown KLineType: {}", kl_type))),
        };
        Ok(PyCFreq { inner: CFreq::from_kl_type(kt) })
    }

    #[getter]
    fn seconds(&self) -> u32 {
        self.inner.to_seconds()
    }

    fn __repr__(&self) -> String {
        self.inner.to_string()
    }

    fn __eq__(&self, other: &PyCFreq) -> bool {
        self.inner == other.inner
    }

    fn __hash__(&self) -> u64 {
        self.inner.to_seconds() as u64
    }
}

// ---------------------------------------------------------------------------
// PyBSPointType — buy/sell point type enum
// ---------------------------------------------------------------------------

#[pyclass(name = "BSPointType", module = "chan_core_py")]
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct PyBSPointType {
    inner: BSPointType,
}

#[pymethods]
impl PyBSPointType {
    #[classattr]
    fn T1() -> Self { PyBSPointType { inner: BSPointType::T1 } }

    #[classattr]
    fn T1P() -> Self { PyBSPointType { inner: BSPointType::T1P } }

    #[classattr]
    fn T2() -> Self { PyBSPointType { inner: BSPointType::T2 } }

    #[classattr]
    fn T2S() -> Self { PyBSPointType { inner: BSPointType::T2S } }

    #[classattr]
    fn T3A() -> Self { PyBSPointType { inner: BSPointType::T3A } }

    #[classattr]
    fn T3B() -> Self { PyBSPointType { inner: BSPointType::T3B } }

    #[classattr]
    fn VARIANTS() -> Vec<PyBSPointType> {
        BSPointType::VARIANTS.iter().map(|t| PyBSPointType { inner: *t }).collect()
    }

    fn value(&self) -> &'static str {
        self.inner.value()
    }

    fn __repr__(&self) -> String {
        format!("BSPointType.{}", self.inner.value().to_uppercase())
    }

    fn __eq__(&self, other: &PyBSPointType) -> bool {
        self.inner == other.inner
    }

    fn __hash__(&self) -> u64 {
        self.inner.as_index() as u64
    }
}

// ---------------------------------------------------------------------------
// PyChanConfig
// ---------------------------------------------------------------------------

#[pyclass(from_py_object, name = "ChanConfig", module = "chan_core_py")]
#[derive(Clone)]
struct PyChanConfig {
    inner: ChanConfig,
}

#[pymethods]
impl PyChanConfig {
    #[new]
    fn new() -> Self {
        PyChanConfig { inner: ChanConfig::default() }
    }

    #[staticmethod]
    fn default() -> Self {
        Self::new()
    }

    #[staticmethod]
    fn from_path(path: &str) -> PyResult<Self> {
        let config = ChanConfig::from_path(path).map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok(PyChanConfig { inner: config })
    }

    #[staticmethod]
    fn from_chan_configs_yaml(path: &str, config_name: &str) -> PyResult<Self> {
        let config = ChanConfig::from_chan_configs_yaml(path, config_name)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok(PyChanConfig { inner: config })
    }

    /// Serialize config to YAML string.
    fn to_yaml(&self) -> PyResult<String> {
        self.inner
            .save_to_str(ConfigFormat::Yaml)
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Serialize config to JSON string.
    fn to_json(&self) -> PyResult<String> {
        self.inner
            .save_to_str(ConfigFormat::Json)
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Serialize config to TOML string.
    fn to_toml(&self) -> PyResult<String> {
        self.inner
            .save_to_str(ConfigFormat::Toml)
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Deserialize config from YAML string.
    #[staticmethod]
    fn from_yaml(s: &str) -> PyResult<Self> {
        let config = DefaultConfigLoader::load_from_str(s, ConfigFormat::Yaml)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok(PyChanConfig { inner: config })
    }

    /// Deserialize config from JSON string.
    #[staticmethod]
    fn from_json(s: &str) -> PyResult<Self> {
        let config = DefaultConfigLoader::load_from_str(s, ConfigFormat::Json)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok(PyChanConfig { inner: config })
    }

    /// Deserialize config from TOML string.
    #[staticmethod]
    fn from_toml(s: &str) -> PyResult<Self> {
        let config = DefaultConfigLoader::load_from_str(s, ConfigFormat::Toml)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok(PyChanConfig { inner: config })
    }

    /// Validate configuration.
    fn validate(&self) -> PyResult<()> {
        self.inner
            .validate()
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Save config to file path (format detected from extension).
    fn save_to_path(&self, path: &str) -> PyResult<()> {
        self.inner
            .save_to_path(path)
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Return config as nested Python dict for inspection/modification.
    fn to_dict(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let serialized = self.inner.save_to_str(ConfigFormat::Json)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        let json_mod = py.import("json")?;
        Ok(json_mod.call_method1("loads", (serialized,))?.into())
    }

    // --- Bi config property accessors ---

    #[getter]
    fn bi_algo(&self) -> String {
        match self.inner.bi_config.bi_algo {
            BiAlgo::Normal => "normal".to_string(),
            BiAlgo::Fx => "fx".to_string(),
        }
    }

    #[setter]
    fn set_bi_algo(&mut self, value: &str) -> PyResult<()> {
        self.inner.bi_config.bi_algo = match value {
            "normal" => BiAlgo::Normal,
            "fx" => BiAlgo::Fx,
            _ => return Err(PyValueError::new_err("bi_algo must be 'normal' or 'fx'")),
        };
        Ok(())
    }

    #[getter]
    fn is_strict(&self) -> bool {
        self.inner.bi_config.is_strict
    }

    #[setter]
    fn set_is_strict(&mut self, value: bool) {
        self.inner.bi_config.is_strict = value;
    }

    #[getter]
    fn gap_as_kl(&self) -> bool {
        self.inner.bi_config.gap_as_kl
    }

    #[setter]
    fn set_gap_as_kl(&mut self, value: bool) {
        self.inner.bi_config.gap_as_kl = value;
    }

    #[getter]
    fn bi_end_is_peak(&self) -> bool {
        self.inner.bi_config.bi_end_is_peak
    }

    #[setter]
    fn set_bi_end_is_peak(&mut self, value: bool) {
        self.inner.bi_config.bi_end_is_peak = value;
    }

    #[getter]
    fn bi_allow_sub_peak(&self) -> bool {
        self.inner.bi_config.bi_allow_sub_peak
    }

    #[setter]
    fn set_bi_allow_sub_peak(&mut self, value: bool) {
        self.inner.bi_config.bi_allow_sub_peak = value;
    }

    // --- Seg config property accessors ---

    #[getter]
    fn seg_algo(&self) -> String {
        match self.inner.seg_config.seg_algo {
            SegAlgo::Chan => "chan".to_string(),
            SegAlgo::OneOne => "1+1".to_string(),
            SegAlgo::Break => "break".to_string(),
        }
    }

    #[setter]
    fn set_seg_algo(&mut self, value: &str) -> PyResult<()> {
        self.inner.seg_config.seg_algo = match value {
            "chan" => SegAlgo::Chan,
            "1+1" => SegAlgo::OneOne,
            "break" => SegAlgo::Break,
            _ => return Err(PyValueError::new_err("seg_algo must be 'chan', '1+1', or 'break'")),
        };
        Ok(())
    }

    #[getter]
    fn left_seg_method(&self) -> String {
        match self.inner.seg_config.left_seg_method {
            LeftSegMethod::All => "all".to_string(),
            LeftSegMethod::Peak => "peak".to_string(),
        }
    }

    #[setter]
    fn set_left_seg_method(&mut self, value: &str) -> PyResult<()> {
        self.inner.seg_config.left_seg_method = match value {
            "all" => LeftSegMethod::All,
            "peak" => LeftSegMethod::Peak,
            _ => return Err(PyValueError::new_err("left_seg_method must be 'all' or 'peak'")),
        };
        Ok(())
    }

    // --- ZS config property accessors ---

    #[getter]
    fn zs_algo(&self) -> String {
        self.inner.zs_config.zs_algo.as_str().to_string()
    }

    #[setter]
    fn set_zs_algo(&mut self, value: &str) -> PyResult<()> {
        self.inner.zs_config.zs_algo = match value {
            "normal" => ZSAlgo::Normal,
            "over_seg" => ZSAlgo::OverSeg,
            "auto" => ZSAlgo::Auto,
            _ => return Err(PyValueError::new_err("zs_algo must be 'normal', 'over_seg', or 'auto'")),
        };
        Ok(())
    }

    #[getter]
    fn zs_combine_mode(&self) -> String {
        self.inner.zs_config.zs_combine_mode.to_string()
    }

    #[setter]
    fn set_zs_combine_mode(&mut self, value: &str) -> PyResult<()> {
        self.inner.zs_config.zs_combine_mode = match value {
            "zs" => ZSCombineMode::ZS,
            "peak" => ZSCombineMode::Peak,
            _ => return Err(PyValueError::new_err("zs_combine_mode must be 'zs' or 'peak'")),
        };
        Ok(())
    }

    #[getter]
    fn need_combine(&self) -> bool {
        self.inner.zs_config.need_combine
    }

    #[setter]
    fn set_need_combine(&mut self, value: bool) {
        self.inner.zs_config.need_combine = value;
    }

    #[getter]
    fn one_bi_zs(&self) -> bool {
        self.inner.zs_config.one_bi_zs
    }

    #[setter]
    fn set_one_bi_zs(&mut self, value: bool) {
        self.inner.zs_config.one_bi_zs = value;
    }

    // --- Global config property accessors ---

    #[getter]
    fn trigger_step(&self) -> bool {
        self.inner.global_config.trigger_step
    }

    #[setter]
    fn set_trigger_step(&mut self, value: bool) {
        self.inner.global_config.trigger_step = value;
    }

    #[getter]
    fn skip_step(&self) -> usize {
        self.inner.global_config.skip_step
    }

    #[setter]
    fn set_skip_step(&mut self, value: usize) {
        self.inner.global_config.skip_step = value;
    }

    #[getter]
    fn kl_data_check(&self) -> bool {
        self.inner.global_config.kl_data_check
    }

    #[setter]
    fn set_kl_data_check(&mut self, value: bool) {
        self.inner.global_config.kl_data_check = value;
    }

    // --- Indicator config property accessors ---

    #[getter]
    fn macd_fast(&self) -> usize {
        self.inner.indicators.macd.fast
    }

    #[setter]
    fn set_macd_fast(&mut self, value: usize) {
        self.inner.indicators.macd.fast = value;
    }

    #[getter]
    fn macd_slow(&self) -> usize {
        self.inner.indicators.macd.slow
    }

    #[setter]
    fn set_macd_slow(&mut self, value: usize) {
        self.inner.indicators.macd.slow = value;
    }

    #[getter]
    fn macd_signal(&self) -> usize {
        self.inner.indicators.macd.signal
    }

    #[setter]
    fn set_macd_signal(&mut self, value: usize) {
        self.inner.indicators.macd.signal = value;
    }

    #[getter]
    fn boll_period(&self) -> usize {
        self.inner.indicators.boll.period
    }

    #[setter]
    fn set_boll_period(&mut self, value: usize) {
        self.inner.indicators.boll.period = value;
    }

    #[getter]
    fn boll_std_dev(&self) -> f64 {
        self.inner.indicators.boll.std_dev
    }

    #[setter]
    fn set_boll_std_dev(&mut self, value: f64) {
        self.inner.indicators.boll.std_dev = value;
    }

    #[getter]
    fn rsi_period(&self) -> usize {
        self.inner.indicators.rsi.period
    }

    #[setter]
    fn set_rsi_period(&mut self, value: usize) {
        self.inner.indicators.rsi.period = value;
    }

    // --- BSP config accessors (bi-level, buy side shortcuts) ---

    fn set_divergence_rate(&mut self, value: f64) {
        self.inner.bs_point_config.b_conf.divergence_rate = value;
        self.inner.bs_point_config.s_conf.divergence_rate = value;
    }

    fn set_min_zs_cnt(&mut self, value: i32) {
        self.inner.bs_point_config.b_conf.min_zs_cnt = value;
        self.inner.bs_point_config.s_conf.min_zs_cnt = value;
    }

    fn set_bsp1_only_multibi_zs(&mut self, value: bool) {
        self.inner.bs_point_config.b_conf.bsp1_only_multibi_zs = value;
        self.inner.bs_point_config.s_conf.bsp1_only_multibi_zs = value;
    }

    fn set_max_bs2_rate(&mut self, value: f64) {
        self.inner.bs_point_config.set_max_bs2_rate(value);
        self.inner.seg_bs_point_config.set_max_bs2_rate(value);
    }

    fn set_macd_algo(&mut self, value: &str) -> PyResult<()> {
        let algo = match value {
            "Peak" => MACDAlgo::Peak,
            "Slope" => MACDAlgo::Slope,
            "Area" => MACDAlgo::Area,
            _ => return Err(PyValueError::new_err("macd_algo must be 'Peak', 'Slope', or 'Area'")),
        };
        self.inner.bs_point_config.b_conf.macd_algo = algo;
        self.inner.bs_point_config.s_conf.macd_algo = algo;
        Ok(())
    }

    fn set_bsp2_follow_1(&mut self, value: bool) {
        self.inner.bs_point_config.set_bsp2_follow_1(value);
        self.inner.seg_bs_point_config.set_bsp2_follow_1(value);
    }

    fn set_bsp3_follow_1(&mut self, value: bool) {
        self.inner.bs_point_config.set_bsp3_follow_1(value);
        self.inner.seg_bs_point_config.set_bsp3_follow_1(value);
    }

    fn set_bs1_peak(&mut self, value: bool) {
        self.inner.bs_point_config.set_bs1_peak(value);
        self.inner.seg_bs_point_config.set_bs1_peak(value);
    }

    #[getter]
    fn print_warning(&self) -> bool {
        self.inner.global_config.print_warning
    }

    #[setter]
    fn set_print_warning(&mut self, value: bool) {
        self.inner.global_config.print_warning = value;
    }

    /// Add a BSP type to bi-level buy target types.
    fn add_bi_buy_target_type(&mut self, type_str: &str) -> PyResult<()> {
        let t: BSPointType = type_str.parse().map_err(|e: ChanError| PyValueError::new_err(e.to_string()))?;
        self.inner.bs_point_config.b_conf.target_types.insert(t);
        Ok(())
    }

    /// Add a BSP type to bi-level sell target types.
    fn add_bi_sell_target_type(&mut self, type_str: &str) -> PyResult<()> {
        let t: BSPointType = type_str.parse().map_err(|e: ChanError| PyValueError::new_err(e.to_string()))?;
        self.inner.bs_point_config.s_conf.target_types.insert(t);
        Ok(())
    }

    /// Add a BSP type to seg-level buy target types.
    fn add_seg_buy_target_type(&mut self, type_str: &str) -> PyResult<()> {
        let t: BSPointType = type_str.parse().map_err(|e: ChanError| PyValueError::new_err(e.to_string()))?;
        self.inner.seg_bs_point_config.b_conf.target_types.insert(t);
        Ok(())
    }

    /// Add a BSP type to seg-level sell target types.
    fn add_seg_sell_target_type(&mut self, type_str: &str) -> PyResult<()> {
        let t: BSPointType = type_str.parse().map_err(|e: ChanError| PyValueError::new_err(e.to_string()))?;
        self.inner.seg_bs_point_config.s_conf.target_types.insert(t);
        Ok(())
    }

    /// Check if bi-level buy target types is non-empty.
    #[getter]
    fn has_bi_buy_target_types(&self) -> bool {
        !self.inner.bs_point_config.b_conf.target_types.is_empty()
    }

    /// Check if seg-level buy target types is non-empty.
    #[getter]
    fn has_seg_buy_target_types(&self) -> bool {
        !self.inner.seg_bs_point_config.b_conf.target_types.is_empty()
    }

    #[getter]
    fn divergence_rate(&self) -> f64 {
        self.inner.bs_point_config.b_conf.divergence_rate
    }

    #[getter]
    fn min_zs_cnt(&self) -> i32 {
        self.inner.bs_point_config.b_conf.min_zs_cnt
    }

    #[getter]
    fn bsp1_only_multibi_zs(&self) -> bool {
        self.inner.bs_point_config.b_conf.bsp1_only_multibi_zs
    }

    #[getter]
    fn bi_fx_check(&self) -> String {
        format!("{:?}", self.inner.bi_config.bi_fx_check)
    }

    #[getter]
    fn macd_algo(&self) -> String {
        format!("{:?}", self.inner.bs_point_config.b_conf.macd_algo)
    }

    #[getter]
    fn max_bs2_rate(&self) -> f64 {
        self.inner.bs_point_config.b_conf.max_bs2_rate
    }

    #[getter]
    fn max_kl_misalign_cnt(&self) -> usize {
        self.inner.global_config.max_kl_misalign_cnt
    }

    #[getter]
    fn max_kl_inconsistent_cnt(&self) -> usize {
        self.inner.global_config.max_kl_inconsistent_cnt
    }

    #[getter]
    fn auto_skip_illegal_sub_lv(&self) -> bool {
        self.inner.global_config.auto_skip_illegal_sub_lv
    }

    fn __repr__(&self) -> String {
        format!(
            "ChanConfig(bi={:?}, seg={:?}, zs={:?})",
            self.inner.bi_config, self.inner.seg_config, self.inner.zs_config
        )
    }
}

// ---------------------------------------------------------------------------
// PyBspInfo — read-only buy/sell point view
// ---------------------------------------------------------------------------

#[pyclass(frozen, name = "BspInfo", module = "chan_core_py")]
#[derive(Clone)]
struct PyBspInfo {
    inner: BspInfo,
}

#[pymethods]
impl PyBspInfo {
    #[getter]
    fn element(&self) -> usize { self.inner.element }

    #[getter]
    fn klu_idx(&self) -> usize { self.inner.klu_idx }

    #[getter]
    fn is_buy(&self) -> bool { self.inner.is_buy }

    #[getter]
    fn is_segbsp(&self) -> bool { self.inner.is_segbsp }

    #[getter]
    fn is_target(&self) -> bool { self.inner.is_target }

    #[getter]
    fn types(&self) -> Vec<String> {
        self.inner.types.iter().map(|t| t.value().to_string()).collect()
    }

    #[getter]
    fn relate_bsp1_element(&self) -> Option<usize> {
        self.inner.relate_bsp1_element
    }

    #[getter]
    fn features(&self) -> HashMap<String, f64> {
        let mut map = HashMap::new();
        for (k, v) in self.inner.features.items() {
            map.insert(k, v);
        }
        map
    }

    #[getter]
    fn divergence_rate(&self) -> f64 {
        self.inner.features.divergence_rate()
    }

    fn __repr__(&self) -> String {
        format!(
            "BspInfo(element={}, klu_idx={}, is_buy={}, is_seg={}, types={:?})",
            self.inner.element, self.inner.klu_idx, self.inner.is_buy, self.inner.is_segbsp,
            self.types()
        )
    }
}

// ---------------------------------------------------------------------------
// PyBi — read-only stroke view
// ---------------------------------------------------------------------------

#[pyclass(name = "Bi", module = "chan_core_py")]
#[derive(Clone)]
struct PyBi {
    #[pyo3(get)] begin_value: f64,
    #[pyo3(get)] end_value: f64,
    #[pyo3(get)] parent_seg_idx: Option<usize>,
    idx: usize,
    begin_klc_idx: usize,
    end_klc_idx: usize,
    begin_klu_idx: Option<usize>,
    end_klu_idx: Option<usize>,
    direction: String,
    is_sure: bool,
}

#[pymethods]
impl PyBi {
    #[getter]
    fn idx(&self) -> usize {
        self.idx
    }

    #[getter]
    fn begin_klc_idx(&self) -> usize {
        self.begin_klc_idx
    }

    #[getter]
    fn end_klc_idx(&self) -> usize {
        self.end_klc_idx
    }

    #[getter]
    fn begin_klu_idx(&self) -> Option<usize> {
        self.begin_klu_idx
    }

    #[getter]
    fn end_klu_idx(&self) -> Option<usize> {
        self.end_klu_idx
    }

    #[getter]
    fn direction(&self) -> String {
        self.direction.clone()
    }

    #[getter]
    fn is_sure(&self) -> bool {
        self.is_sure
    }

    fn __repr__(&self) -> String {
        format!(
            "Bi(idx={}, begin_klc={}, end_klc={}, begin_klu={:?}, end_klu={:?}, dir={}, sure={})",
            self.idx, self.begin_klc_idx, self.end_klc_idx,
            self.begin_klu_idx, self.end_klu_idx,
            self.direction, self.is_sure
        )
    }
}

impl PyBi {
    fn from_rust(bi: &CBi, core: &chan_core::domain::AnalysisCore) -> Self {
        let begin_klu_idx = bi.get_begin_klu(core).ok().map(|klu| klu.idx);
        let end_klu_idx = bi.get_end_klu(core).ok().map(|klu| klu.idx);
        PyBi {
            begin_value: bi.get_begin_val(core),
            end_value: bi.get_end_val(core),
            parent_seg_idx: bi.parent_seg_idx.or(bi.seg_idx),
            idx: bi.idx,
            begin_klc_idx: bi.begin_klc_idx,
            end_klc_idx: bi.end_klc_idx,
            begin_klu_idx,
            end_klu_idx,
            direction: if bi.direction.is_up() {
                "UP".to_string()
            } else {
                "DOWN".to_string()
            },
            is_sure: bi.is_sure,
        }
    }
}

// ---------------------------------------------------------------------------
// PySeg — read-only segment view
// ---------------------------------------------------------------------------

#[pyclass(name = "Seg", module = "chan_core_py")]
#[derive(Clone)]
struct PySeg {
    #[pyo3(get)] zs_indices: Vec<usize>,
    #[pyo3(get)] has_support_trend_line: bool,
    #[pyo3(get)] has_resistance_trend_line: bool,
    #[pyo3(get)] support_trend_line: Option<Option<(i32, f64, f64)>>,
    #[pyo3(get)] resistance_trend_line: Option<Option<(i32, f64, f64)>>,
    #[pyo3(get)] eigen_members: Option<Vec<usize>>,
    #[pyo3(get)] eigen_gap: Option<bool>,
    #[pyo3(get)] eigen_elements: Option<Vec<Option<(usize, usize)>>>,
    #[pyo3(get)] begin_value: f64,
    #[pyo3(get)] end_value: f64,
    idx: usize,
    begin_klc_idx: usize,
    end_klc_idx: usize,
    begin_klu_idx: Option<usize>,
    end_klu_idx: Option<usize>,
    direction: String,
    is_sure: bool,
}

#[pymethods]
impl PySeg {
    #[getter]
    fn idx(&self) -> usize {
        self.idx
    }

    #[getter]
    fn begin_klc_idx(&self) -> usize {
        self.begin_klc_idx
    }

    #[getter]
    fn end_klc_idx(&self) -> usize {
        self.end_klc_idx
    }

    #[getter]
    fn begin_klu_idx(&self) -> Option<usize> {
        self.begin_klu_idx
    }

    #[getter]
    fn end_klu_idx(&self) -> Option<usize> {
        self.end_klu_idx
    }

    #[getter]
    fn direction(&self) -> String {
        self.direction.clone()
    }

    #[getter]
    fn is_sure(&self) -> bool {
        self.is_sure
    }

    fn __repr__(&self) -> String {
        format!(
            "Seg(idx={}, begin_klc={}, end_klc={}, begin_klu={:?}, end_klu={:?}, dir={}, sure={})",
            self.idx, self.begin_klc_idx, self.end_klc_idx,
            self.begin_klu_idx, self.end_klu_idx,
            self.direction, self.is_sure
        )
    }
}

impl PySeg {
    fn from_rust_seg(seg: &CSeg<CBi>, core: &chan_core::domain::AnalysisCore) -> Self {
        let begin_klu_idx = seg.get_begin_klu(core).ok().map(|klu| klu.idx);
        let end_klu_idx = seg.get_end_klu(core).ok().map(|klu| klu.idx);
        PySeg {
            zs_indices: seg.zs_lst.clone(),
            has_support_trend_line: seg.support_trend_line.is_some(),
            has_resistance_trend_line: seg.resistance_trend_line.is_some(),
            support_trend_line: seg.support_trend_line.as_ref().map(|t| t.line.as_ref().map(|l| (l.p.x, l.p.y, l.slope))),
            resistance_trend_line: seg.resistance_trend_line.as_ref().map(|t| t.line.as_ref().map(|l| (l.p.x, l.p.y, l.slope))),
            eigen_members: seg.eigen_fx.as_ref().map(|e| e.lst.clone()),
            eigen_gap: seg.eigen_fx.as_ref().and_then(|e| e.ele[1].as_ref().map(|v| v.gap)),
            eigen_elements: seg.eigen_fx.as_ref().map(|e| e.ele.iter().map(|v| v.as_ref().map(|v| (v.start_index, v.end_index))).collect()),
            begin_value: seg.get_begin_val(core),
            end_value: seg.get_end_val(core),
            idx: seg.id,
            begin_klc_idx: seg.start_element_id,
            end_klc_idx: seg.end_element_id,
            begin_klu_idx,
            end_klu_idx,
            direction: if seg.dir.is_up() {
                "UP".to_string()
            } else {
                "DOWN".to_string()
            },
            is_sure: seg.is_sure,
        }
    }

    fn from_rust_segseg(seg: &CSeg<CSeg<CBi>>, core: &chan_core::domain::AnalysisCore) -> Self {
        let begin_klu_idx = seg.get_begin_klu(core).ok().map(|klu| klu.idx);
        let end_klu_idx = seg.get_end_klu(core).ok().map(|klu| klu.idx);
        PySeg {
            zs_indices: seg.zs_lst.clone(),
            has_support_trend_line: seg.support_trend_line.is_some(),
            has_resistance_trend_line: seg.resistance_trend_line.is_some(),
            support_trend_line: seg.support_trend_line.as_ref().map(|t| t.line.as_ref().map(|l| (l.p.x, l.p.y, l.slope))),
            resistance_trend_line: seg.resistance_trend_line.as_ref().map(|t| t.line.as_ref().map(|l| (l.p.x, l.p.y, l.slope))),
            eigen_members: seg.eigen_fx.as_ref().map(|e| e.lst.clone()),
            eigen_gap: seg.eigen_fx.as_ref().and_then(|e| e.ele[1].as_ref().map(|v| v.gap)),
            eigen_elements: seg.eigen_fx.as_ref().map(|e| e.ele.iter().map(|v| v.as_ref().map(|v| (v.start_index, v.end_index))).collect()),
            begin_value: seg.get_begin_val(core),
            end_value: seg.get_end_val(core),
            idx: seg.id,
            begin_klc_idx: seg.start_element_id,
            end_klc_idx: seg.end_element_id,
            begin_klu_idx,
            end_klu_idx,
            direction: if seg.dir.is_up() {
                "UP".to_string()
            } else {
                "DOWN".to_string()
            },
            is_sure: seg.is_sure,
        }
    }
}

// ---------------------------------------------------------------------------
// PyZS — read-only zhongshu view
// ---------------------------------------------------------------------------

#[pyclass(name = "ZS", module = "chan_core_py")]
#[derive(Clone)]
struct PyZS {
    #[pyo3(get)] begin_element_id: usize,
    #[pyo3(get)] end_element_id: usize,
    #[pyo3(get)] peak_high: f64,
    #[pyo3(get)] peak_low: f64,
    #[pyo3(get)] bi_in_id: Option<usize>,
    #[pyo3(get)] bi_out_id: Option<usize>,
    #[pyo3(get)] element_list: Vec<usize>,
    #[pyo3(get)] is_one_bi_zs: bool,
    begin_klu_idx: usize,
    end_klu_idx: usize,
    low: f64,
    high: f64,
    mid: f64,
    is_sure: bool,
    direction: String,
}

#[pymethods]
impl PyZS {
    #[getter]
    fn begin_klu_idx(&self) -> usize {
        self.begin_klu_idx
    }

    #[getter]
    fn end_klu_idx(&self) -> usize {
        self.end_klu_idx
    }

    #[getter]
    fn low(&self) -> f64 {
        self.low
    }

    #[getter]
    fn high(&self) -> f64 {
        self.high
    }

    #[getter]
    fn mid(&self) -> f64 {
        self.mid
    }

    #[getter]
    fn is_sure(&self) -> bool {
        self.is_sure
    }

    #[getter]
    fn direction(&self) -> String {
        self.direction.clone()
    }

    fn __repr__(&self) -> String {
        format!(
            "ZS(begin_klu={}, end_klu={}, low={:.4}, high={:.4}, mid={:.4}, dir={}, sure={})",
            self.begin_klu_idx, self.end_klu_idx, self.low, self.high, self.mid, self.direction, self.is_sure
        )
    }
}

impl From<&CZS<CBi>> for PyZS {
    fn from(zs: &CZS<CBi>) -> Self {
        PyZS {
            begin_element_id: zs.begin_element_id,
            end_element_id: zs.end_element_id,
            peak_high: zs.peak_high,
            peak_low: zs.peak_low,
            bi_in_id: zs.bi_in_id,
            bi_out_id: zs.bi_out_id,
            element_list: zs.element_list.clone(),
            is_one_bi_zs: zs.is_one_bi_zs_fast(),
            begin_klu_idx: zs.begin_klu_id,
            end_klu_idx: zs.end_klu_id,
            low: zs.low,
            high: zs.high,
            mid: zs.mid,
            is_sure: zs.is_sure,
            direction: if zs.dir.is_up() {
                "UP".to_string()
            } else {
                "DOWN".to_string()
            },
        }
    }
}

impl From<&CZS<CSeg<CBi>>> for PyZS {
    fn from(zs: &CZS<CSeg<CBi>>) -> Self {
        PyZS {
            begin_element_id: zs.begin_element_id,
            end_element_id: zs.end_element_id,
            peak_high: zs.peak_high,
            peak_low: zs.peak_low,
            bi_in_id: zs.bi_in_id,
            bi_out_id: zs.bi_out_id,
            element_list: zs.element_list.clone(),
            is_one_bi_zs: zs.is_one_bi_zs_fast(),
            begin_klu_idx: zs.begin_klu_id,
            end_klu_idx: zs.end_klu_id,
            low: zs.low,
            high: zs.high,
            mid: zs.mid,
            is_sure: zs.is_sure,
            direction: if zs.dir.is_up() {
                "UP".to_string()
            } else {
                "DOWN".to_string()
            },
        }
    }
}

// ---------------------------------------------------------------------------
// PyBarGenerator — K-line synthesizer
// ---------------------------------------------------------------------------

#[pyclass(name = "BarGenerator", module = "chan_core_py")]
struct PyBarGenerator {
    inner: BarGenerator,
}

#[pymethods]
impl PyBarGenerator {
    #[new]
    fn new(base_freq: &PyCFreq, target_freq: &PyCFreq) -> Self {
        PyBarGenerator {
            inner: BarGenerator::new(base_freq.inner, target_freq.inner),
        }
    }

    /// Update with a new bar, return the completed bar if any.
    fn update(&mut self, bar: &PyBarData) -> Option<PyBarData> {
        self.inner.update(&bar.inner).map(PyBarData::from)
    }

    fn __repr__(&self) -> String {
        format!(
            "BarGenerator(base={}, target={})",
            self.inner.base_freq, self.inner.freq
        )
    }
}

/// Calculate the start time of the period containing the given datetime.
#[pyfunction]
fn freq_start_time(dt: Bound<'_, PyAny>, freq: Bound<'_, PyCFreq>) -> PyResult<Py<PyAny>> {
    let utc_dt = py_dt_to_utc(&dt)?;
    let freq_ref = freq.borrow();
    let result = chan_core::freq_start_time(utc_dt, &freq_ref.inner);
    Python::attach(|py| dt_to_py(py, &result))
}

// ---------------------------------------------------------------------------
// Helpers: engine → Python dicts
// ---------------------------------------------------------------------------

fn engine_klu_metrics_dicts(engine: &ChanEngine, py: Python<'_>) -> PyResult<Vec<Py<PyAny>>> {
    let klus = &engine.context().klus;
    let mut result = Vec::with_capacity(klus.len());
    for klu in klus.iter() {
        let dict = PyDict::new(py);
        dict.set_item("idx", klu.idx)?;
        dict.set_item("ts", klu.time)?;
        dict.set_item("open", klu.open)?;
        dict.set_item("high", klu.high)?;
        dict.set_item("low", klu.low)?;
        dict.set_item("close", klu.close)?;
        dict.set_item("volume", klu.trade_info.volume())?;

        if let Some(ref macd) = klu.metrics.macd {
            let md = PyDict::new(py);
            md.set_item("dif", macd.dif)?;
            md.set_item("dea", macd.dea)?;
            md.set_item("macd", macd.macd)?;
            dict.set_item("macd", md)?;
        }
        if let Some(ref boll) = klu.metrics.boll {
            let bd = PyDict::new(py);
            bd.set_item("up", boll.up)?;
            bd.set_item("down", boll.down)?;
            bd.set_item("mid", boll.mid)?;
            dict.set_item("boll", bd)?;
        }
        if let Some(rsi) = klu.metrics.rsi {
            dict.set_item("rsi", rsi)?;
        }
        if let Some(ref kdj) = klu.metrics.kdj {
            let kd = PyDict::new(py);
            kd.set_item("k", kdj.k)?;
            kd.set_item("d", kdj.d)?;
            kd.set_item("j", kdj.j)?;
            dict.set_item("kdj", kd)?;
        }
        {
            let trend = PyDict::new(py);
            for (trend_type, periods) in &klu.metrics.trend {
                let type_key = match trend_type {
                    TrendType::Mean => "mean",
                    TrendType::Max => "max",
                    TrendType::Min => "min",
                };
                for (period, value) in periods {
                    let key = format!("{}_{}", type_key, period);
                    trend.set_item(&key, *value)?;
                }
            }
            if !trend.is_empty() {
                dict.set_item("trend", trend)?;
            }
        }

        result.push(dict.into());
    }
    Ok(result)
}

fn engine_candle_dicts(engine: &ChanEngine, py: Python<'_>) -> PyResult<Vec<Py<PyAny>>> {
    let klus = &engine.context().klus;
    let mut result = Vec::with_capacity(klus.len());
    for klu in klus.iter() {
        let dict = PyDict::new(py);
        dict.set_item("idx", klu.idx)?;
        dict.set_item("ts", klu.time)?;
        dict.set_item("open", klu.open)?;
        dict.set_item("high", klu.high)?;
        dict.set_item("low", klu.low)?;
        dict.set_item("close", klu.close)?;
        dict.set_item("volume", klu.trade_info.volume())?;
        result.push(dict.into());
    }
    Ok(result)
}

// ---------------------------------------------------------------------------
// PyChanEngine — single timeframe
// ---------------------------------------------------------------------------

#[pyclass(name = "ChanEngine", module = "chan_core_py", unsendable)]
struct PyChanEngine {
    inner: ChanEngine,
    transaction: Option<chan_core::domain::structs::EngineSnapshot>,
}

#[pymethods]
impl PyChanEngine {
    #[new]
    #[pyo3(signature = (config=None))]
    fn new(config: Option<PyChanConfig>) -> PyResult<Self> {
        let cfg = config.map(|c| c.inner).unwrap_or_default();
        cfg.validate().map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok(PyChanEngine { inner: ChanEngine::new(cfg), transaction: None })
    }

    fn begin_update(&mut self) -> PyResult<()> {
        if self.transaction.is_some() { return Err(PyValueError::new_err("update already active")); }
        self.transaction = Some(self.inner.capture_snapshot());
        Ok(())
    }

    fn finish_update(&mut self, commit: bool) -> PyResult<()> {
        let snapshot = self.transaction.take().ok_or_else(|| PyValueError::new_err("no active update"))?;
        if !commit { self.inner.restore_snapshot(&snapshot); }
        Ok(())
    }

    /// Process a single K-line unit from raw OHLCV data.
    ///
    /// Args:
    ///     idx: global bar index
    ///     freq: PyCFreq instance
    ///     timestamp_ms: Unix timestamp in milliseconds
    ///     open/high/low/close: OHLC prices
    ///     volume: trade volume (default 0)
    #[pyo3(signature = (idx, freq, timestamp_ms, open, high, low, close, volume=0.0))]
    fn on_bar(
        &mut self,
        idx: usize,
        freq: &PyCFreq,
        timestamp_ms: i64,
        open: f64,
        high: f64,
        low: f64,
        close: f64,
        volume: f64,
    ) -> PyResult<()> {
        validate_bar(open, high, low, close, volume)?;
        let klu = chan_core::domain::structs::KLineUnit::from_valid_bar(
            idx,
            freq.inner,
            timestamp_ms,
            open,
            high,
            low,
            close,
            volume,
        );
        checked_on_bar(&mut self.inner, &klu)
    }

    /// Price-only input preserves missing trade data instead of fabricating zero.
    fn on_price_bar(&mut self, idx: usize, freq: &PyCFreq, timestamp_ms: i64,
                    open: f64, high: f64, low: f64, close: f64) -> PyResult<()> {
        validate_bar(open, high, low, close, 0.0)?;
        let klu = chan_core::domain::structs::KLineUnit::new(
            idx, freq.inner, timestamp_ms, open, high, low, close, None, true
        ).map_err(chan_error_to_py)?;
        checked_on_bar(&mut self.inner, &klu)
    }

    /// Process a single K-line unit from a BarData object.
    fn on_bar_data(&mut self, idx: usize, freq: &PyCFreq, bar: &PyBarData) -> PyResult<()> {
        let ts_ms = bar.inner.dt.timestamp_millis();
        let klu = chan_core::domain::structs::KLineUnit::from_valid_bar(
            idx,
            freq.inner,
            ts_ms,
            bar.inner.open,
            bar.inner.high,
            bar.inner.low,
            bar.inner.close,
            bar.inner.volume,
        );
        checked_on_bar(&mut self.inner, &klu)
    }

    /// Push a BarData directly (convenience wrapper equivalent to on_bar_data with auto idx).
    ///
    /// Uses the current KLU count as the index.
    fn push_bar(&mut self, freq: &PyCFreq, bar: &PyBarData) -> PyResult<()> {
        let idx = self.inner.context().kline_units_len();
        let ts_ms = bar.inner.dt.timestamp_millis();
        let klu = chan_core::domain::structs::KLineUnit::from_valid_bar(
            idx,
            freq.inner,
            ts_ms,
            bar.inner.open,
            bar.inner.high,
            bar.inner.low,
            bar.inner.close,
            bar.inner.volume,
        );
        checked_on_bar(&mut self.inner, &klu)
    }

    /// Run cal_seg_and_zs explicitly (useful after batch processing).
    fn cal_seg_and_zs(&mut self) -> PyResult<()> {
        self.inner.cal_seg_and_zs().map_err(chan_error_to_py)
    }

    /// Return all bi buy/sell points (oldest first).
    #[getter]
    fn bi_bsp_infos(&self) -> Vec<PyBspInfo> {
        self.inner.get_bsp_list().into_iter().map(|info| PyBspInfo { inner: info }).collect()
    }

    /// Return all seg buy/sell points (oldest first).
    #[getter]
    fn seg_bsp_infos(&self) -> Vec<PyBspInfo> {
        self.inner.get_seg_bsp_list().into_iter().map(|info| PyBspInfo { inner: info }).collect()
    }

    /// Return bi buy/sell points (newest first).
    #[getter]
    fn bi_bsp_infos_latest_first(&self) -> Vec<PyBspInfo> {
        self.inner.get_bsp_list().into_iter().rev().map(|info| PyBspInfo { inner: info }).collect()
    }

    /// Return seg buy/sell points (newest first).
    #[getter]
    fn seg_bsp_infos_latest_first(&self) -> Vec<PyBspInfo> {
        self.inner.get_seg_bsp_list().into_iter().rev().map(|info| PyBspInfo { inner: info }).collect()
    }

    /// Count of bi buy/sell points.
    fn bi_bsp_count(&self) -> usize {
        self.inner.bi_bsp_count()
    }

    /// Count of seg buy/sell points.
    fn seg_bsp_count(&self) -> usize {
        self.inner.seg_bsp_count()
    }

    /// Count of K-line units processed.
    fn klu_count(&self) -> usize {
        self.inner.context().kline_units_len()
    }

    /// Count of merged K-lines.
    fn klc_count(&self) -> usize {
        self.inner.context().klcs.len()
    }

    /// Count of Bi (strokes).
    fn bi_count(&self) -> usize {
        self.inner.context().bis_len()
    }

    /// Count of Seg (segments).
    fn seg_count(&self) -> usize {
        self.inner.context().segs.len()
    }

    /// Get latest bi buy/sell point info if any.
    fn latest_bi_bsp_info(&self) -> Option<PyBspInfo> {
        self.inner.latest_bi_bsp_info().map(|info| PyBspInfo { inner: info })
    }

    /// Get latest seg buy/sell point info if any.
    fn latest_seg_bsp_info(&self) -> Option<PyBspInfo> {
        self.inner.latest_seg_bsp_info().map(|info| PyBspInfo { inner: info })
    }

    /// Return all bi strokes (oldest first).
    fn get_bis(&self) -> Vec<PyBi> {
        let core = &*self.inner.context();
        core.bis.iter().map(|bi| PyBi::from_rust(bi, core)).collect()
    }

    #[pyo3(signature = (start=0, stop=None))]
    fn bis_range(&self, start: usize, stop: Option<usize>) -> PyResult<Vec<PyBi>> {
        let ctx = self.inner.context();
        let end = stop.unwrap_or(ctx.bis.len());
        if start > end || end > ctx.bis.len() { return Err(PyValueError::new_err("invalid bi range")); }
        Ok(ctx.bis[start..end].iter().map(|bi| PyBi::from_rust(bi, ctx)).collect())
    }

    #[pyo3(signature = (start=0, stop=None))]
    fn klcs_range(&self, start: usize, stop: Option<usize>) -> PyResult<Vec<PyCombined>> {
        let ctx = self.inner.context();
        let end = stop.unwrap_or(ctx.klcs.len());
        if start > end || end > ctx.klcs.len() { return Err(PyValueError::new_err("invalid KLC range")); }
        ctx.klcs[start..end].iter().map(|k| {
            Ok(PyCombined { idx: k.idx, low: k.low, high: k.high,
                raw_low: k.get_klu_min_low(ctx).map_err(chan_error_to_py)?,
                raw_high: k.get_klu_max_high(ctx).map_err(chan_error_to_py)?,
                begin_idx: k.klu_start_idx, end_idx: k.klu_end_idx,
                fx: format!("{:?}", k.fx_type) })
        }).collect()
    }

    fn zs_dynamics(&self, zs_idx: usize, bi_idx: usize) -> PyResult<(bool, bool, Option<f64>)> {
        let ctx = self.inner.context();
        let zs = ctx.bzs.get(zs_idx).ok_or_else(|| PyValueError::new_err("ZS out of range"))?;
        if bi_idx >= ctx.bis.len() { return Err(PyValueError::new_err("bi out of range")); }
        let broken = zs.end_bi_break(ctx, Some(bi_idx)).map_err(chan_error_to_py)?;
        let (peak, rate) = zs.out_bi_is_peak(ctx, bi_idx).map_err(chan_error_to_py)?;
        Ok((broken, peak, rate))
    }

    fn bi_metrics(&self, idx: usize) -> PyResult<HashMap<String, f64>> {
        let ctx = self.inner.context();
        let bi = ctx.bis.get(idx).ok_or_else(|| PyValueError::new_err("bi out of range"))?;
        let mut m = HashMap::new();
        m.insert("macd_area".into(), bi.cal_macd_area(ctx).map_err(chan_error_to_py)?);
        m.insert("macd_full_area".into(), bi.cal_macd_area(ctx).map_err(chan_error_to_py)?);
        m.insert("macd_half_obverse".into(), bi.cal_macd_half_obverse(ctx).map_err(chan_error_to_py)?);
        m.insert("macd_half_reverse".into(), bi.cal_macd_half_reverse(ctx).map_err(chan_error_to_py)?);
        m.insert("macd_peak".into(), bi.cal_macd_peak(ctx).map_err(chan_error_to_py)?);
        m.insert("macd_diff".into(), bi.cal_macd_diff(ctx).map_err(chan_error_to_py)?);
        m.insert("macd_slope".into(), bi.cal_macd_slope(ctx).map_err(chan_error_to_py)?);
        m.insert("macd_amp".into(), bi.cal_macd_amp(ctx).map_err(chan_error_to_py)?);
        m.insert("volume_sum".into(), bi.cal_macd_trade_metric(ctx, chan_core::common::DataField::Volume, false).map_err(chan_error_to_py)?);
        m.insert("volume_avg".into(), bi.cal_macd_trade_metric(ctx, chan_core::common::DataField::Volume, true).map_err(chan_error_to_py)?);
        m.insert("rsi".into(), bi.cal_rsi(ctx).map_err(chan_error_to_py)?);
        Ok(m)
    }

    /// Return all segments (oldest first).
    fn get_segs(&self) -> Vec<PySeg> {
        let core = &*self.inner.context();
        core.segs.iter().map(|seg| PySeg::from_rust_seg(seg, core)).collect()
    }

    /// Return all bi-level zhongshu (oldest first).
    fn get_zs(&self) -> Vec<PyZS> {
        self.inner.context().bzs.iter().map(|zs| PyZS::from(zs)).collect()
    }

    /// Return K-line data with all metrics as list of dicts.
    /// Each dict has keys: idx, ts, open, high, low, close, volume,
    /// macd (sub-dict), boll (sub-dict), rsi (float), kdj (sub-dict), trend (sub-dict).
    fn get_klu_metrics_dicts(&self, py: Python<'_>) -> PyResult<Vec<Py<PyAny>>> {
        engine_klu_metrics_dicts(&self.inner, py)
    }

    /// Return K-line OHLCV data as list of dicts (no metrics).
    /// Each dict has keys: idx, ts, open, high, low, close, volume.
    fn get_candle_dicts(&self, py: Python<'_>) -> PyResult<Vec<Py<PyAny>>> {
        engine_candle_dicts(&self.inner, py)
    }

    fn __repr__(&self) -> String {
        format!(
            "ChanEngine(klu={}, klc={}, bi={}, seg={}, bi_bsp={}, seg_bsp={})",
            self.klu_count(),
            self.klc_count(),
            self.bi_count(),
            self.seg_count(),
            self.bi_bsp_count(),
            self.seg_bsp_count(),
        )
    }
}

// ---------------------------------------------------------------------------
// PyAnalysisContext — eager snapshot of Rust's AnalysisContext
// ---------------------------------------------------------------------------

#[pyclass(name = "AnalysisContext", module = "chan_core_py")]
#[derive(Clone)]
struct PyAnalysisContext {
    klu_count: usize,
    klc_count: usize,
    bi_count: usize,
    seg_count: usize,
    zs_count: usize,
    segs_seg_count: usize,
    seg_zs_count: usize,
    bis: Vec<PyBi>,
    segs: Vec<PySeg>,
    segs_seg: Vec<PySeg>,
    bzs: Vec<PyZS>,
    szs: Vec<PyZS>,
}

#[pymethods]
impl PyAnalysisContext {
    #[getter]
    fn klu_count(&self) -> usize { self.klu_count }

    #[getter]
    fn klc_count(&self) -> usize { self.klc_count }

    #[getter]
    fn bi_count(&self) -> usize { self.bi_count }

    #[getter]
    fn seg_count(&self) -> usize { self.seg_count }

    #[getter]
    fn zs_count(&self) -> usize { self.zs_count }

    #[getter]
    fn segs_seg_count(&self) -> usize { self.segs_seg_count }

    #[getter]
    fn seg_zs_count(&self) -> usize { self.seg_zs_count }

    #[getter]
    fn bis(&self) -> Vec<PyBi> { self.bis.clone() }

    #[getter]
    fn segs(&self) -> Vec<PySeg> { self.segs.clone() }

    #[getter]
    fn segs_seg(&self) -> Vec<PySeg> { self.segs_seg.clone() }

    #[getter]
    fn bzs(&self) -> Vec<PyZS> { self.bzs.clone() }

    #[getter]
    fn szs(&self) -> Vec<PyZS> { self.szs.clone() }

    fn __repr__(&self) -> String {
        format!(
            "AnalysisContext(klu={}, klc={}, bi={}, seg={}, zs={}, segs_seg={}, seg_zs={})",
            self.klu_count, self.klc_count, self.bi_count, self.seg_count,
            self.zs_count, self.segs_seg_count, self.seg_zs_count
        )
    }
}

// ---------------------------------------------------------------------------
// PyEngineView — read-only snapshot of a single timeframe within CMultiChan
// ---------------------------------------------------------------------------

#[pyclass(name = "EngineView", module = "chan_core_py")]
struct PyEngineView {
    freq: CFreq,
    config: ChanConfig,
    context: PyAnalysisContext,
    bi_bsp_count: usize,
    seg_bsp_count: usize,
    bi_bsps: Vec<PyBspInfo>,
    seg_bsps: Vec<PyBspInfo>,
}

#[pymethods]
impl PyEngineView {
    #[getter]
    fn freq(&self) -> PyCFreq {
        PyCFreq { inner: self.freq }
    }

    #[getter]
    fn config(&self) -> PyChanConfig {
        PyChanConfig { inner: self.config.clone() }
    }

    #[getter]
    fn context(&self) -> PyAnalysisContext {
        self.context.clone()
    }

    #[getter]
    fn klu_count(&self) -> usize { self.context.klu_count }

    #[getter]
    fn klc_count(&self) -> usize { self.context.klc_count }

    #[getter]
    fn bi_count(&self) -> usize { self.context.bi_count }

    #[getter]
    fn seg_count(&self) -> usize { self.context.seg_count }

    #[getter]
    fn zs_count(&self) -> usize { self.context.zs_count }

    #[getter]
    fn bi_bsp_count(&self) -> usize { self.bi_bsp_count }

    #[getter]
    fn seg_bsp_count(&self) -> usize { self.seg_bsp_count }

    #[getter]
    fn segs_seg_count(&self) -> usize { self.context.segs_seg_count }

    #[getter]
    fn seg_zs_count(&self) -> usize { self.context.seg_zs_count }

    #[getter]
    fn bi_bsps(&self) -> Vec<PyBspInfo> {
        self.bi_bsps.clone()
    }

    #[getter]
    fn seg_bsps(&self) -> Vec<PyBspInfo> {
        self.seg_bsps.clone()
    }

    fn __repr__(&self) -> String {
        format!(
            "EngineView(freq={}, klu={}, bi={}, seg={}, bi_bsp={}, seg_bsp={})",
            self.freq, self.context.klu_count, self.context.bi_count, self.context.seg_count,
            self.bi_bsp_count, self.seg_bsp_count
        )
    }
}

impl PyEngineView {
    fn from_rust_view(view: chan_core::multi_chan::EngineView<'_>) -> Self {
        let engine = view.engine();
        let ctx = view.context();
        PyEngineView {
            freq: view.freq(),
            config: view.config().clone(),
            context: PyAnalysisContext {
                klu_count: ctx.kline_units_len(),
                klc_count: ctx.klcs.len(),
                bi_count: ctx.bis_len(),
                seg_count: ctx.segs.len(),
                zs_count: ctx.bzs.len(),
                segs_seg_count: ctx.segs_seg.len(),
                seg_zs_count: ctx.szs.len(),
                bis: ctx.bis.iter().map(|bi| PyBi::from_rust(bi, ctx)).collect(),
                segs: ctx.segs.iter().map(|seg| PySeg::from_rust_seg(seg, ctx)).collect(),
                segs_seg: ctx.segs_seg.iter().map(|seg| PySeg::from_rust_segseg(seg, ctx)).collect(),
                bzs: ctx.bzs.iter().map(PyZS::from).collect(),
                szs: ctx.szs.iter().map(PyZS::from).collect(),
            },
            bi_bsp_count: engine.bi_bsp_count(),
            seg_bsp_count: engine.seg_bsp_count(),
            bi_bsps: engine.get_bsp_list().into_iter().map(|info| PyBspInfo { inner: info }).collect(),
            seg_bsps: engine.get_seg_bsp_list().into_iter().map(|info| PyBspInfo { inner: info }).collect(),
        }
    }
}

// ---------------------------------------------------------------------------
// PyCMultiChanBuilder — builder for multi-timeframe analyzer
// ---------------------------------------------------------------------------

#[pyclass(name = "CMultiChanBuilder", module = "chan_core_py")]
struct PyCMultiChanBuilder {
    inner: CMultiChanBuilder,
}

#[pymethods]
impl PyCMultiChanBuilder {
    #[new]
    fn new(base_freq: &PyCFreq) -> Self {
        PyCMultiChanBuilder {
            inner: CMultiChanBuilder::new(base_freq.inner),
        }
    }

    /// Add levels with a shared config. Modifies the builder in-place.
    fn with_shared_config(&mut self, freqs: Vec<PyCFreq>, config: &PyChanConfig) {
        let freq_inners: Vec<CFreq> = freqs.iter().map(|f| f.inner).collect();
        let old = std::mem::replace(&mut self.inner, CMultiChanBuilder::new(CFreq::new(60)));
        self.inner = old.with_shared_config(freq_inners, config.inner.clone());
    }

    /// Enable/disable auto snapshot. Modifies the builder in-place.
    fn with_auto_snapshot(&mut self, enabled: bool) {
        let old = std::mem::replace(&mut self.inner, CMultiChanBuilder::new(CFreq::new(60)));
        self.inner = old.with_auto_snapshot(enabled);
    }

    /// Build the CMultiChan instance.
    fn build(&mut self) -> PyResult<PyCMultiChan> {
        let builder = std::mem::replace(&mut self.inner, CMultiChanBuilder::new(CFreq::new(60)));
        let multi = builder.build().map_err(chan_error_to_py)?;
        Ok(PyCMultiChan { inner: multi })
    }

    fn __repr__(&self) -> String {
        "CMultiChanBuilder(...)".to_string()
    }
}

// ---------------------------------------------------------------------------
// PyCMultiChan — multi-timeframe
// ---------------------------------------------------------------------------

#[pyclass(name = "CMultiChan", module = "chan_core_py", unsendable)]
struct PyCMultiChan {
    inner: CMultiChan,
}

#[pymethods]
impl PyCMultiChan {
    /// Create a multi-timeframe Chan analyzer.
    ///
    /// Args:
    ///     lv_list: list of PyCFreq, sorted from lowest to highest (e.g. ["1m", "5m", "30m"])
    ///     base_freq: optional base frequency for bar synthesis (default: smallest in lv_list)
    ///     config: optional shared ChanConfig (uses default if not provided)
    ///     configs: optional dict mapping freq-string -> ChanConfig for per-frequency configs
    #[new]
    #[pyo3(signature = (lv_list, base_freq=None, config=None, configs=None))]
    fn new(
        lv_list: Vec<PyCFreq>,
        base_freq: Option<PyCFreq>,
        config: Option<PyChanConfig>,
        configs: Option<Bound<'_, PyDict>>,
    ) -> PyResult<Self> {
        let freqs: Vec<CFreq> = lv_list.iter().map(|f| f.inner).collect();
        let base = base_freq.map(|f| f.inner);

        let shared_config = config.map(|c| c.inner).unwrap_or_default();

        let config_map: HashMap<CFreq, ChanConfig> = match configs {
            Some(dict) => {
                let mut m = HashMap::new();
                for (key, value) in dict.iter() {
                    let freq_str: String = key.extract().map_err(|_| {
                        PyValueError::new_err("configs keys must be frequency strings like '1m', '5m'")
                    })?;
                    let freq = CFreq::parse(&freq_str).map_err(chan_error_to_py)?;
                    let cfg: PyChanConfig = value.extract()?;
                    m.insert(freq, cfg.inner);
                }
                m
            }
            None => {
                let mut m = HashMap::new();
                for f in &freqs {
                    m.insert(*f, shared_config.clone());
                }
                m
            }
        };

        let multi = CMultiChan::new(freqs, config_map, base).map_err(chan_error_to_py)?;
        Ok(PyCMultiChan { inner: multi })
    }

    /// Create a builder for fine-grained configuration.
    #[staticmethod]
    fn builder(base_freq: &PyCFreq) -> PyCMultiChanBuilder {
        PyCMultiChanBuilder {
            inner: CMultiChanBuilder::new(base_freq.inner),
        }
    }

    /// Push a single bar (K-line) into the engine.
    ///
    /// This is the main entry point. Bars at the base frequency are synthesized
    /// to higher timeframes automatically.
    fn push_bar(&mut self, bar: &PyBarData) -> PyResult<()> {
        self.inner.push_bar(&bar.inner).map_err(chan_error_to_py)
    }

    /// Get the frequencies being tracked (sorted).
    #[getter]
    fn freqs(&self) -> Vec<PyCFreq> {
        self.inner.get_freqs().iter().map(|f| PyCFreq { inner: *f }).collect()
    }

    /// Get the base frequency.
    #[getter]
    fn base_freq(&self) -> PyCFreq {
        PyCFreq { inner: self.inner.base_freq() }
    }

    /// Get a snapshot view for a single frequency.
    fn view(&self, freq: &PyCFreq) -> Option<PyEngineView> {
        self.inner.view(freq.inner).map(PyEngineView::from_rust_view)
    }

    /// Iterate all tracked frequencies, returning a snapshot view for each.
    ///
    /// Each `EngineView` eagerly extracts counts and BSP lists,
    /// matching the Rust `CMultiChan::iter_views()` pattern.
    fn iter_views(&self) -> Vec<PyEngineView> {
        self.inner.iter_views().map(PyEngineView::from_rust_view).collect()
    }

    /// Get engine statistics for a specific frequency.
    ///
    /// Returns a dict with keys: klu_count, klc_count, bi_count, seg_count, bi_bsp_count, seg_bsp_count.
    fn stats_for(&self, freq: &PyCFreq) -> PyResult<HashMap<String, usize>> {
        let engine = self.inner
            .get_engine_by_freq(&freq.inner)
            .ok_or_else(|| PyValueError::new_err(format!("frequency {} not found", freq.inner)))?;

        let ctx = engine.context();
        let mut stats = HashMap::new();
        stats.insert("klu_count".to_string(), ctx.kline_units_len());
        stats.insert("klc_count".to_string(), ctx.klcs.len());
        stats.insert("bi_count".to_string(), ctx.bis_len());
        stats.insert("seg_count".to_string(), ctx.segs.len());
        stats.insert("zs_count".to_string(), ctx.bzs.len());
        stats.insert("bi_bsp_count".to_string(), engine.bi_bsp_count());
        stats.insert("seg_bsp_count".to_string(), engine.seg_bsp_count());
        stats.insert("segs_seg_count".to_string(), ctx.segs_seg.len());
        stats.insert("seg_zs_count".to_string(), ctx.szs.len());
        Ok(stats)
    }

    /// Get all bi buy/sell points for a frequency.
    fn bi_bsp_infos_for(&self, freq: &PyCFreq) -> PyResult<Vec<PyBspInfo>> {
        let engine = self.inner
            .get_engine_by_freq(&freq.inner)
            .ok_or_else(|| PyValueError::new_err(format!("frequency {} not found", freq.inner)))?;
        Ok(engine.get_bsp_list().into_iter().map(|info| PyBspInfo { inner: info }).collect())
    }

    /// Get all seg buy/sell points for a frequency.
    fn seg_bsp_infos_for(&self, freq: &PyCFreq) -> PyResult<Vec<PyBspInfo>> {
        let engine = self.inner
            .get_engine_by_freq(&freq.inner)
            .ok_or_else(|| PyValueError::new_err(format!("frequency {} not found", freq.inner)))?;
        Ok(engine.get_seg_bsp_list().into_iter().map(|info| PyBspInfo { inner: info }).collect())
    }

    /// Return all bi strokes for a specific frequency.
    fn get_bis_for(&self, freq: &PyCFreq) -> PyResult<Vec<PyBi>> {
        let engine = self.inner
            .get_engine_by_freq(&freq.inner)
            .ok_or_else(|| PyValueError::new_err(format!("frequency {} not found", freq.inner)))?;
        let core = &*engine.context();
        Ok(core.bis.iter().map(|bi| PyBi::from_rust(bi, core)).collect())
    }

    /// Return all segments for a specific frequency.
    fn get_segs_for(&self, freq: &PyCFreq) -> PyResult<Vec<PySeg>> {
        let engine = self.inner
            .get_engine_by_freq(&freq.inner)
            .ok_or_else(|| PyValueError::new_err(format!("frequency {} not found", freq.inner)))?;
        let core = &*engine.context();
        Ok(core.segs.iter().map(|seg| PySeg::from_rust_seg(seg, core)).collect())
    }

    /// Return all bi-level zhongshu for a specific frequency.
    fn get_zs_for(&self, freq: &PyCFreq) -> PyResult<Vec<PyZS>> {
        let engine = self.inner
            .get_engine_by_freq(&freq.inner)
            .ok_or_else(|| PyValueError::new_err(format!("frequency {} not found", freq.inner)))?;
        Ok(engine.context().bzs.iter().map(|zs| PyZS::from(zs)).collect())
    }

    /// Return K-line data with all metrics for a specific frequency.
    fn get_klu_metrics_dicts_for(&self, freq: &PyCFreq, py: Python<'_>) -> PyResult<Vec<Py<PyAny>>> {
        let engine = self.inner
            .get_engine_by_freq(&freq.inner)
            .ok_or_else(|| PyValueError::new_err(format!("frequency {} not found", freq.inner)))?;
        engine_klu_metrics_dicts(engine, py)
    }

    /// Return K-line OHLCV data (no metrics) for a specific frequency.
    fn get_candle_dicts_for(&self, freq: &PyCFreq, py: Python<'_>) -> PyResult<Vec<Py<PyAny>>> {
        let engine = self.inner
            .get_engine_by_freq(&freq.inner)
            .ok_or_else(|| PyValueError::new_err(format!("frequency {} not found", freq.inner)))?;
        engine_candle_dicts(engine, py)
    }

    /// Get KLU count for a specific frequency.
    fn klu_count_for(&self, freq: &PyCFreq) -> PyResult<usize> {
        let engine = self.inner
            .get_engine_by_freq(&freq.inner)
            .ok_or_else(|| PyValueError::new_err(format!("frequency {} not found", freq.inner)))?;
        Ok(engine.context().kline_units_len())
    }

    /// Get merged K-line count for a specific frequency.
    fn klc_count_for(&self, freq: &PyCFreq) -> PyResult<usize> {
        let engine = self.inner
            .get_engine_by_freq(&freq.inner)
            .ok_or_else(|| PyValueError::new_err(format!("frequency {} not found", freq.inner)))?;
        Ok(engine.context().klcs.len())
    }

    /// Get Bi (stroke) count for a specific frequency.
    fn bi_count_for(&self, freq: &PyCFreq) -> PyResult<usize> {
        let engine = self.inner
            .get_engine_by_freq(&freq.inner)
            .ok_or_else(|| PyValueError::new_err(format!("frequency {} not found", freq.inner)))?;
        Ok(engine.context().bis_len())
    }

    /// Get Seg (segment) count for a specific frequency.
    fn seg_count_for(&self, freq: &PyCFreq) -> PyResult<usize> {
        let engine = self.inner
            .get_engine_by_freq(&freq.inner)
            .ok_or_else(|| PyValueError::new_err(format!("frequency {} not found", freq.inner)))?;
        Ok(engine.context().segs.len())
    }

    /// Get bi-level ZS count for a specific frequency.
    fn zs_count_for(&self, freq: &PyCFreq) -> PyResult<usize> {
        let engine = self.inner
            .get_engine_by_freq(&freq.inner)
            .ok_or_else(|| PyValueError::new_err(format!("frequency {} not found", freq.inner)))?;
        Ok(engine.context().bzs.len())
    }

    /// Get bi-level BSP count for a specific frequency.
    fn bi_bsp_count_for(&self, freq: &PyCFreq) -> PyResult<usize> {
        let engine = self.inner
            .get_engine_by_freq(&freq.inner)
            .ok_or_else(|| PyValueError::new_err(format!("frequency {} not found", freq.inner)))?;
        Ok(engine.bi_bsp_count())
    }

    /// Get seg-level BSP count for a specific frequency.
    fn seg_bsp_count_for(&self, freq: &PyCFreq) -> PyResult<usize> {
        let engine = self.inner
            .get_engine_by_freq(&freq.inner)
            .ok_or_else(|| PyValueError::new_err(format!("frequency {} not found", freq.inner)))?;
        Ok(engine.seg_bsp_count())
    }

    fn __repr__(&self) -> String {
        let freqs: Vec<String> = self.inner.get_freqs().iter().map(|f| f.to_string()).collect();
        format!("CMultiChan(freqs={:?}, base={})", freqs, self.inner.base_freq())
    }
}

// ---------------------------------------------------------------------------
// Module definition
// ---------------------------------------------------------------------------

#[pyclass(name="CombinedKLine", module="chan_core_py", frozen)]
struct PyCombined {
    #[pyo3(get)] idx: usize,
    #[pyo3(get)] low: f64,
    #[pyo3(get)] high: f64,
    #[pyo3(get)] raw_low: f64,
    #[pyo3(get)] raw_high: f64,
    #[pyo3(get)] begin_idx: usize,
    #[pyo3(get)] end_idx: usize,
    #[pyo3(get)] fx: String,
}

#[pyclass(name="ReplayResult", module="chan_core_py", frozen)]
struct PyReplayResult {
    #[pyo3(get)] bars: usize,
    #[pyo3(get)] counts: Vec<(usize, usize, usize, usize)>,
    #[pyo3(get)] changed_at: Vec<usize>,
    states: Vec<Vec<PyBspInfo>>,
    #[pyo3(get)] final_bis: Vec<PyBi>,
}
#[pymethods]
impl PyReplayResult {
    fn bsp_changes(&self) -> Vec<Vec<PyBspInfo>> { self.states.clone() }
}

/// Replay contiguous completed bars entirely in Rust. Engine never crosses a thread boundary.
/// Inputs are copied once into owned vectors. BSP changes (including disappearance) are retained.
#[pyfunction]
#[pyo3(signature=(timestamps_ms, opens, highs, lows, closes, volumes, freq_seconds=60, config=None, capture_bsp=true))]
fn replay_batch(py: Python<'_>, timestamps_ms: Vec<i64>, opens: Vec<f64>, highs: Vec<f64>,
                lows: Vec<f64>, closes: Vec<f64>, volumes: Vec<f64>, freq_seconds: u32,
                config: Option<PyChanConfig>, capture_bsp: bool) -> PyResult<PyReplayResult> {
    let n = timestamps_ms.len();
    if freq_seconds == 0 || [opens.len(),highs.len(),lows.len(),closes.len(),volumes.len()].iter().any(|&v| v!=n) {
        return Err(PyValueError::new_err("positive frequency and equal column lengths required"));
    }
    for i in 0..n {
        validate_bar(opens[i],highs[i],lows[i],closes[i],volumes[i])?;
        if (i>0 && timestamps_ms[i] <= timestamps_ms[i-1]) || Utc.timestamp_millis_opt(timestamps_ms[i]).single().is_none() {
            return Err(PyValueError::new_err("timestamps must be valid and strictly increasing"));
        }
    }
    let cfg = config.map(|v| v.inner).unwrap_or_else(|| { let mut c = ChanConfig::default(); c.global_config.trigger_step = true; c });
    cfg.validate().map_err(|e| PyValueError::new_err(e.to_string()))?;
    if !cfg.global_config.trigger_step { return Err(PyValueError::new_err("replay_batch requires trigger_step=True")); }
    py.detach(move || {
        let mut engine = ChanEngine::new(cfg);
        let freq = CFreq::new(freq_seconds);
        let mut counts = Vec::with_capacity(n);
        let mut changes = Vec::new();
        let mut states = Vec::new();
        let mut previous = Vec::new();
        for i in 0..n {
            let klu = KLineUnit::from_valid_bar(i, freq, timestamps_ms[i], opens[i], highs[i], lows[i], closes[i], volumes[i]);
            engine.on_bar(&klu).map_err(chan_error_to_py)?;
            let ctx = engine.context();
            counts.push((ctx.klcs.len(), ctx.bis.len(), ctx.segs.len(), ctx.bzs.len()));
            if capture_bsp {
                let bsps = engine.get_bsp_list();
                let signature: Vec<_> = bsps.iter().map(|b| (b.element,b.klu_idx,b.is_buy,b.types)).collect();
                if signature != previous {
                    previous = signature;
                    changes.push(i);
                    states.push(bsps.into_iter().map(|inner| PyBspInfo{inner}).collect());
                }
            }
        }
        let ctx = engine.context();
        let bis = ctx.bis.iter().map(|b| PyBi::from_rust(b,ctx)).collect();
        Ok(PyReplayResult {bars:n, counts, changed_at:changes, states, final_bis:bis})
    })
}

#[pymodule]
fn _native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    m.add_class::<PyCombined>()?;
    m.add_class::<PyReplayResult>()?;
    m.add_function(wrap_pyfunction!(replay_batch, m)?)?;
    m.add_class::<PyBarData>()?;
    m.add_class::<PyKLineUnit>()?;
    m.add_class::<PyCFreq>()?;
    m.add_class::<PyBSPointType>()?;
    m.add_class::<PyChanConfig>()?;
    m.add_class::<PyBspInfo>()?;
    m.add_class::<PyBi>()?;
    m.add_class::<PySeg>()?;
    m.add_class::<PyZS>()?;
    m.add_class::<PyBarGenerator>()?;
    m.add_class::<PyChanEngine>()?;
    m.add_class::<PyEngineView>()?;
    m.add_class::<PyAnalysisContext>()?;
    m.add_class::<PyCMultiChanBuilder>()?;
    m.add_class::<PyCMultiChan>()?;

    m.add_function(wrap_pyfunction!(freq_start_time, m)?)?;
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    Ok(())
}
