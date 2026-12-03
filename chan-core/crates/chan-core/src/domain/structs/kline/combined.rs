// 合并 K 线：集中承载 CKLine 的序列化、范围查询与分型合法性校验。
use super::unit::KLineUnit;
use crate::{
    AnalysisCore,
    common::{
        CFreq, ChanError, ErrCode, FxCheckMethod, FxType, KLineCombineDir, Result, Timestamp,
    },
};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Serialize};

/// 合并 K 线（KLC），是 K 线单元的归并结果
#[derive(Debug, Clone)]
pub struct CKLine {
    /// Extreme-bar state, retained in incremental and persistent snapshots.
    pub is_extreme: bool,
    /// 合并 K 线索引
    pub idx: usize,
    /// 周期频率
    pub freq: CFreq,
    /// 起始时间戳
    pub time_begin: Timestamp,
    /// 结束时间戳
    pub time_end: Timestamp,
    /// 最高价
    pub high: f64,
    /// 最低价
    pub low: f64,
    /// 合并方向/关系
    pub direction: KLineCombineDir,
    /// 分型类型
    pub fx_type: FxType,
    /// 覆盖的 K 线单元起始索引
    pub klu_start_idx: usize,
    /// 覆盖的 K 线单元结束索引
    pub klu_end_idx: usize,
    /// 当前 KLC 内 MACD 正柱绝对值峰值缓存。
    ///
    /// 该字段只服务正式热路径性能优化，不承载额外业务语义。
    pub max_positive_macd_abs: f64,
    /// 当前 KLC 内 MACD 负柱绝对值峰值缓存。
    ///
    /// 该字段只服务正式热路径性能优化，不承载额外业务语义。
    pub max_negative_macd_abs: f64,
}

impl Serialize for CKLine {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let mut state = serializer.serialize_struct("CKLine", 13)?;
        state.serialize_field("is_extreme", &self.is_extreme)?;
        state.serialize_field("idx", &self.idx)?;
        state.serialize_field("freq", &self.freq)?;
        state.serialize_field("time_begin", &self.time_begin)?;
        state.serialize_field("time_end", &self.time_end)?;
        state.serialize_field("high", &self.high)?;
        state.serialize_field("low", &self.low)?;
        state.serialize_field("direction", &self.direction)?;
        state.serialize_field("fx_type", &self.fx_type)?;
        state.serialize_field("klu_start_idx", &self.klu_start_idx)?;
        state.serialize_field("klu_end_idx", &self.klu_end_idx)?;
        state.serialize_field("max_positive_macd_abs", &self.max_positive_macd_abs)?;
        state.serialize_field("max_negative_macd_abs", &self.max_negative_macd_abs)?;
        state.end()
    }
}

impl<'de> Deserialize<'de> for CKLine {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct Raw {
            #[serde(default)]
            is_extreme: bool,
            idx: usize,
            freq: CFreq,
            time_begin: Timestamp,
            time_end: Timestamp,
            high: f64,
            low: f64,
            direction: KLineCombineDir,
            fx_type: FxType,
            klu_start_idx: usize,
            klu_end_idx: usize,
            max_positive_macd_abs: f64,
            max_negative_macd_abs: f64,
        }

        let raw = Raw::deserialize(deserializer)?;
        if raw.freq.is_zero() {
            return Err(serde::de::Error::custom("freq missing or zero in CKLine"));
        }

        Ok(CKLine {
            is_extreme: raw.is_extreme,
            idx: raw.idx,
            freq: raw.freq,
            time_begin: raw.time_begin,
            time_end: raw.time_end,
            high: raw.high,
            low: raw.low,
            direction: raw.direction,
            fx_type: raw.fx_type,
            klu_start_idx: raw.klu_start_idx,
            klu_end_idx: raw.klu_end_idx,
            max_positive_macd_abs: raw.max_positive_macd_abs,
            max_negative_macd_abs: raw.max_negative_macd_abs,
        })
    }
}

/// 判断两个价格区间是否重叠。
///
/// `equal` 决定边界相等是否视为重叠。
fn has_overlap(low1: f64, high1: f64, low2: f64, high2: f64, equal: bool) -> bool {
    if equal {
        low1.max(low2) <= high1.min(high2)
    } else {
        low1.max(low2) < high1.min(high2)
    }
}

