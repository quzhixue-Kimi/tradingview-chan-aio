// 快照生成、恢复与一致性校验实现
use crate::CFreq;
use crate::domain::structs::{EngineSnapshot, KLineSnapshot};
use crate::persist::EngineState;
use crate::{CBi, CSeg};

use super::ChanEngine;

impl ChanEngine {
    /// 转换为可持久化的 EngineState（用于落盘/恢复）
    pub(crate) fn to_state(&self, freq: CFreq) -> EngineState {
        EngineState {
            freq,
            config: self.config.clone(),
            ctx: self.ctx.clone(),
            bi_finder: self.bi_finder.clone(),
            seg_list: self.seg_list.clone(),
            segseg_list: self.segseg_list.clone(),
            bzs_list: self.bzs_list.clone(),
            szs_list: self.szs_list.clone(),
            kline_processor: self.kline_processor.clone(),
            bbs_snapshot: self.ctx.bbs_point_list.capture_full_snapshot(&self.ctx.core),
            sbs_snapshot: self.ctx.sbs_point_list.capture_full_snapshot(&self.ctx.core),
            last_sure_seg_start_bi_idx: self.last_sure_seg_start_bi_idx,
            last_sure_segseg_start_bi_idx: self.last_sure_segseg_start_bi_idx,
            step_calculation: self.step_calculation,
            last_committed_state: self.last_committed_state.clone(),
        }
    }

    /// 从持久化状态构建引擎
    pub(crate) fn from_state(state: EngineState) -> Self {
        let mut engine = ChanEngine::new(state.config.clone());
        engine.ctx.core = state.ctx.core;
        engine.bi_finder = state.bi_finder;
        engine.seg_list = state.seg_list;
        engine.segseg_list = state.segseg_list;
        engine.bzs_list = state.bzs_list;
        engine.szs_list = state.szs_list;
        engine.kline_processor = state.kline_processor;
        engine.step_calculation = state.step_calculation;
        engine.last_sure_seg_start_bi_idx = state.last_sure_seg_start_bi_idx;
        engine.last_sure_segseg_start_bi_idx = state.last_sure_segseg_start_bi_idx;
        engine.last_committed_state = state.last_committed_state;

        engine.ctx.restore_bi_bsp_snapshot(&state.bbs_snapshot);
        engine.ctx.restore_seg_bsp_snapshot(&state.sbs_snapshot);

        engine
    }

    /// 捕获增量快照（详见 docs/INCREMENTAL_SNAPSHOT_GUIDE.md）
    pub fn capture_snapshot(&mut self) -> EngineSnapshot {
        let mut snapshot = EngineSnapshot::default();
        self.capture_snapshot_into(&mut snapshot);
        snapshot
    }

    /// 原地刷新引擎快照，复用 committed 缓冲中的尾部向量与子快照容量。
    pub fn capture_snapshot_into(&mut self, snapshot: &mut EngineSnapshot) {
        snapshot.klu_len = self.ctx.klus.len();
        snapshot.klc = self.capture_kline_snapshot();
        snapshot.kline_processor = self.kline_processor.capture_state();
        self.bi_finder
            .take_snapshot_into(&self.ctx, &mut snapshot.bi);
        self.seg_list
            .take_snapshot_into(&self.ctx, &mut snapshot.seg);
        self.segseg_list
            .take_snapshot_into(&self.ctx, &mut snapshot.segseg);
        self.bzs_list
            .take_snapshot_into(&self.ctx, &mut snapshot.bzs);
        self.szs_list
            .take_snapshot_into(&self.ctx, &mut snapshot.szs);
        if self
            .capture_metric_snapshot_into(&mut snapshot.metric)
            .is_none()
        {
            snapshot.metric = Default::default();
        }
        snapshot.last_sure_seg_start_bi_idx = self.last_sure_seg_start_bi_idx;
        snapshot.last_sure_segseg_start_bi_idx = self.last_sure_segseg_start_bi_idx;
        snapshot.bbs_last_sure_pos = self.ctx.bi_bsp_last_sure_pos();
        snapshot.bbs_last_sure_seg_idx = self.ctx.bi_bsp_last_sure_seg_idx();
        snapshot.sbs_last_sure_pos = self.ctx.seg_bsp_last_sure_pos();
        snapshot.sbs_last_sure_seg_idx = self.ctx.seg_bsp_last_sure_seg_idx();
        self.ctx
            .capture_bi_bsp_snapshot_into(&mut snapshot.bbs_snapshot);
        self.ctx
            .capture_seg_bsp_snapshot_into(&mut snapshot.sbs_snapshot);
    }

    /// 根据增量快照恢复引擎状态
    pub fn restore_snapshot(&mut self, snapshot: &EngineSnapshot) {
        self.ctx.klus.truncate(snapshot.klu_len);
        self.restore_kline_snapshot(&snapshot.klc);
        self.bi_finder.restore_snapshot(&mut self.ctx, &snapshot.bi);
        self.seg_list.restore_snapshot(&mut self.ctx, &snapshot.seg);
        self.segseg_list
            .restore_snapshot(&mut self.ctx, &snapshot.segseg);
        self.bzs_list.restore_snapshot(&mut self.ctx, &snapshot.bzs);
        self.szs_list.restore_snapshot(&mut self.ctx, &snapshot.szs);

        if let Err(err) =
            Self::update_zs_in_seg::<CBi>(&mut self.ctx, false, &mut self.zs_update_scratch)
        {
            panic!("restore_snapshot: update_zs_in_seg<CBi> failed: {:?}", err);
        }
        if let Err(err) =
            Self::update_zs_in_seg::<CSeg<CBi>>(&mut self.ctx, false, &mut self.zs_update_scratch)
        {
            panic!(
                "restore_snapshot: update_zs_in_seg<CSeg<CBi>> failed: {:?}",
                err
            );
        }

        if let Some(mut metric_models) = self.ctx.metric_models.take() {
            ChanEngine::restore_metric_snapshot(&mut metric_models, &snapshot.metric, &self.ctx);
            self.ctx.metric_models = Some(metric_models);
        }

        self.kline_processor
            .restore_state(&snapshot.kline_processor);
        self.last_sure_seg_start_bi_idx = snapshot.last_sure_seg_start_bi_idx;
        self.last_sure_segseg_start_bi_idx = snapshot.last_sure_segseg_start_bi_idx;

        self.ctx.restore_bi_bsp_snapshot(&snapshot.bbs_snapshot);
        self.ctx.restore_seg_bsp_snapshot(&snapshot.sbs_snapshot);
    }

