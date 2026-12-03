// 指标派发：集中 `Element` 层面对 MACD/RSI/交易指标的统一派发。
use super::*;

impl CBi {
    /// 对应 Python `CBi.cal_macd_metric()`。
    /// 统一派发 MACD、RSI 与交易类指标。
    pub(super) fn element_cal_macd_metric(
        &self,
        ctx: &AnalysisCore,
        macd_algo: MACDAlgo,
        is_reverse: bool,
    ) -> Result<f64> {
        match macd_algo {
            MACDAlgo::Area => Ok(self.cal_macd_half(ctx, is_reverse)?),
            MACDAlgo::Peak => Ok(self.cal_macd_peak(ctx)?),
            MACDAlgo::FullArea => Ok(self.cal_macd_area(ctx)?),
            MACDAlgo::Diff => Ok(self.cal_macd_diff(ctx)?),
            MACDAlgo::Slope => Ok(self.cal_macd_slope(ctx)?),
            MACDAlgo::Amp => Ok(self.cal_macd_amp(ctx)?),
            MACDAlgo::Amount => Ok(self.cal_macd_trade_metric(ctx, DataField::Turnover, false)?),
            MACDAlgo::Volume => Ok(self.cal_macd_trade_metric(ctx, DataField::Volume, false)?),
            MACDAlgo::VolumeAvg => Ok(self.cal_macd_trade_metric(ctx, DataField::Volume, true)?),
            MACDAlgo::AmountAvg => {
                Ok(self.cal_macd_trade_metric(ctx, DataField::Turnover, true)?)
            }
            MACDAlgo::TurnrateAvg => {
                Ok(self.cal_macd_trade_metric(ctx, DataField::Turnrate, true)?)
            }
            MACDAlgo::Rsi => Ok(self.cal_rsi(ctx)?),
        }
    }
}
