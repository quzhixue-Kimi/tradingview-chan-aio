// RSI 指标：集中笔级 RSI 统计逻辑。
use super::*;

impl CBi {
    /// 对应 Python `CBi.Cal_Rsi()`。
    /// 计算 RSI 值。
    pub fn cal_rsi(&self, ctx: &AnalysisCore) -> Result<f64> {
        self.refresh_member_metric_cache(ctx);
        if let Some(cached) = self.metric_cache_snapshot().rsi {
            return Ok(cached);
        }

        let mut min_rsi = f64::INFINITY;
        let mut max_rsi = f64::NEG_INFINITY;
        let mut has_rsi = false;

        let (start_idx, end_idx) = (ctx.klcs[self.begin_klc_idx].klu_start_idx, ctx.klcs[self.end_klc_idx].klu_end_idx);
        let klu_slice = &ctx.klus[start_idx..end_idx + 1];

        for klu in klu_slice {
            if let Some(rsi) = klu.metrics.rsi {
                has_rsi = true;
                if rsi < min_rsi {
                    min_rsi = rsi;
                }
                if rsi > max_rsi {
                    max_rsi = rsi;
                }
            }
        }

        let result = if self.is_down() {
            if has_rsi {
                10000.0 / (min_rsi + 1e-7)
            } else {
                0.0
            }
        } else if has_rsi {
            max_rsi
        } else {
            0.0
        };

        self.update_metric_cache(|cache| cache.rsi = Some(result));
        Ok(result)
    }
}
