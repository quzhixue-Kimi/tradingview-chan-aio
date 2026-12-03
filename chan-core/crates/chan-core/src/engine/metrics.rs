// 计算并暴露引擎运行过程中的指标数据
use crate::common::TrendType;
use crate::domain::structs::{
    BollModel, BollTail, CMACD, CTrendModel, KDJ, KdjTail, MetricModelEnum, MetricModelList,
    MetricSnapshot, RSI, TrendTail,
};
use crate::{AnalysisContext, ChanConfig};

use super::ChanEngine;

impl ChanEngine {
    /// 初始化指标模型，根据配置参数创建
    pub(super) fn init_metric_models(config: &ChanConfig) -> MetricModelList {
        let mut models = MetricModelList::new();

        // 添加 MACD 指标，使用配置中的参数
        let macd = CMACD::new(
            config.indicators.macd.fast as i32,
            config.indicators.macd.slow as i32,
            config.indicators.macd.signal as i32,
        );
        models.add_macd(macd);

        // 添加 BOLL 指标，使用配置中的参数
        models.add_boll(BollModel::new(config.indicators.boll.period));

        // 添加趋势模型 - 根据配置中的均线周期
        for &period in &config.global_config.mean_metrics {
            models.add_trend_model(CTrendModel::new(TrendType::Mean, period as i32));
        }

        // 添加趋势模型 - 根据配置中的趋势指标周期
        for &period in &config.global_config.trend_metrics {
            models.add_trend_model(CTrendModel::new(TrendType::Max, period as i32));
            models.add_trend_model(CTrendModel::new(TrendType::Min, period as i32));
        }

        // 添加 RSI 指标，使用配置中的参数
        models.add_rsi(RSI::new(config.indicators.rsi.period));

        // 添加 KDJ 指标，使用配置中的参数
        models.add_kdj(KDJ::new(config.indicators.kdj.period));

        models
    }

    /// 原地刷新指标快照，复用趋势尾部缓冲。
    pub(super) fn capture_metric_snapshot_into(&self, snapshot: &mut MetricSnapshot) -> Option<()> {
        let metric_models = self.ctx.metric_models.as_ref()?;
        snapshot.macd_tail = None;
        snapshot.boll_tail = None;
        snapshot.rsi_tail = None;
        snapshot.kdj_tail = None;
        snapshot.trend_tails.clear();

        for model in &metric_models.models {
            match model {
                MetricModelEnum::Macd(macd) => {
                    snapshot.macd_tail = Some(macd.snapshot_tail());
                }
                MetricModelEnum::Boll(boll) => {
                    snapshot.boll_tail = Some(boll.snapshot_tail());
                }
                MetricModelEnum::TrendModel(trend) => {
                    snapshot.trend_tails.push(trend.snapshot_tail());
                }
                MetricModelEnum::Rsi(rsi) => {
                    snapshot.rsi_tail = Some(rsi.snapshot_tail());
                }
                MetricModelEnum::Kdj(kdj) => {
                    snapshot.kdj_tail = Some(kdj.snapshot_tail());
                }
            }
        }

        Some(())
    }