impl CKLine {
    /// 从单根 KLU 中提取 MACD 正/负柱峰值缓存。
    #[inline(always)]
    pub fn macd_peak_cache_from_klu(klu: &KLineUnit) -> (f64, f64) {
        match klu.metrics.macd.as_ref().map(|item| item.macd) {
            Some(macd) if macd > 0.0 => (macd.abs(), 0.0),
            Some(macd) if macd < 0.0 => (0.0, macd.abs()),
            _ => (0.0, 0.0),
        }
    }

    /// 从 K 线单元初始化合并 K 线。
    pub fn new(idx: usize, klu: &KLineUnit, direction: KLineCombineDir) -> Self {
        let (max_positive_macd_abs, max_negative_macd_abs) = Self::macd_peak_cache_from_klu(klu);
        CKLine {
            is_extreme: false,
            idx,
            freq: klu.freq,
            time_begin: klu.time,
            time_end: klu.time,
            high: klu.high,
            low: klu.low,
            direction,
            fx_type: FxType::Unknown,
            klu_start_idx: klu.idx,
            klu_end_idx: klu.idx,
            max_positive_macd_abs,
            max_negative_macd_abs,
        }
    }

    /// 计算覆盖的 K 线单元数量。
    pub fn klu_count(&self) -> usize {
        if self.klu_end_idx >= self.klu_start_idx {
            self.klu_end_idx - self.klu_start_idx + 1
        } else {
            0
        }
    }

    /// 对应 Python `CKLine.get_klu_min_low`。
    pub fn get_klu_min_low(&self, ctx: &AnalysisCore) -> Result<f64> {
        if self.klu_start_idx > self.klu_end_idx {
            return Err(ChanError::Logic(
                ErrCode::CommonError,
                format!(
                    "CKLine {} has invalid klu range: start {} > end {}",
                    self.idx, self.klu_start_idx, self.klu_end_idx
                ),
            ));
        }

        let mut min_low = f64::INFINITY;
        for klu_idx in self.klu_start_idx..=self.klu_end_idx {
            let klu = ctx.klus.get(klu_idx).ok_or_else(|| {
                ChanError::Logic(
                    ErrCode::CommonError,
                    format!("KLU index {} not found for CKLine {}", klu_idx, self.idx),
                )
            })?;
            if klu.low < min_low {
                min_low = klu.low;
            }
        }
        Ok(min_low)
    }

    /// 对应 Python `CKLine.get_klu_max_high`。
    pub fn get_klu_max_high(&self, ctx: &AnalysisCore) -> Result<f64> {
        if self.klu_start_idx > self.klu_end_idx {
            return Err(ChanError::Logic(
                ErrCode::CommonError,
                format!(
                    "CKLine {} has invalid klu range: start {} > end {}",
                    self.idx, self.klu_start_idx, self.klu_end_idx
                ),
            ));
        }

        let mut max_high = f64::NEG_INFINITY;
        for klu_idx in self.klu_start_idx..=self.klu_end_idx {
            let klu = ctx.klus.get(klu_idx).ok_or_else(|| {
                ChanError::Logic(
                    ErrCode::CommonError,
                    format!("KLU index {} not found for CKLine {}", klu_idx, self.idx),
                )
            })?;
            if klu.high > max_high {
                max_high = klu.high;
            }
        }
        Ok(max_high)
    }

