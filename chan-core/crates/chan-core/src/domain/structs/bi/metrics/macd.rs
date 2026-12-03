// MACD 指标：集中面积、峰值、半侧面积、差值、斜率与振幅计算。
use super::*;

impl CBi {
    /// 对应 Python `CBi.Cal_MACD_area()`。
    /// 计算 MACD 面积。
    pub fn cal_macd_area(&self, ctx: &AnalysisCore) -> Result<f64> {
        self.refresh_member_metric_cache(ctx);
        if let Some(cached) = self.metric_cache_snapshot().macd_area {
            return Ok(cached);
        }

        let mut s = 1e-7;
        let begin_klu = self.get_begin_klu(ctx)?;
        let end_klu = self.get_end_klu(ctx)?;

        for klu in &ctx.klus[begin_klu.idx..end_klu.idx + 1] {
            if let Some(macd_item) = &klu.metrics.macd {
                let macd_value = macd_item.macd;
                if (self.is_down() && macd_value < 0.0) || (self.is_up() && macd_value > 0.0) {
                    s += macd_value.abs();
                }
            }
        }

        self.update_metric_cache(|cache| cache.macd_area = Some(s));
        Ok(s)
    }

    /// 对应 Python `CBi.Cal_MACD_peak()`。
    /// 计算 MACD 峰值。
    pub fn cal_macd_peak(&self, ctx: &AnalysisCore) -> Result<f64> {
        self.refresh_member_metric_cache(ctx);
        if let Some(cached) = self.metric_cache_snapshot().macd_peak {
            return Ok(cached);
        }

        let mut peak = 1e-7;
        let (start_idx, end_idx) = (ctx.klcs[self.begin_klc_idx].klu_start_idx, ctx.klcs[self.end_klc_idx].klu_end_idx);

        for klu in &ctx.klus[start_idx..end_idx + 1] {
            if let Some(macd_item) = &klu.metrics.macd {
                let macd_value = macd_item.macd;
                if ((self.is_down() && macd_value < 0.0) || (self.is_up() && macd_value > 0.0))
                    && macd_value.abs() > peak
                {
                    peak = macd_value.abs();
                }
            }
        }

        self.update_metric_cache(|cache| cache.macd_peak = Some(peak));
        Ok(peak)
    }

    /// 对应 Python `CBi.Cal_MACD_half()`。
    /// 根据 `is_reverse` 决定计算正向还是反向半侧面积。
    pub fn cal_macd_half(&self, ctx: &AnalysisCore, is_reverse: bool) -> Result<f64> {
        if is_reverse {
            self.cal_macd_half_reverse(ctx)
        } else {
            self.cal_macd_half_obverse(ctx)
        }
    }

    /// 对应 Python `CBi.Cal_MACD_half_obverse()`。
    /// 计算 MACD 正向半侧面积。
    pub fn cal_macd_half_obverse(&self, ctx: &AnalysisCore) -> Result<f64> {
        self.refresh_member_metric_cache(ctx);
        if let Some(cached) = self.metric_cache_snapshot().macd_half_obverse {
            return Ok(cached);
        }

        let mut s = 1e-7;
        let begin_klu = self.get_begin_klu(ctx)?;
        let peak_macd = begin_klu
            .metrics
            .macd
            .as_ref()
            .map(|m| m.macd)
            .unwrap_or(0.0);

        let range_end = ctx.klcs[self.end_klc_idx].klu_end_idx;
        for klu in &ctx.klus[begin_klu.idx..range_end + 1] {
            if let Some(macd_item) = &klu.metrics.macd {
                let macd_value = macd_item.macd;
                if macd_value * peak_macd > 0.0 {
                    s += macd_value.abs();
                } else {
                    break;
                }
            } else {
                break;
            }
        }

        self.update_metric_cache(|cache| cache.macd_half_obverse = Some(s));
        Ok(s)
    }

    /// 对应 Python `CBi.Cal_MACD_half_reverse()`。
    /// 计算 MACD 反向半侧面积。
    pub fn cal_macd_half_reverse(&self, ctx: &AnalysisCore) -> Result<f64> {
        self.refresh_member_metric_cache(ctx);
        if let Some(cached) = self.metric_cache_snapshot().macd_half_reverse {
            return Ok(cached);
        }

        let mut s = 1e-7;
        let begin_klu = self.get_end_klu(ctx)?;
        let peak_macd = begin_klu
            .metrics
            .macd
            .as_ref()
            .map(|m| m.macd)
            .unwrap_or(0.0);

        let range_begin = ctx.klcs[self.begin_klc_idx].klu_start_idx;
        for klu in ctx.klus[range_begin..begin_klu.idx + 1].iter().rev() {
            if let Some(macd_item) = &klu.metrics.macd {
                let macd_value = macd_item.macd;
                if macd_value * peak_macd > 0.0 {
                    s += macd_value.abs();
                } else {
                    break;
                }
            } else {
                break;
            }
        }

        self.update_metric_cache(|cache| cache.macd_half_reverse = Some(s));
        Ok(s)
    }

