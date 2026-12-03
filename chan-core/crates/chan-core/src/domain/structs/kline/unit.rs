// 原始 K 线单元：集中承载 KLineUnit 的序列化、合法性校验和指标落地。
use super::super::math::{MetricModelEnum, MetricModelList, Metrics};
use super::trade_info::TradeInfo;
use crate::common::{CFreq, ChanError, ErrCode, KLineType, Result, Timestamp};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Serialize};

/// 原始 K 线单元（未合并）
#[derive(Debug, Clone)]
pub struct KLineUnit {
    /// 全局索引
    pub idx: usize,
    /// 周期频率
    pub freq: CFreq,
    /// 时间戳
    pub time: Timestamp,
    /// 开盘价
    pub open: f64,
    /// 最高价
    pub high: f64,
    /// 最低价
    pub low: f64,
    /// 收盘价
    pub close: f64,
    /// 交易附加信息
    pub trade_info: TradeInfo,
    /// 所属合并 K 线索引
    pub parent_klc_idx: Option<usize>,
    /// 是否触发涨跌停/特殊限制标记
    pub limit_flag: bool,
    /// 指标计算结果缓存
    pub metrics: Metrics,
}

impl Serialize for KLineUnit {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let mut state = serializer.serialize_struct("KLineUnit", 11)?;
        state.serialize_field("idx", &self.idx)?;
        state.serialize_field("freq", &self.freq)?;
        state.serialize_field("time", &self.time)?;
        state.serialize_field("open", &self.open)?;
        state.serialize_field("high", &self.high)?;
        state.serialize_field("low", &self.low)?;
        state.serialize_field("close", &self.close)?;
        state.serialize_field("trade_info", &self.trade_info)?;
        state.serialize_field("parent_klc_idx", &self.parent_klc_idx)?;
        state.serialize_field("limit_flag", &self.limit_flag)?;
        state.serialize_field("metrics", &self.metrics)?;
        state.end()
    }
}

impl KLineUnit {
    #[allow(clippy::too_many_arguments)]
    /// 构建新的 K 线单元并执行合法性检查。
    pub fn new(
        idx: usize,
        freq: CFreq,
        time: Timestamp,
        open: f64,
        high: f64,
        low: f64,
        close: f64,
        trade_info: Option<TradeInfo>,
        autofix: bool,
    ) -> Result<Self> {
        let mut klu = KLineUnit {
            idx,
            freq,
            time,
            open,
            high,
            low,
            close,
            trade_info: trade_info.unwrap_or_default(),
            parent_klc_idx: None,
            limit_flag: false,
            metrics: Metrics::default(),
        };

        klu.check(autofix)?;
        Ok(klu)
    }

    /// 基于已验证合法的 `BarData` 直接构建 `KLineUnit`。
    ///
    /// 该入口只服务热路径性能优化：当调用方已经确认 OHLC 合法时，
    /// 可以跳过 `check()` 的重复校验与自动修复分支。
    #[inline(always)]
    pub fn from_valid_bar(
        idx: usize,
        freq: CFreq,
        time: Timestamp,
        open: f64,
        high: f64,
        low: f64,
        close: f64,
        volume: f64,
    ) -> Self {
        debug_assert!(high >= open && high >= close, "high 必须不小于 open/close");
        debug_assert!(low <= open && low <= close, "low 必须不大于 open/close");
        debug_assert!(high >= low, "high 必须不小于 low");
        Self {
            idx,
            freq,
            time,
            open,
            high,
            low,
            close,
            trade_info: TradeInfo::with_volume(volume),
            parent_klc_idx: None,
            limit_flag: false,
            metrics: Metrics::default(),
        }
    }

    /// 反序列化后补齐频率字段并保持派生字段一致。
    pub fn backfill_freq(&mut self) {
        if self.freq.is_zero() {
            self.freq = CFreq::from_kl_type(KLineType::Min1);
        }
    }

