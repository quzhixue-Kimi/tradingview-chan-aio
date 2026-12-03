// 处理单根 Bar 的增量 apply 逻辑与合并规则
use super::ChanEngine;
use crate::common::Result;
use crate::pipeline::bar_generator::BarData;
use crate::{CFreq, KLineUnit, TradeInfo};

impl ChanEngine {
    /// 是否逐步计算（按 bar 触发虚笔）
    pub(crate) fn need_cal_step_by_step(&self) -> bool {
        self.config.global_config.trigger_step
    }

    /// 应用单根生成的 Bar（构建 KLineUnit 并交给 on_bar）
    pub(crate) fn apply_bar(&mut self, freq: &CFreq, generated_bar: &BarData) -> Result<()> {
        let klu_idx = self.ctx.kline_units_len();
        let mut trade_info = TradeInfo::new();
        trade_info.set_metric("volume", generated_bar.volume);

        let klu = KLineUnit::new(
            klu_idx,
            *freq,
            generated_bar.dt.timestamp_millis(),
            generated_bar.open,
            generated_bar.high,
            generated_bar.low,
            generated_bar.close,
            Some(trade_info),
            true,
        )?;

        self.on_bar(&klu)
    }

    /// pychan 语义别名：按给定周期推进一根普通 OHLCV bar。
    pub fn add_bar(&mut self, freq: CFreq, generated_bar: &BarData) -> Result<()> {
        self.apply_bar(&freq, generated_bar)
    }

    /// 兼容旧接口：按给定周期推进一根 bar。
    pub fn push_bar(&mut self, freq: CFreq, generated_bar: &BarData) -> Result<()> {
        self.add_bar(freq, generated_bar)
    }

    // 授权范围内的性能修复：提交态恢复必须避免逐 bar 克隆整份 EngineSnapshot。
    fn restore_committed_state(&mut self) {
        if let Some(snapshot) = self.last_committed_state.take() {
            self.restore_snapshot(&snapshot);
            self.last_committed_state = Some(snapshot);
        }
    }
    // 严禁修改，如果要修改，必须取得授权
    fn capture_snapshot_state(&mut self) {
        match self.last_committed_state.take() {
            Some(mut snapshot) => {
                self.capture_snapshot_into(&mut snapshot);
                self.last_committed_state = Some(snapshot);
            }
            None => {
                let snapshot = self.capture_snapshot();
                self.last_committed_state = Some(snapshot);
            }
        }
    }

    /// 丢弃未确认的自动快照尾部，回到上一次确认态
    pub fn rollback_uncommitted(&mut self) {
        self.restore_committed_state();
    }

    /// pychan `sure/unsure` 语义别名：丢弃未确认尾部，回到上一次确认态。
    pub fn rollback_unsure(&mut self) {
        self.rollback_uncommitted();
    }

    // apply_aligned_bar 严禁修改，如果要修改，必须取得授权
    pub(crate) fn apply_aligned_bar(
        &mut self,
        freq: &CFreq,
        bar: &BarData,
        is_final: bool,
    ) -> Result<()> {
        if self.last_committed_state.is_none() {
            self.capture_snapshot_state();
        }

        self.restore_committed_state();

        self.apply_bar(freq, bar)?;

        if is_final {
            self.capture_snapshot_state();
        }

        Ok(())
    }
}