    /// 根据快照恢复指标状态，必要时从上下文重建
    pub(super) fn restore_metric_snapshot(
        metric_models: &mut MetricModelList,
        snapshot: &MetricSnapshot,
        ctx: &AnalysisContext,
    ) {
        for model in &mut metric_models.models {
            match model {
                MetricModelEnum::Macd(macd) => {
                    if let Some(tail) = &snapshot.macd_tail {
                        macd.restore_from_tail(tail);
                        if macd.len() < tail.len {
                            ChanEngine::rebuild_macd_from_ctx(macd, ctx);
                            macd.restore_from_tail(tail);
                        }
                    }
                }
                MetricModelEnum::Boll(boll) => {
                    if let Some(tail) = &snapshot.boll_tail {
                        ChanEngine::restore_boll_tail_from_ctx(boll, tail, ctx);
                    }
                }
                MetricModelEnum::TrendModel(trend) => {
                    if let Some(tail) = snapshot
                        .trend_tails
                        .iter()
                        .find(|tail| tail.trend_type == trend.trend_type && tail.t == trend.t)
                    {
                        ChanEngine::restore_trend_tail_from_ctx(trend, tail, ctx);
                    }
                }
                MetricModelEnum::Rsi(rsi) => {
                    if let Some(tail) = &snapshot.rsi_tail {
                        rsi.restore_from_tail(tail);
                        if rsi.close_arr.len() < tail.len {
                            ChanEngine::rebuild_rsi_from_ctx(rsi, ctx);
                            rsi.restore_from_tail(tail);
                        }
                    }
                }
                MetricModelEnum::Kdj(kdj) => {
                    if let Some(tail) = &snapshot.kdj_tail {
                        ChanEngine::restore_kdj_tail_from_ctx(kdj, tail, ctx);
                    }
                }
            }
        }
    }

    /// 由上下文重建 MACD（用于快照不完整场景）
    fn rebuild_macd_from_ctx(macd: &mut CMACD, ctx: &AnalysisContext) {
        let (fast, slow, signal) = macd.periods();
        *macd = CMACD::new(fast, slow, signal);
        for klu in &ctx.klus {
            macd.add(klu.close);
        }
    }

    /// 用上下文回放并恢复 BOLL 尾部状态
    fn restore_boll_tail_from_ctx(boll: &mut BollModel, tail: &BollTail, ctx: &AnalysisContext) {
        *boll = BollModel::new(tail.window);
        if tail.len_before == 0 {
            return;
        }
        let total = ctx.klus.len();
        assert!(
            total >= tail.len_before,
            "BOLL restore requires {} klines but ctx has {}",
            tail.len_before,
            total
        );
        let start = total - tail.len_before;
        for klu in ctx.klus.iter().skip(start) {
            boll.add(klu.close);
        }
    }

    /// 用上下文回放并恢复 KDJ 尾部状态
    fn restore_kdj_tail_from_ctx(kdj: &mut KDJ, tail: &KdjTail, ctx: &AnalysisContext) {
        let total = ctx.klus.len();
        assert!(
            total >= tail.len_before,
            "KDJ restore requires {} klines but ctx has {}",
            tail.len_before,
            total
        );
        let start = total - tail.len_before;
        let points = ctx.klus.iter().skip(start).map(|klu| (klu.high, klu.low));
        kdj.overwrite_tail_points_from_iter(tail.period, tail.len_before, points, &tail.pre_kdj);
    }

    /// 用上下文尾部精确恢复趋势模型窗口。
    ///
    /// `TrendModel` 只依赖最近 `len_before` 个 close；直接按当前 `ctx.klus`
    /// 尾部重放这一段，能避免增量 restore 在多次 provisional/final 切换后
    /// 遗留旧窗口头部的问题。
    fn restore_trend_tail_from_ctx(
        trend: &mut CTrendModel,
        tail: &TrendTail,
        ctx: &AnalysisContext,
    ) {
        *trend = CTrendModel::new(tail.trend_type, tail.t);
        if tail.len_before == 0 {
            return;
        }
        let total = ctx.klus.len();
        assert!(
            total >= tail.len_before,
            "Trend restore requires {} klines but ctx has {}",
            tail.len_before,
            total
        );
        let start = total - tail.len_before;
        for klu in ctx.klus.iter().skip(start) {
            let _ = trend.add(klu.close);
        }
    }
    /// 由上下文重建 RSI
    fn rebuild_rsi_from_ctx(rsi: &mut RSI, ctx: &AnalysisContext) {
        let period = rsi.period;
        *rsi = RSI::new(period);
        for klu in &ctx.klus {
            rsi.add(klu.close);
        }
    }
}
