// 指标缓存接口：集中指标扫描区间、缓存快照读写和重置逻辑。
use super::*;

impl CBi {
    /// 获取指标扫描所需的连续 KLU 区间。
    #[inline(always)]
    pub(crate) fn metric_klu_range(&self, ctx: &AnalysisCore) -> Result<(usize, usize)> {
        if let (Some(begin_idx), Some(end_idx)) = (
            self.endpoint_cache.metric_begin_klu_idx,
            self.endpoint_cache.metric_end_klu_idx,
        ) {
            return Ok((begin_idx, end_idx));
        }

        let begin_klu = self.get_begin_klu(ctx)?;
        let end_klu = self.get_end_klu(ctx)?;
        Ok((begin_klu.idx, end_klu.idx))
    }

    /// Member-based metrics include KLU outside the endpoint peaks. Appending
    /// to the final KLC must invalidate them even when peak indices stay fixed.
    pub(in crate::domain::structs::bi) fn refresh_member_metric_cache(&self, ctx: &AnalysisCore) {
        let bounds = (ctx.klcs[self.begin_klc_idx].klu_start_idx,
                      ctx.klcs[self.end_klc_idx].klu_end_idx);
        if self.metric_cache.get().member_bounds != Some(bounds) {
            self.reset_metric_cache();
            self.update_metric_cache(|cache| cache.member_bounds = Some(bounds));
        }
    }

    /// 获取当前笔级指标缓存快照。
    #[inline(always)]
    pub(in crate::domain::structs::bi) fn metric_cache_snapshot(&self) -> BiMetricCache {
        self.metric_cache.get()
    }

    /// 原地更新笔级指标缓存快照。
    #[inline(always)]
    pub(in crate::domain::structs::bi) fn update_metric_cache(
        &self,
        updater: impl FnOnce(&mut BiMetricCache),
    ) {
        let mut cache = self.metric_cache.get();
        updater(&mut cache);
        self.metric_cache.set(cache);
    }

    /// 重置笔级指标缓存。
    pub(in crate::domain::structs::bi) fn reset_metric_cache(&self) {
        self.metric_cache.set(BiMetricCache::default());
    }
}
