// 笔端点读取：集中起止值、峰值 KLU、端点快照与高低点查询。
use super::*;

impl CBi {
    // pychan/Bi/Bi.py: def get_begin_val(self)
    #[inline(always)]
    pub(super) fn element_get_begin_val(&self, ctx: &AnalysisCore) -> f64 {
        if let Some(value) = self.endpoint_cache.begin_val {
            return value;
        }
        if self.direction == Direction::Up {
            self.get_begin_klu(ctx)
                .map(|klu| klu.low)
                .unwrap_or_else(|_| ctx.klcs[self.begin_klc_idx].low)
        } else {
            self.get_begin_klu(ctx)
                .map(|klu| klu.high)
                .unwrap_or_else(|_| ctx.klcs[self.begin_klc_idx].high)
        }
    }

    // pychan/Bi/Bi.py: def get_end_val(self)
    #[inline(always)]
    pub(super) fn element_get_end_val(&self, ctx: &AnalysisCore) -> f64 {
        if let Some(value) = self.endpoint_cache.end_val {
            return value;
        }
        if self.direction == Direction::Up {
            self.get_end_klu(ctx)
                .map(|klu| klu.high)
                .unwrap_or_else(|_| ctx.klcs[self.end_klc_idx].high)
        } else {
            self.get_end_klu(ctx)
                .map(|klu| klu.low)
                .unwrap_or_else(|_| ctx.klcs[self.end_klc_idx].low)
        }
    }