    /// 对应 Python `CBi.Cal_MACD_diff()`。
    /// 计算 MACD 差值。
    pub fn cal_macd_diff(&self, ctx: &AnalysisCore) -> Result<f64> {
        self.refresh_member_metric_cache(ctx);
        if let Some(cached) = self.metric_cache_snapshot().macd_diff {
            return Ok(cached);
        }

        let mut max_val = f64::NEG_INFINITY;
        let mut min_val = f64::INFINITY;
        let (start_idx, end_idx) = (ctx.klcs[self.begin_klc_idx].klu_start_idx, ctx.klcs[self.end_klc_idx].klu_end_idx);

        for klu in &ctx.klus[start_idx..end_idx + 1] {
            if let Some(macd_item) = &klu.metrics.macd {
                let macd_value = macd_item.macd;
                if macd_value > max_val {
                    max_val = macd_value;
                }
                if macd_value < min_val {
                    min_val = macd_value;
                }
            }
        }

        let result = max_val - min_val;
        self.update_metric_cache(|cache| cache.macd_diff = Some(result));
        Ok(result)
    }

    /// 对应 Python `CBi.Cal_MACD_slope()`。
    /// 计算 MACD 斜率。
    pub fn cal_macd_slope(&self, ctx: &AnalysisCore) -> Result<f64> {
        self.refresh_member_metric_cache(ctx);
        if let Some(cached) = self.metric_cache_snapshot().macd_slope {
            return Ok(cached);
        }

        let begin_klu = self.get_begin_klu(ctx)?;
        let end_klu = self.get_end_klu(ctx)?;

        let result = if self.is_up() {
            if end_klu.high == 0.0 || (end_klu.idx == begin_klu.idx) {
                0.0
            } else {
                (end_klu.high - begin_klu.low)
                    / end_klu.high
                    / ((end_klu.idx - begin_klu.idx + 1) as f64)
            }
        } else if begin_klu.high == 0.0 || (end_klu.idx == begin_klu.idx) {
            0.0
        } else {
            (begin_klu.high - end_klu.low)
                / begin_klu.high
                / ((end_klu.idx - begin_klu.idx + 1) as f64)
        };

        self.update_metric_cache(|cache| cache.macd_slope = Some(result));
        Ok(result)
    }