    /// 校验分型匹配关系（端点是否可构成有效笔）。
    ///
    /// `self` 为潜在结束 KLC，`other` 为潜在起点 KLC。
    pub fn check_fx_valid(
        &self,
        ctx: &AnalysisCore,
        other: &CKLine,
        method: FxCheckMethod,
        for_virtual: bool,
    ) -> Result<bool> {
        if other.idx <= self.idx {
            return Err(ChanError::Logic(
                ErrCode::CommonError,
                format!(
                    "check_fx_valid: end KLC idx {} <= start KLC idx {}",
                    other.idx, self.idx
                ),
            ));
        }

        if for_virtual {
            match self.fx_type {
                FxType::Top => {
                    if other.direction != KLineCombineDir::Down {
                        return Ok(false);
                    }
                }
                FxType::Bottom => {
                    if other.direction != KLineCombineDir::Up {
                        return Ok(false);
                    }
                }
                _ => return Ok(false),
            }
        } else {
            match self.fx_type {
                FxType::Top => {
                    if other.fx_type != FxType::Bottom {
                        return Ok(false);
                    }
                }
                FxType::Bottom => {
                    if other.fx_type != FxType::Top {
                        return Ok(false);
                    }
                }
                _ => return Ok(false),
            }
        }

        let self_pre = self.pre(ctx)?;
        let self_next = self.next(ctx)?;
        let other_pre = other.pre(ctx)?;
        let other_next_opt = other.next(ctx)?;

        match self.fx_type {
            FxType::Top => self.check_top_fx_valid(
                other,
                method,
                for_virtual,
                self_pre,
                self_next,
                other_pre,
                other_next_opt,
            ),
            FxType::Bottom => self.check_bottom_fx_valid(
                other,
                method,
                for_virtual,
                self_pre,
                self_next,
                other_pre,
                other_next_opt,
            ),
            _ => Ok(false),
        }
    }

    /// 检查顶分型是否满足成笔要求。
    fn check_top_fx_valid(
        &self,
        other: &CKLine,
        method: FxCheckMethod,
        for_virtual: bool,
        self_pre: Option<&CKLine>,
        self_next: Option<&CKLine>,
        other_pre: Option<&CKLine>,
        other_next_opt: Option<&CKLine>,
    ) -> Result<bool> {
        if method == FxCheckMethod::Strict || method == FxCheckMethod::Totally {
            let other_needs_next = !for_virtual;
            if other_pre.is_none()
                || (other_needs_next && other_next_opt.is_none())
                || self_pre.is_none()
                || self_next.is_none()
            {
                return Ok(false);
            }

            let other_p = other_pre.expect("other_pre 已检查为 Some");
            let other_n_val = if other_needs_next {
                other_next_opt.expect("other_next_opt 已检查为 Some")
            } else {
                other
            };
            let self_p = self_pre.expect("self_pre 已检查为 Some");
            let self_n = self_next.expect("self_next 已检查为 Some");
            let end_range_high = if other_needs_next {
                fx_bound(&[other_p, other, other_n_val], true)
            } else {
                fx_bound(&[other_p, other], true)
            };
            let start_range_low = fx_bound(&[self_p, self, self_n], false);
            return if method == FxCheckMethod::Totally {
                Ok((if self.is_extreme {
                    start_range_low
                } else {
                    self.low
                }) > end_range_high)
            } else {
                Ok(self.high > end_range_high && other.low < start_range_low)
            };
        }

        if method == FxCheckMethod::Loose {
            let self_low = loose_fx_bound(self, self_pre, self_next, false);
            let other_high = loose_fx_bound(
                other,
                other_pre,
                if for_virtual { None } else { other_next_opt },
                true,
            );
            return Ok(self.high > other_high && other.low < self_low);
        }

        if method == FxCheckMethod::Half {
            return if let (Some(other_p), Some(self_n)) = (other_pre, self_next) {
                let end_range_high = fx_bound(&[other_p, other], true);
                let start_range_low = fx_bound(&[self, self_n], false);
                Ok(self.high > end_range_high && other.low < start_range_low)
            } else {
                Ok(false)
            };
        }

        Err(ChanError::NotImplemented(
            ErrCode::CommonError,
            format!("FxCheckMethod::{:?}", method),
        ))
    }