    // pychan/Bi/Bi.py: def get_begin_klu(self) -> CKLine_Unit
    #[inline(always)]
    pub(super) fn element_get_begin_klu<'ctx_lifetime>(
        &self,
        ctx: &'ctx_lifetime AnalysisCore,
    ) -> crate::common::Result<&'ctx_lifetime KLineUnit> {
        if let Some(klu_idx) = self.endpoint_cache.begin_klu_idx {
            return ctx.klus.get(klu_idx).ok_or_else(|| {
                crate::common::ChanError::Logic(
                    crate::common::ErrCode::ElementIndexOutOfBounds,
                    format!(
                        "索引越界：begin_klu_idx({})超出了klus长度({})",
                        klu_idx,
                        ctx.klus.len()
                    ),
                )
            });
        }

        let begin_klc = ctx.get_kline(self.begin_klc_idx)?;
        let find_low_for_up_begin = self.direction == Direction::Up;
        begin_klc.get_peak_klu(ctx, !find_low_for_up_begin)
    }

    /// 直接返回笔级端点快照，优先复用笔内热缓存。
    #[inline(always)]
    pub(super) fn element_endpoint_snapshot(
        &self,
        ctx: &AnalysisCore,
    ) -> crate::common::Result<crate::domain::structs::element::ElementEndpointSnapshot> {
        if let (Some(begin_klu_idx), Some(end_klu_idx), Some(high), Some(low)) = (
            self.endpoint_cache.begin_klu_idx,
            self.frozen_end_klu_idx
                .or(self.endpoint_cache.end_klu_idx)
                .or(self.cached_end_klu_idx),
            self.endpoint_cache.high,
            self.endpoint_cache.low,
        ) {
            return Ok(crate::domain::structs::element::ElementEndpointSnapshot {
                begin_klu_idx,
                end_klu_idx,
                high,
                low,
            });
        }

        let begin_klu_idx = match self.endpoint_cache.begin_klu_idx {
            Some(idx) => idx,
            None => Self::begin_peak_idx_for(ctx, self.begin_klc_idx, self.direction)?,
        };
        let end_klu_idx = match self.frozen_end_klu_idx.or(self.cached_end_klu_idx) {
            Some(idx) => idx,
            None => Self::end_peak_idx_for(ctx, self.end_klc_idx, self.direction)?,
        };
        let begin_klu = ctx.klus.get(begin_klu_idx).ok_or_else(|| {
            crate::common::ChanError::Logic(
                crate::common::ErrCode::ElementIndexOutOfBounds,
                format!(
                    "索引越界：begin_klu_idx({})超出了klus长度({})",
                    begin_klu_idx,
                    ctx.klus.len()
                ),
            )
        })?;
        let end_klu = ctx.klus.get(end_klu_idx).ok_or_else(|| {
            crate::common::ChanError::Logic(
                crate::common::ErrCode::ElementIndexOutOfBounds,
                format!(
                    "索引越界：end_klu_idx({})超出了klus长度({})",
                    end_klu_idx,
                    ctx.klus.len()
                ),
            )
        })?;
        let (high, low) = if self.direction == Direction::Up {
            (end_klu.high, begin_klu.low)
        } else {
            (begin_klu.high, end_klu.low)
        };
        Ok(crate::domain::structs::element::ElementEndpointSnapshot {
            begin_klu_idx,
            end_klu_idx,
            high,
            low,
        })
    }

    // pychan/Bi/Bi.py: def get_end_klu(self) -> CKLine_Unit
    #[inline(always)]
    pub(super) fn element_get_end_klu<'ctx_lifetime>(
        &self,
        ctx: &'ctx_lifetime AnalysisCore,
    ) -> crate::common::Result<&'ctx_lifetime KLineUnit> {
        if let Some(klu_idx) = self.frozen_end_klu_idx.or(self.cached_end_klu_idx) {
            return ctx.klus.get(klu_idx).ok_or_else(|| {
                crate::common::ChanError::Logic(
                    crate::common::ErrCode::ElementIndexOutOfBounds,
                    format!(
                        "索引越界：cached_end_klu_idx({})超出了klus长度({})",
                        klu_idx,
                        ctx.klus.len()
                    ),
                )
            });
        }

        let idx = Self::end_peak_idx_for(ctx, self.end_klc_idx, self.direction)?;
        ctx.klus.get(idx).ok_or_else(|| {
            crate::common::ChanError::Logic(
                crate::common::ErrCode::ElementIndexOutOfBounds,
                format!(
                    "索引越界：end_peak_idx({})超出了klus长度({})",
                    idx,
                    ctx.klus.len()
                ),
            )
        })
    }

    // pychan/Bi/Bi.py: def _high(self)
    #[inline(always)]
    pub(super) fn element_high(&self, ctx: &AnalysisCore) -> f64 {
        if let Some(value) = self.endpoint_cache.high {
            return value;
        }
        if self.direction == Direction::Up {
            self.get_end_klu(ctx)
                .map(|klu| klu.high)
                .unwrap_or_else(|_| ctx.klcs[self.end_klc_idx].high)
        } else {
            self.get_begin_klu(ctx)
                .map(|klu| klu.high)
                .unwrap_or_else(|_| ctx.klcs[self.begin_klc_idx].high)
        }
    }

    // pychan/Bi/Bi.py: def _low(self)
    #[inline(always)]
    pub(super) fn element_low(&self, ctx: &AnalysisCore) -> f64 {
        if let Some(value) = self.endpoint_cache.low {
            return value;
        }
        if self.direction == Direction::Up {
            self.get_begin_klu(ctx)
                .map(|klu| klu.low)
                .unwrap_or_else(|_| ctx.klcs[self.begin_klc_idx].low)
        } else {
            self.get_end_klu(ctx)
                .map(|klu| klu.low)
                .unwrap_or_else(|_| ctx.klcs[self.end_klc_idx].low)
        }
    }

    // pychan/Bi/Bi.py: def amp(self)
    pub(super) fn element_amp(&self, ctx: &AnalysisCore) -> f64 {
        (self.get_end_val(ctx) - self.get_begin_val(ctx)).abs()
    }

    // pychan/Bi/Bi.py: def get_klu_cnt(self)
    pub(super) fn element_get_klu_cnt(&self, ctx: &AnalysisCore) -> i32 {
        if let Some(value) = self.endpoint_cache.klu_cnt {
            return value;
        }
        match (self.get_end_klu(ctx), self.get_begin_klu(ctx)) {
            (Ok(end_klu), Ok(begin_klu)) => (end_klu.idx - begin_klu.idx + 1) as i32,
            _ => 0,
        }
    }
}