    /// 对应 Python `CBi.Cal_MACD_amp()`。
    /// 计算 MACD 振幅。
    pub fn cal_macd_amp(&self, ctx: &AnalysisCore) -> Result<f64> {
        self.refresh_member_metric_cache(ctx);
        if let Some(cached) = self.metric_cache_snapshot().macd_amp {
            return Ok(cached);
        }

        let begin_klu = self.get_begin_klu(ctx)?;
        let end_klu = self.get_end_klu(ctx)?;

        let result = if self.is_down() {
            if begin_klu.high == 0.0 {
                0.0
            } else {
                (begin_klu.high - end_klu.low) / begin_klu.high
            }
        } else if begin_klu.low == 0.0 {
            0.0
        } else {
            (end_klu.high - begin_klu.low) / begin_klu.low
        };

        self.update_metric_cache(|cache| cache.macd_amp = Some(result));
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{CFreq, DataField, FxType, KLineCombineDir, KLineType};
    use crate::domain::structs::{CMacdItem, Metrics, TradeInfo};

    fn macd_item(macd: f64) -> CMacdItem {
        CMacdItem {
            fast_ema: 0.0,
            slow_ema: 0.0,
            dif: 0.0,
            dea: 0.0,
            macd,
        }
    }

    fn klu(idx: usize, high: f64, low: f64, macd: f64, rsi: f64, volume: f64) -> KLineUnit {
        let mut klu = KLineUnit::new(
            idx,
            CFreq::from_kl_type(KLineType::Min1),
            idx as i64,
            (high + low) / 2.0,
            high,
            low,
            (high + low) / 2.0,
            Some(TradeInfo::with_volume(volume)),
            true,
        )
        .expect("valid KLU");
        klu.metrics = Metrics {
            macd: Some(macd_item(macd)),
            rsi: Some(rsi),
            ..Metrics::default()
        };
        klu
    }

    fn build_ctx_and_bi() -> (AnalysisCore, CBi) {
        let mut klus = vec![
            klu(0, 3.0, 2.0, 100.0, 999.0, 1000.0),
            klu(1, 3.0, 1.0, 2.0, 10.0, 10.0),
            klu(2, 4.0, 1.5, 3.0, 20.0, 20.0),
            klu(3, 5.0, 2.0, 4.0, 30.0, 30.0),
            klu(4, 6.0, 2.5, 5.0, 40.0, 40.0),
            klu(5, 5.5, 3.0, 100.0, 999.0, 1000.0),
        ];
        for klu in &mut klus[0..=2] {
            klu.parent_klc_idx = Some(0);
        }
        for klu in &mut klus[3..=5] {
            klu.parent_klc_idx = Some(1);
        }

        let mut begin_klc = CKLine::new(0, &klus[0], KLineCombineDir::Up);
        begin_klc.fx_type = FxType::Bottom;
        begin_klc.klu_start_idx = 0;
        begin_klc.klu_end_idx = 2;
        begin_klc.high = 4.0;
        begin_klc.low = 1.0;
        begin_klc.max_positive_macd_abs = 100.0;

        let mut end_klc = CKLine::new(1, &klus[3], KLineCombineDir::Up);
        end_klc.fx_type = FxType::Top;
        end_klc.klu_start_idx = 3;
        end_klc.klu_end_idx = 5;
        end_klc.high = 6.0;
        end_klc.low = 2.0;
        end_klc.max_positive_macd_abs = 100.0;

        let ctx = AnalysisCore {
            klus,
            klcs: vec![begin_klc, end_klc],
            ..AnalysisCore::default()
        };
        let mut bi = CBi::new(0, &ctx.klcs[0], &ctx.klcs[1], true).expect("valid BI");
        bi.refresh_hot_cache(&ctx).expect("valid hot cache");
        (ctx, bi)
    }

    #[test]
    fn legal_rsi_flat_zero_and_tiny_denominators() {
        let (mut ctx, mut bi) = build_ctx_and_bi();
        for unit in &mut ctx.klus {
            unit.metrics.rsi = Some(50.0);
            unit.metrics.macd = Some(macd_item(0.0));
        }
        assert_eq!(bi.cal_rsi(&ctx).unwrap(), 50.0);
        assert_eq!(bi.cal_macd_diff(&ctx).unwrap(), 0.0);
        assert_eq!(bi.cal_macd_area(&ctx).unwrap(), 1e-7);
        assert_eq!(bi.cal_macd_peak(&ctx).unwrap(), 1e-7);
        bi.direction = crate::common::Direction::Down;
        for value in [0.0, 1e-12] {
            for unit in &mut ctx.klus { unit.metrics.rsi = Some(value); }
            bi.reset_metric_cache();
            assert_eq!(bi.cal_rsi(&ctx).unwrap(), 10000.0 / (value + 1e-7));
        }
    }

    #[test]
    fn member_append_invalidates_metrics_with_unchanged_endpoints() {
        let (mut ctx, bi) = build_ctx_and_bi();
        assert_eq!(bi.cal_macd_peak(&ctx).unwrap(), 100.0);
        let endpoints = (bi.get_begin_klu(&ctx).unwrap().idx, bi.get_end_klu(&ctx).unwrap().idx);
        let mut added = klu(6, 5.0, 3.5, 200.0, 75.0, 10.0);
        added.parent_klc_idx = Some(1);
        ctx.klus.push(added);
        ctx.klcs[1].klu_end_idx = 6;
        assert_eq!(endpoints, (bi.get_begin_klu(&ctx).unwrap().idx, bi.get_end_klu(&ctx).unwrap().idx));
        assert_eq!(bi.cal_macd_peak(&ctx).unwrap(), 200.0);
        assert_eq!(bi.cal_macd_diff(&ctx).unwrap(), 198.0);
        assert!((bi.cal_macd_half_obverse(&ctx).unwrap() - 314.0000001).abs() < 1e-12);
        assert!((bi.cal_macd_area(&ctx).unwrap() - 14.0000001).abs() < 1e-12);
    }

    #[test]
    fn bi_metrics_scan_only_actual_klu_range() {
        let (ctx, bi) = build_ctx_and_bi();

        assert!((bi.cal_macd_area(&ctx).unwrap() - 14.0000001).abs() < 1e-12);
        assert!((bi.cal_macd_peak(&ctx).unwrap() - 100.0).abs() < 1e-12);
        assert!((bi.cal_macd_half_obverse(&ctx).unwrap() - 114.0000001).abs() < 1e-12);
        assert!((bi.cal_macd_half_reverse(&ctx).unwrap() - 114.0000001).abs() < 1e-12);
        assert!((bi.cal_macd_diff(&ctx).unwrap() - 98.0).abs() < 1e-12);
        assert!((bi.cal_rsi(&ctx).unwrap() - 999.0).abs() < 1e-12);
        assert!(
            (bi.cal_macd_trade_metric(&ctx, DataField::Volume, false)
                .unwrap()
                - 2100.0)
                .abs()
                < 1e-12
        );
        assert!(
            (bi.cal_macd_trade_metric(&ctx, DataField::Volume, true)
                .unwrap()
                - 525.0)
                .abs()
                < 1e-12
        );
    }
}