    /// 捕获合并 K 线的尾部快照
    fn capture_kline_snapshot(&self) -> KLineSnapshot {
        let klcs_len = self.ctx.klcs.len();
        let last_klc = self.ctx.klcs.last().cloned();
        let prev_fx_type = if klcs_len >= 2 {
            Some(self.ctx.klcs[klcs_len - 2].fx_type)
        } else {
            None
        };

        KLineSnapshot {
            klcs_len,
            last_klc,
            prev_fx_type,
        }
    }

    /// 恢复合并 K 线的尾部快照
    fn restore_kline_snapshot(&mut self, snapshot: &KLineSnapshot) {
        let target_len = snapshot.klcs_len;

        if self.ctx.klcs.len() > target_len {
            self.ctx.klcs.truncate(target_len);
        } else {
            debug_assert!(
                self.ctx.klcs.len() == target_len,
                "KLC length shorter ({}) than snapshot target ({})",
                self.ctx.klcs.len(),
                target_len
            );
        }

        if target_len == 0 {
            return;
        }

        if let Some(ref last_snapshot) = snapshot.last_klc {
            if self.ctx.klcs.len() == target_len {
                if let Some(current_last) = self.ctx.klcs.last_mut() {
                    *current_last = last_snapshot.clone();
                }
            } else if self.ctx.klcs.len() < target_len {
                // 应仅在调试场景出现，保持行为与断言一致
                self.ctx.klcs.push(last_snapshot.clone());
            }
        }

        if let (Some(prev_fx), true) = (snapshot.prev_fx_type, target_len >= 2) {
            if let Some(prev) = self.ctx.klcs.get_mut(target_len - 2) {
                prev.fx_type = prev_fx;
            }
        }
    }
}

#[cfg(test)]
mod segment_evidence_tests {
    use super::*;
    use crate::{BarData, ChanConfig};
    use chrono::DateTime;

    // Deterministic integer OHLC series. Expectations were obtained by streaming
    // each prefix through the pinned chan.py engine with the same configuration.
    fn check_prefix(bar_index: usize, seg_index: usize, expected: (usize, usize, bool)) {
        let mut config = ChanConfig::default();
        config.global_config.trigger_step = true;
        config.bi_config.is_strict = false;
        config.bi_config.bi_allow_sub_peak = false;
        config.bi_config.bi_allow_extreme = false;
        config.bi_config.gap_as_kl = true;
        let freq = CFreq::parse("15m").unwrap();
        let mut engine = ChanEngine::new(config);
        let mut restored = None::<ChanEngine>;
        let mut random = 1u32;
        let mut close = 10_000i32;
        for i in 0..=bar_index + 16 {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let open = close;
            close += ((random >> 16) % 101) as i32 - 50;
            let dt = DateTime::from_timestamp(1_640_995_200 + (i as i64 + 1) * 900, 0).unwrap();
            let bar = BarData::new(dt, open.into(), (open.max(close) + 7).into(),
                                   (open.min(close) - 5).into(), close.into(), 1.0);
            engine.push_bar(freq, &bar).unwrap();
            if let Some(resumed) = restored.as_mut() {
                resumed.push_bar(freq, &bar).unwrap();
                assert_eq!(segments(&engine), segments(resumed), "after restore at bar {i}");
                assert_bsp_equal(engine.bi_bsp_infos_with_t1_anchors(), resumed.bi_bsp_infos_with_t1_anchors());
                assert_bsp_equal(engine.seg_bsp_infos_with_t1_anchors(), resumed.seg_bsp_infos_with_t1_anchors());
            }
            if i == bar_index {
                assert_eq!(segments(&engine)[seg_index], expected);
                let bytes = bincode::serialize(&engine.to_state(freq)).unwrap();
                restored = Some(ChanEngine::from_state(bincode::deserialize(&bytes).unwrap()));
            }
        }
    }

    fn assert_bsp_equal(left: Vec<crate::domain::BspInfo>, right: Vec<crate::domain::BspInfo>) {
        assert_eq!(left.len(), right.len());
        for (mut a, mut b) in left.into_iter().zip(right) {
            // Features are serialized as a map; iteration order is not part of the result.
            assert_eq!(std::mem::take(&mut a.features).to_hash_map(),
                       std::mem::take(&mut b.features).to_hash_map());
            assert_eq!(a, b);
        }
    }

    fn segments(engine: &ChanEngine) -> Vec<(usize, usize, bool)> {
        engine.context().segs.iter()
            .map(|seg| (seg.start_element_id, seg.end_element_id, seg.is_sure))
            .collect()
    }

    #[test]
    fn virtual_extension_keeps_confirmation_evidence() {
        check_prefix(149, 0, (0, 2, true));
    }

    #[test]
    fn gap_requires_confirmation_of_reverse_evidence() {
        check_prefix(1681, 6, (48, 56, false));
    }
}