    /// 校验 OHLC 合法性（必要时可自动修复）。
    pub fn check(&mut self, autofix: bool) -> Result<()> {
        if self.high < self.open || self.high < self.close {
            if autofix {
                self.high = self.open.max(self.close);
            } else {
                return Err(ChanError::KlDataInvalid(
                    ErrCode::KlDataInvalid,
                    format!(
                        "K线(idx={})的high值({})小于open({})或close({})",
                        self.idx, self.high, self.open, self.close
                    ),
                ));
            }
        }

        if self.low > self.open || self.low > self.close {
            if autofix {
                self.low = self.open.min(self.close);
            } else {
                return Err(ChanError::KlDataInvalid(
                    ErrCode::KlDataInvalid,
                    format!(
                        "K线(idx={})的low值({})大于open({})或close({})",
                        self.idx, self.low, self.open, self.close
                    ),
                ));
            }
        }

        if self.high < self.low {
            if autofix {
                std::mem::swap(&mut self.high, &mut self.low);
            } else {
                return Err(ChanError::KlDataInvalid(
                    ErrCode::KlDataInvalid,
                    format!(
                        "K线(idx={})的high值({})小于low值({})",
                        self.idx, self.high, self.low
                    ),
                ));
            }
        }

        Ok(())
    }

    /// 设置所属合并 K 线索引。
    pub fn set_parent_klc_idx(&mut self, idx: usize) {
        self.parent_klc_idx = Some(idx);
    }

    /// 获取所属合并 K 线索引。
    pub fn get_parent_klc_idx(&self) -> Option<usize> {
        self.parent_klc_idx
    }

    /// 设置指标模型，处理各种类型的指标。
    ///
    /// 对应 Python `KLine_Unit.set_metric`。
    pub fn set_metric(&mut self, metric_model_lst: &mut MetricModelList) -> Result<()> {
        for model in &mut metric_model_lst.models {
            match model {
                MetricModelEnum::Macd(macd) => {
                    self.metrics.macd = Some(macd.add(self.close));
                }
                MetricModelEnum::TrendModel(trend_model) => {
                    self.metrics
                        .trend
                        .entry(trend_model.trend_type)
                        .or_default();

                    if let Ok(value) = trend_model.add(self.close)
                        && let Some(map) = self.metrics.trend.get_mut(&trend_model.trend_type)
                    {
                        map.insert(trend_model.t, value);
                    }
                }
                MetricModelEnum::Boll(boll) => {
                    self.metrics.boll = Some(boll.add(self.close));
                }
                MetricModelEnum::Rsi(rsi) => {
                    self.metrics.rsi = Some(rsi.add(self.close));
                }
                MetricModelEnum::Kdj(kdj) => {
                    self.metrics.kdj = Some(kdj.add(self.high, self.low, self.close));
                }
            }
        }

        Ok(())
    }
}

impl<'de> Deserialize<'de> for KLineUnit {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct Raw {
            idx: usize,
            freq: CFreq,
            time: Timestamp,
            open: f64,
            high: f64,
            low: f64,
            close: f64,
            trade_info: TradeInfo,
            parent_klc_idx: Option<usize>,
            limit_flag: bool,
            metrics: Metrics,
        }

        let raw = Raw::deserialize(deserializer)?;
        if raw.freq.is_zero() {
            return Err(serde::de::Error::custom(
                "freq missing or zero in KLineUnit",
            ));
        }

        let mut klu = KLineUnit {
            idx: raw.idx,
            freq: raw.freq,
            time: raw.time,
            open: raw.open,
            high: raw.high,
            low: raw.low,
            close: raw.close,
            trade_info: raw.trade_info,
            parent_klc_idx: raw.parent_klc_idx,
            limit_flag: raw.limit_flag,
            metrics: raw.metrics,
        };
        klu.backfill_freq();
        Ok(klu)
    }
}
