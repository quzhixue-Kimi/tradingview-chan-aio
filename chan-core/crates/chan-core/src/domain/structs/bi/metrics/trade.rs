// 交易指标：集中成交量、成交额与换手率相关统计逻辑。
use super::*;

impl CBi {
    /// 对应 Python `CBi.Cal_MACD_trade_metric()`。
    /// 计算成交额、成交量与换手率相关指标。
    pub fn cal_macd_trade_metric(
        &self,
        ctx: &AnalysisCore,
        metric: DataField,
        cal_avg: bool,
    ) -> Result<f64> {
        self.refresh_member_metric_cache(ctx);
        let cached = match (metric, cal_avg) {
            (DataField::Turnover, false) => self.metric_cache_snapshot().turnover_sum,
            (DataField::Volume, false) => self.metric_cache_snapshot().volume_sum,
            (DataField::Volume, true) => self.metric_cache_snapshot().volume_avg,
            (DataField::Turnover, true) => self.metric_cache_snapshot().turnover_avg,
            (DataField::Turnrate, true) => self.metric_cache_snapshot().turnrate_avg,
            (DataField::Turnrate, false) => None,
        };
        if let Some(cached) = cached {
            return Ok(cached);
        }

        let mut s = 0.0;
        let klu_cnt = self.get_klu_cnt(ctx);
        let (start_idx, end_idx) = (ctx.klcs[self.begin_klc_idx].klu_start_idx, ctx.klcs[self.end_klc_idx].klu_end_idx);

        for klu in &ctx.klus[start_idx..end_idx + 1] {
            if let Some(v) = klu.trade_info.get_data_field(metric) {
                s += v;
            } else {
                return Ok(0.0);
            }
        }

        let result = if cal_avg && klu_cnt > 0 {
            s / (klu_cnt as f64)
        } else {
            s
        };

        self.update_metric_cache(|cache| match (metric, cal_avg) {
            (DataField::Turnover, false) => cache.turnover_sum = Some(result),
            (DataField::Volume, false) => cache.volume_sum = Some(result),
            (DataField::Volume, true) => cache.volume_avg = Some(result),
            (DataField::Turnover, true) => cache.turnover_avg = Some(result),
            (DataField::Turnrate, true) => cache.turnrate_avg = Some(result),
            (DataField::Turnrate, false) => {}
        });
        Ok(result)
    }
}
