// 热缓存：集中端点热缓存刷新、覆盖构建与尾端峰值写回。
use super::*;

impl CBi {
    /// 设置末端峰值索引，并清理冻结缓存。
    pub fn set_end_peak_idx(&mut self, idx: usize) {
        self.cached_end_klu_idx = Some(idx);
        self.frozen_end_klu_idx = None;
        self.reset_metric_cache();
    }

    /// 刷新正式热路径要用到的端点缓存。
    pub fn refresh_hot_cache(&mut self, ctx: &AnalysisCore) -> Result<()> {
        self.refresh_hot_cache_from_parts(&ctx.klcs, &ctx.klus)
    }

    /// 使用 `klcs/klus` 切片刷新正式热路径要用到的端点缓存。
    pub fn refresh_hot_cache_from_parts(
        &mut self,
        klcs: &[CKLine],
        klus: &[KLineUnit],
    ) -> Result<()> {
        let begin_klu_idx = match self.endpoint_cache.begin_klu_idx {
            Some(idx) => idx,
            None => Self::begin_peak_idx_for_parts(klcs, klus, self.begin_klc_idx, self.direction)?,
        };
        let end_klu_idx = match self.frozen_end_klu_idx.or(self.cached_end_klu_idx) {
            Some(idx) => idx,
            None => Self::end_peak_idx_for_parts(klcs, klus, self.end_klc_idx, self.direction)?,
        };

        let begin_klu = klus.get(begin_klu_idx).ok_or_else(|| {
            ChanError::Logic(
                ErrCode::ElementIndexOutOfBounds,
                format!(
                    "索引越界：begin_klu_idx({})超出了klus长度({})",
                    begin_klu_idx,
                    klus.len()
                ),
            )
        })?;
        let end_klu = klus.get(end_klu_idx).ok_or_else(|| {
            ChanError::Logic(
                ErrCode::ElementIndexOutOfBounds,
                format!(
                    "索引越界：end_klu_idx({})超出了klus长度({})",
                    end_klu_idx,
                    klus.len()
                ),
            )
        })?;
        let (begin_val, end_val, high, low) = if self.direction == Direction::Up {
            (begin_klu.low, end_klu.high, end_klu.high, begin_klu.low)
        } else {
            (begin_klu.high, end_klu.low, begin_klu.high, end_klu.low)
        };
        let klu_cnt = if end_klu_idx < begin_klu_idx {
            0
        } else {
            (end_klu_idx - begin_klu_idx + 1) as i32
        };

        self.endpoint_cache = BiEndpointCache {
            metric_begin_klu_idx: Some(begin_klu_idx),
            metric_end_klu_idx: Some(end_klu_idx),
            begin_klu_idx: Some(begin_klu_idx),
            end_klu_idx: Some(end_klu_idx),
            begin_val: Some(begin_val),
            end_val: Some(end_val),
            high: Some(high),
            low: Some(low),
            klu_cnt: Some(klu_cnt),
        };
        self.cached_end_klu_idx = Some(end_klu_idx);
        Ok(())
    }

    /// 基于当前笔状态和给定尾端覆盖，构建新的端点热缓存。
    pub(crate) fn build_endpoint_cache(
        &self,
        ctx: &AnalysisCore,
        end_klc_idx_override: Option<usize>,
        end_klu_idx_override: Option<usize>,
    ) -> Result<BiEndpointCache> {
        let begin_klu_idx = match self.endpoint_cache.begin_klu_idx {
            Some(idx) => idx,
            None => Self::begin_peak_idx_for(ctx, self.begin_klc_idx, self.direction)?,
        };
        let end_klc_idx = end_klc_idx_override.unwrap_or(self.end_klc_idx);
        let end_klu_idx = match end_klu_idx_override {
            Some(idx) => idx,
            None => match self.frozen_end_klu_idx.or(self.cached_end_klu_idx) {
                Some(idx) => idx,
                None => Self::end_peak_idx_for(ctx, end_klc_idx, self.direction)?,
            },
        };

        let begin_klu = ctx.klus.get(begin_klu_idx).ok_or_else(|| {
            ChanError::Logic(
                ErrCode::ElementIndexOutOfBounds,
                format!(
                    "索引越界：begin_klu_idx({})超出了klus长度({})",
                    begin_klu_idx,
                    ctx.klus.len()
                ),
            )
        })?;
        let end_klu = ctx.klus.get(end_klu_idx).ok_or_else(|| {
            ChanError::Logic(
                ErrCode::ElementIndexOutOfBounds,
                format!(
                    "索引越界：end_klu_idx({})超出了klus长度({})",
                    end_klu_idx,
                    ctx.klus.len()
                ),
            )
        })?;
        let (begin_val, end_val, high, low) = if self.direction == Direction::Up {
            (begin_klu.low, end_klu.high, end_klu.high, begin_klu.low)
        } else {
            (begin_klu.high, end_klu.low, begin_klu.high, end_klu.low)
        };
        Ok(BiEndpointCache {
            metric_begin_klu_idx: Some(begin_klu_idx),
            metric_end_klu_idx: Some(end_klu_idx),
            begin_klu_idx: Some(begin_klu_idx),
            end_klu_idx: Some(end_klu_idx),
            begin_val: Some(begin_val),
            end_val: Some(end_val),
            high: Some(high),
            low: Some(low),
            klu_cnt: Some(if end_klu_idx < begin_klu_idx {
                0
            } else {
                (end_klu_idx - begin_klu_idx + 1) as i32
            }),
        })
    }

    /// 单点应用新的端点热缓存。
    pub(in crate::domain::structs::bi) fn apply_endpoint_cache(
        &mut self,
        endpoint_cache: BiEndpointCache,
    ) {
        self.cached_end_klu_idx = endpoint_cache.end_klu_idx;
        self.endpoint_cache = endpoint_cache;
    }
}
