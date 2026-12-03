// 线段数值指标：集中斜率、振幅、跨度与 MACD 相关计算。
use super::super::*;

impl<T: Element + ElementProvider> CSeg<T> {
    /// 计算 K 线单位斜率，对齐 Python `cal_klu_slope`。
    pub fn cal_klu_slope(&self, ctx: &AnalysisCore) -> f64 {
        debug_assert!(
            self.end_element_id > self.start_element_id,
            "CSeg cal_klu_slope assert failed: end_element_id <= start_element_id"
        );

        let end_val = self.get_end_val(ctx);
        let begin_val = self.get_begin_val(ctx);
        let end_klu = match self.get_end_klu(ctx) {
            Ok(klu) => klu,
            Err(_) => return 0.0,
        };
        let begin_klu = match self.get_begin_klu(ctx) {
            Ok(klu) => klu,
            Err(_) => return 0.0,
        };

        let klu_span = end_klu.idx - begin_klu.idx;
        if begin_val.abs() < 1e-9 || klu_span == 0 {
            return 0.0;
        }

        (end_val - begin_val) / (klu_span as f64) / begin_val
    }

    /// 计算线段振幅，对齐 Python `cal_amp`。
    pub fn cal_amp(&self, ctx: &AnalysisCore) -> f64 {
        let begin_val = self.get_begin_val(ctx);
        if begin_val.abs() < 1e-9 {
            return 0.0;
        }
        (self.get_end_val(ctx) - begin_val) / begin_val
    }

    /// 计算线段内部元素数量，对齐 Python `cal_bi_cnt`。
    pub fn cal_element_cnt(&self, ctx: &AnalysisCore) -> i32 {
        let _ = ctx;
        self.end_element_id.abs_diff(self.start_element_id) as i32 + 1
    }

    /// 计算 MACD 斜率，对齐 Python `Cal_MACD_slope`。
    pub fn cal_macd_slope(&self, ctx: &AnalysisCore) -> f64 {
        if let Some(value) = self.metric_cache.get().macd_slope {
            return value;
        }

        let begin_klu = match self.get_begin_klu(ctx) {
            Ok(klu) => klu,
            Err(_) => return 0.0,
        };
        let end_klu = match self.get_end_klu(ctx) {
            Ok(klu) => klu,
            Err(_) => return 0.0,
        };

        let value = if self.is_up() {
            self.cal_up_macd_slope(begin_klu, end_klu)
        } else {
            self.cal_down_macd_slope(begin_klu, end_klu)
        };

        let mut metric_cache = self.metric_cache.get();
        metric_cache.macd_slope = Some(value);
        self.metric_cache.set(metric_cache);
        value
    }

    /// 计算 MACD 振幅，对齐 Python `Cal_MACD_amp`。
    pub fn cal_macd_amp(&self, ctx: &AnalysisCore) -> f64 {
        if let Some(value) = self.metric_cache.get().macd_amp {
            return value;
        }

        let begin_klu = match self.get_begin_klu(ctx) {
            Ok(klu) => klu,
            Err(_) => return 0.0,
        };
        let end_klu = match self.get_end_klu(ctx) {
            Ok(klu) => klu,
            Err(_) => return 0.0,
        };

        let value = if self.is_down() {
            self.cal_down_macd_amp(begin_klu, end_klu)
        } else {
            self.cal_up_macd_amp(begin_klu, end_klu)
        };

        let mut metric_cache = self.metric_cache.get();
        metric_cache.macd_amp = Some(value);
        self.metric_cache.set(metric_cache);
        value
    }

    /// 计算上升线段的 MACD 斜率。
    fn cal_up_macd_slope(&self, begin_klu: &KLineUnit, end_klu: &KLineUnit) -> f64 {
        let klu_cnt = end_klu.idx - begin_klu.idx + 1;
        if end_klu.high.abs() < 1e-9 || klu_cnt == 0 {
            return 0.0;
        }
        (end_klu.high - begin_klu.low) / end_klu.high / (klu_cnt as f64)
    }

    /// 计算下降线段的 MACD 斜率。
    fn cal_down_macd_slope(&self, begin_klu: &KLineUnit, end_klu: &KLineUnit) -> f64 {
        let klu_cnt = end_klu.idx - begin_klu.idx + 1;
        if begin_klu.high.abs() < 1e-9 || klu_cnt == 0 {
            return 0.0;
        }
        (begin_klu.high - end_klu.low) / begin_klu.high / (klu_cnt as f64)
    }

    /// 计算上升线段的 MACD 振幅。
    fn cal_up_macd_amp(&self, begin_klu: &KLineUnit, end_klu: &KLineUnit) -> f64 {
        if begin_klu.low.abs() < 1e-9 {
            return 0.0;
        }
        (end_klu.high - begin_klu.low) / begin_klu.low
    }

    /// 计算下降线段的 MACD 振幅。
    fn cal_down_macd_amp(&self, begin_klu: &KLineUnit, end_klu: &KLineUnit) -> f64 {
        if begin_klu.high.abs() < 1e-9 {
            return 0.0;
        }
        (begin_klu.high - end_klu.low) / begin_klu.high
    }
}