    /// 检查底分型是否满足成笔要求。
    fn check_bottom_fx_valid(
        &self,
        other: &CKLine,
        method: FxCheckMethod,
        for_virtual: bool,
        self_pre: Option<&CKLine>,
        self_next: Option<&CKLine>,
        other_pre: Option<&CKLine>,
        other_next_opt: Option<&CKLine>,
    ) -> Result<bool> {
        if method == FxCheckMethod::Strict || method == FxCheckMethod::Totally {
            let other_needs_next = !for_virtual;
            if other_pre.is_none()
                || (other_needs_next && other_next_opt.is_none())
                || self_pre.is_none()
                || self_next.is_none()
            {
                return Ok(false);
            }

            let other_p = other_pre.expect("other_pre 已检查为 Some");
            let other_n_val = if other_needs_next {
                other_next_opt.expect("other_next_opt 已检查为 Some")
            } else {
                other
            };
            let self_p = self_pre.expect("self_pre 已检查为 Some");
            let self_n = self_next.expect("self_next 已检查为 Some");
            let end_range_low = if other_needs_next {
                fx_bound(&[other_p, other, other_n_val], false)
            } else {
                fx_bound(&[other_p, other], false)
            };
            let start_range_high = fx_bound(&[self_p, self, self_n], true);
            return if method == FxCheckMethod::Totally {
                Ok((if self.is_extreme {
                    start_range_high
                } else {
                    self.high
                }) < end_range_low)
            } else {
                Ok(self.low < end_range_low && other.high > start_range_high)
            };
        }

        if method == FxCheckMethod::Loose {
            let self_high = loose_fx_bound(self, self_pre, self_next, true);
            let other_low = loose_fx_bound(
                other,
                other_pre,
                if for_virtual { None } else { other_next_opt },
                false,
            );
            return Ok(self.low < other_low && other.high > self_high);
        }

        if method == FxCheckMethod::Half {
            return if let (Some(other_p), Some(self_n)) = (other_pre, self_next) {
                let end_range_low = fx_bound(&[other_p, other], false);
                let start_range_high = fx_bound(&[self, self_n], true);
                Ok(self.low < end_range_low && other.high > start_range_high)
            } else {
                Ok(false)
            };
        }

        Err(ChanError::NotImplemented(
            ErrCode::CommonError,
            format!("FxCheckMethod::{:?}", method),
        ))
    }

    /// 返回前一根合并 K 线。
    fn pre<'a>(&self, ctx: &'a AnalysisCore) -> Result<Option<&'a CKLine>> {
        if self.idx == 0 {
            Ok(None)
        } else {
            match ctx.klcs.get(self.idx.saturating_sub(1)) {
                Some(klc) => Ok(Some(klc)),
                None => Err(ChanError::IndexError(
                    ErrCode::CommonError,
                    format!(
                        "pre(): KLine index {} not found for KLC {}",
                        self.idx.saturating_sub(1),
                        self.idx
                    ),
                )),
            }
        }
    }

    /// 返回后一根合并 K 线。
    fn next<'a>(&self, ctx: &'a AnalysisCore) -> Result<Option<&'a CKLine>> {
        match ctx.klcs.get(self.idx + 1) {
            Some(klc) => Ok(Some(klc)),
            None => Ok(None),
        }
    }

    /// 判断当前 KLC 与下一根 KLC 之间是否存在跳空。
    ///
    /// 对应 Python `CKLine.has_gap_with_next`，使用子 KLU 极值判断是否存在重叠。
    pub fn has_gap_with_next(&self, ctx: &AnalysisCore) -> Result<bool> {
        if let Some(next_klc) = ctx.klcs.get(self.idx + 1) {
            let self_min_low = self.get_klu_min_low(ctx)?;
            let self_max_high = self.get_klu_max_high(ctx)?;
            let next_min_low = next_klc.get_klu_min_low(ctx)?;
            let next_max_high = next_klc.get_klu_max_high(ctx)?;
            Ok(!has_overlap(
                self_min_low,
                self_max_high,
                next_min_low,
                next_max_high,
                true,
            ))
        } else {
            Ok(false)
        }
    }

    /// 获取极值 K 线单元，对应 Python `get_peak_klu`。
    pub fn get_peak_klu<'a>(&self, ctx: &'a AnalysisCore, is_high: bool) -> Result<&'a KLineUnit> {
        if is_high {
            for klu_idx in (self.klu_start_idx..=self.klu_end_idx).rev() {
                let klu = ctx.klus.get(klu_idx).unwrap();
                if klu.high == self.high {
                    return Ok(klu);
                }
            }
        } else {
            for klu_idx in (self.klu_start_idx..=self.klu_end_idx).rev() {
                let klu = ctx.klus.get(klu_idx).unwrap();
                if klu.low == self.low {
                    return Ok(klu);
                }
            }
        }

        Err(ChanError::Logic(
            ErrCode::CommonError,
            "找不到极值K线单元".to_string(),
        ))
    }
}

// Document phases 5/6: exclude extreme candidates; if all are extreme retain all.
fn fx_bound(klcs: &[&CKLine], high: bool) -> f64 {
    let has_regular = klcs.iter().any(|klc| !klc.is_extreme);
    klcs.iter()
        .filter(|klc| !has_regular || !klc.is_extreme)
        .map(|klc| if high { klc.high } else { klc.low })
        .fold(
            if high {
                f64::NEG_INFINITY
            } else {
                f64::INFINITY
            },
            |a, b| if high { a.max(b) } else { a.min(b) },
        )
}

fn loose_fx_bound(klc: &CKLine, pre: Option<&CKLine>, next: Option<&CKLine>, high: bool) -> f64 {
    if !klc.is_extreme {
        return if high { klc.high } else { klc.low };
    }
    let candidates: Vec<_> = [pre, Some(klc), next].into_iter().flatten().collect();
    fx_bound(&candidates, high)
}

#[cfg(test)]
mod extreme_fx_tests {
    use super::*;
    fn context(mirror: bool) -> AnalysisCore {
        let mut ctx = AnalysisCore::default();
        let ranges = [
            (19.0, 17.0),
            (20.0, -100.0),
            (19.0, 18.0),
            (18.0, 8.0),
            (16.0, 6.0),
            (15.0, 5.0),
            (14.0, 7.0),
        ];
        for (idx, (mut high, mut low)) in ranges.into_iter().enumerate() {
            if mirror {
                (high, low) = (300.0 - low, 300.0 - high);
            }
            let klu = KLineUnit::from_valid_bar(
                idx,
                CFreq::new(60),
                idx as i64,
                low,
                high,
                low,
                high,
                0.0,
            );
            let mut klc = CKLine::new(
                idx,
                &klu,
                if mirror {
                    KLineCombineDir::Up
                } else {
                    KLineCombineDir::Down
                },
            );
            klc.fx_type = if (idx == 1) != mirror {
                FxType::Top
            } else {
                FxType::Bottom
            };
            ctx.klus.push(klu);
            ctx.klcs.push(klc);
        }
        ctx
    }
    #[test]
    fn extreme_endpoint_filters_thresholds_in_all_methods_and_virtual_modes() {
        for mirror in [false, true] {
            for method in [
                FxCheckMethod::Half,
                FxCheckMethod::Loose,
                FxCheckMethod::Strict,
                FxCheckMethod::Totally,
            ] {
                for virtual_end in [false, true] {
                    let mut ctx = context(mirror);
                    assert!(
                        !ctx.klcs[1]
                            .check_fx_valid(&ctx, &ctx.klcs[5], method, virtual_end)
                            .unwrap()
                    );
                    ctx.klcs[1].is_extreme = true;
                    assert!(
                        ctx.klcs[1]
                            .check_fx_valid(&ctx, &ctx.klcs[5], method, virtual_end)
                            .unwrap(),
                        "{mirror} {method:?} {virtual_end}"
                    );
                }
            }
        }
    }
    #[test]
    fn extreme_neighbors_do_not_pollute_strict_thresholds() {
        let mut ctx = context(false);
        ctx.klcs[1].low = 10.0;
        ctx.klcs[2].low = -1000.0;
        ctx.klcs[4].high = 1000.0;
        assert!(
            !ctx.klcs[1]
                .check_fx_valid(&ctx, &ctx.klcs[5], FxCheckMethod::Strict, false)
                .unwrap()
        );
        ctx.klcs[2].is_extreme = true;
        ctx.klcs[4].is_extreme = true;
        assert!(
            ctx.klcs[1]
                .check_fx_valid(&ctx, &ctx.klcs[5], FxCheckMethod::Strict, false)
                .unwrap()
        );
    }
    #[test]
    fn all_extreme_candidates_fall_back_to_their_prices() {
        let mut ctx = context(false);
        for klc in &mut ctx.klcs {
            klc.is_extreme = true;
        }
        assert_eq!(
            fx_bound(&[&ctx.klcs[0], &ctx.klcs[1], &ctx.klcs[2]], false),
            -100.0
        );
        assert_eq!(
            fx_bound(&[&ctx.klcs[4], &ctx.klcs[5], &ctx.klcs[6]], true),
            16.0
        );
    }
}
