// 管理多通道引擎生命周期与调度
use crate::common::{CFreq, Result};
use crate::persist::{
    EngineState, MultiStateBlob, PersistError, RestoreError, STATE_VERSION, StateMeta, TimelineCp,
};
use crate::pipeline::bar_generator::BarData;
use crate::{AnalysisContext, ChanConfig, ChanEngine, ChanError, ErrCode, KLineUnit};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};

use super::aligner::{AlignedBar, MultiTimeframeAligner};

/// 默认按天采样时间线（基础周期 1m 时约等于每日）
pub const DEFAULT_TIMELINE_STRIDE: usize = 1440;
/// 关闭时间线锚点的步长哨兵值。
pub const DISABLED_TIMELINE_STRIDE: usize = 0;
#[cfg(test)]
pub(super) mod timing_support {
    use std::cell::RefCell;

    thread_local! {
        pub static EVENTS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    pub fn push(event: impl Into<String>) {
        EVENTS.with(|log| log.borrow_mut().push(event.into()))
    }

    pub fn drain() -> Vec<String> {
        EVENTS.with(|log| std::mem::take(&mut *log.borrow_mut()))
    }
}

/// 只读引擎视图，提供周期、上下文和配置访问
pub struct EngineView<'a> {
    /// 对应周期
    freq: CFreq,
    /// 引擎引用
    engine: &'a ChanEngine,
}

impl<'a> EngineView<'a> {
    /// 获取周期
    pub fn freq(&self) -> CFreq {
        self.freq
    }

    /// 获取只读上下文
    pub fn context(&self) -> &'a AnalysisContext {
        self.engine.context()
    }

    /// 获取配置
    pub fn config(&self) -> &'a ChanConfig {
        &self.engine.config
    }

    /// 暴露底层引擎的只读引用，便于示例/调试读取统计信息
    pub fn engine(&self) -> &'a ChanEngine {
        self.engine
    }
}

/// 多周期引擎管理器：负责对齐、分发与快照持久化
pub struct CMultiChan {
    /// 周期配置映射表
    configs: HashMap<CFreq, ChanConfig>,
    /// 频率到引擎索引的映射
    freq_index_map: HashMap<CFreq, usize>,
    /// 需要分析的周期列表，按照周期秒数从小到大排序
    lv_list: Vec<CFreq>,
    /// 基础周期，用于生成更高级别的K线
    base_freq: CFreq,
    /// 存储各个周期的缠论引擎
    engines: Vec<ChanEngine>,
    /// 多周期对齐器
    aligner: MultiTimeframeAligner,
    /// 是否启用自动快照
    auto_snapshot_enabled: bool,
    /// 时间线快照步长（按基础周期 bar 数）
    timeline_stride: usize,
    /// 时间线快照序列（按 bar_id 递增），用于历史回退选择最近锚点
    timeline: Vec<TimelineCp>,
}

impl CMultiChan {
    /// 返回构建器入口，兼容旧调用路径。
    pub fn builder(base_freq: CFreq) -> crate::multi_chan::CMultiChanBuilder {
        crate::multi_chan::CMultiChanBuilder::new(base_freq)
    }

    /// 创建新的多周期缠论分析器
    ///
    /// # Arguments
    ///
    /// * `lv_list` - 需要分析的周期列表
    /// * `configs` - 周期配置映射表，为每个周期提供对应的配置
    /// * `base_freq` - 基础周期，用于生成更高级别的K线，默认使用lv_list中的最小周期
    ///
    /// **建议**：优先使用 [`CMultiChanBuilder`](crate::multi_chan::CMultiChanBuilder) 构造，以便显式指定周期列表与快照开关。
    pub fn new(
        lv_list: Vec<CFreq>,
        configs: HashMap<CFreq, ChanConfig>,
        base_freq: Option<CFreq>,
    ) -> Result<Self> {
        // 参数校验
        if lv_list.is_empty() {
            return Err(ChanError::Config(
                ErrCode::ConfigError,
                "lv_list cannot be empty".to_string(),
            ));
        }

        // 校验配置完整性：确保每个周期都有对应的配置
        let missing: Vec<String> = lv_list
            .iter()
            .filter(|freq| !configs.contains_key(freq))
            .map(|freq| freq.to_string())
            .collect();
        if !missing.is_empty() {
            return Err(ChanError::Config(
                ErrCode::ConfigError,
                format!(
                    "Configuration missing for frequency: {}",
                    missing.join(", ")
                ),
            ));
        }

        // 去重并按周期从小到大排序
        let mut deduped: Vec<CFreq> = {
            let mut seen = HashSet::new();
            let mut list = Vec::new();
            for freq in lv_list {
                if seen.insert(freq.to_seconds()) {
                    list.push(freq);
                }
            }
            list
        };
        deduped.sort_by_key(CFreq::to_seconds);

        // 设置基础周期，如果未指定则使用最小周期
        let base_freq = base_freq.unwrap_or(deduped[0]);

        let aligner = MultiTimeframeAligner::new(deduped.clone(), Some(base_freq))?;
        let freq_index_map: HashMap<CFreq, usize> = deduped
            .iter()
            .enumerate()
            .map(|(idx, freq)| (*freq, idx))
            .collect();

        // 默认启用自动快照；可由构建器或上层显式关闭
        let auto_snapshot_enabled = true;
        let timeline_stride = DEFAULT_TIMELINE_STRIDE;

        let mut multi_chan = CMultiChan {
            configs,
            freq_index_map,
            lv_list: deduped,
            base_freq,
            engines: Vec::new(),
            aligner,
            auto_snapshot_enabled,
            timeline_stride,
            timeline: Vec::new(),
        };

        // 初始化数据结构
        multi_chan.do_init()?;

        Ok(multi_chan)
    }

    /// 初始化内部数据结构
    fn do_init(&mut self) -> Result<()> {
        self.engines.clear();
        self.engines.reserve(self.lv_list.len());
        // 为每个周期初始化相应的数据结构
        for freq in self.lv_list.iter() {
            // 从配置映射表中获取对应周期的配置
            let engine_config = self
                .configs
                .get(freq)
                .ok_or_else(|| {
                    ChanError::Config(
                        ErrCode::ConfigError,
                        format!("Config for frequency {} not found", freq),
                    )
                })?
                .clone();

            // 创建缠论引擎
            let engine = ChanEngine::new(engine_config);
            self.engines.push(engine);
        }

        // 重置对齐器，清空内部聚合状态
        self.aligner = MultiTimeframeAligner::new(self.lv_list.clone(), Some(self.base_freq))?;
        self.timeline.clear();

        Ok(())
    }

    /// 处理基础 bar 并返回对齐结果
    fn push_bar_with_aligned(&mut self, bar: &BarData) -> Result<Vec<AlignedBar>> {
        let aligned = self.aligner.on_bar(bar)?;
        for item in &aligned {
            let idx = *self.freq_index_map.get(&item.freq).ok_or_else(|| {
                ChanError::Logic(
                    ErrCode::CommonError,
                    format!("engine index not found for frequency {}", item.freq),
                )
            })?;

            self.process_aligned_bar(idx, item)?;
        }
        Ok(aligned)
    }

    /// 处理基础 bar（不返回对齐结果）
    pub fn push_bar(&mut self, bar: &BarData) -> Result<()> {
        self.push_bar_with_aligned(bar).map(|_| ())?;
        self.maybe_record_timeline_checkpoint();
        Ok(())
    }

    /// pychan 语义别名：输入一根基础周期 bar 并触发多级计算。
    pub fn trigger_load_bar(&mut self, bar: &BarData) -> Result<()> {
        self.push_bar(bar)
    }

    /// pychan 语义别名：对应 `CMultiChan.trigger_load()` 的单 bar 入口。
    pub fn trigger_load(&mut self, bar: &BarData) -> Result<()> {
        self.trigger_load_bar(bar)
    }

    /// 将对齐后的 bar 分发给对应引擎
    fn process_aligned_bar(&mut self, idx: usize, aligned: &AlignedBar) -> Result<()> {
        self.apply_bar_for_freq(idx, &aligned.freq, &aligned.bar, aligned.is_final)
    }

    /// 根据周期与快照策略应用 bar
    fn apply_bar_for_freq(
        &mut self,
        idx: usize,
        freq: &CFreq,
        bar: &BarData,
        is_final: bool,
    ) -> Result<()> {
        let snapshot_mode = self.auto_snapshot_enabled && *freq != self.base_freq;
        if !snapshot_mode && !is_final {
            return Ok(());
        }
        let engine = self.engines.get_mut(idx).ok_or_else(|| {
            ChanError::Logic(
                ErrCode::CommonError,
                format!(
                    "Engine not found for index {} while processing freq {}",
                    idx, freq
                ),
            )
        })?;
        if snapshot_mode {
            engine.apply_aligned_bar(freq, bar, is_final)?;
        } else {
            engine.apply_bar(freq, bar)?;
        }

        Self::after_engine_on_bar(idx, freq, bar, is_final);

        Ok(())
    }

    fn after_engine_on_bar(_idx: usize, _freq: &CFreq, _bar: &BarData, _is_final: bool) {
        #[cfg(test)]
        if _is_final {
            timing_support::push(format!("idx={}|on_bar|freq={}|dt={}", _idx, _freq, _bar.dt));
        }
    }

    /// 记录时间线锚点（用于历史回放）
    fn maybe_record_timeline_checkpoint(&mut self) {
        if self.timeline_stride == 0 {
            return;
        }

        let base_idx = match self.freq_index_map.get(&self.base_freq) {
            Some(idx) => *idx,
            None => return,
        };

        let Some(base_engine) = self.engines.get(base_idx) else {
            return;
        };
        if base_engine.context().klus.is_empty() {
            return;
        }
        let last_bar_id = base_engine.context().klus.len() - 1;

        // 仅在“已处理条数”达到 stride 整倍数时落锚，避免首条和偏移锚点。
        if (last_bar_id + 1) % self.timeline_stride != 0 {
            return;
        }

        let base_start_ts = base_engine
            .context()
            .klus
            .first()
            .map(|k| k.time / 1_000) // k.time 为毫秒，这里统一存秒
            .unwrap_or(0);

        let anchor_bar_ts = base_engine
            .context()
            .klus
            .get(last_bar_id)
            .map(|k| k.time / 1_000) // 毫秒转秒
            .unwrap_or(base_start_ts);

        let aligner_state = self.aligner.to_state();
        let mut snapshots = Vec::with_capacity(self.engines.len());
        for (freq, engine) in self.lv_list.iter().copied().zip(self.engines.iter_mut()) {
            let snapshot = if self.auto_snapshot_enabled && freq != self.base_freq {
                engine
                    .last_committed_state
                    .clone()
                    .unwrap_or_else(|| engine.capture_snapshot())
            } else {
                engine.capture_snapshot()
            };
            snapshots.push(snapshot);
        }

        self.timeline.push(TimelineCp {
            bar_id: last_bar_id,
            klc_offset: last_bar_id,
            bar_ts: anchor_bar_ts,
            aligner: aligner_state,
            snapshots,
        });
    }

    /// 设置是否启用自动快照（主要用于对比测试场景）
    pub fn set_auto_snapshot_enabled(&mut self, enabled: bool) {
        self.auto_snapshot_enabled = enabled;
    }

    /// 设置时间线快照步长（基础周期 bar 数）；`0` 表示关闭时间线锚点。
    pub fn set_timeline_stride(&mut self, stride: usize) -> Result<()> {
        self.timeline_stride = stride;
        Ok(())
    }

    /// 获取时间线步长
    pub fn timeline_stride(&self) -> usize {
        self.timeline_stride
    }

    /// 丢弃所有非基础周期的未确认尾部（仅在 auto snapshot 开启时有效）
    pub fn rollback_uncommitted(&mut self) {
        if !self.auto_snapshot_enabled {
            return;
        }

        for (idx, freq) in self.lv_list.iter().enumerate() {
            if *freq == self.base_freq {
                continue;
            }

            if let Some(engine) = self.engines.get_mut(idx) {
                engine.rollback_uncommitted();
            }
        }
    }

    /// pychan `sure/unsure` 语义别名：丢弃非基础周期未确认尾部。
    pub fn rollback_unsure(&mut self) {
        self.rollback_uncommitted();
    }

    /// 通过索引获取对应的缠论引擎
    pub fn get_engine(&self, index: usize) -> Option<&ChanEngine> {
        self.engines.get(index)
    }

    /// 读取次级别 KLU 所属的父级别 KLU，对齐 pychan `klu.sup_kl` 的查询语义。
    ///
    /// Rust 当前不在 KLU 对象内保存跨级引用；这里基于多周期管理器中的时间窗口派生。
    pub fn klu_parent(
        &self,
        child_freq: &CFreq,
        child_klu_idx: usize,
        parent_freq: &CFreq,
    ) -> Option<&KLineUnit> {
        if parent_freq.to_seconds() <= child_freq.to_seconds() {
            return None;
        }

        let child = self
            .get_engine_by_freq(child_freq)?
            .context()
            .klus
            .get(child_klu_idx)?;
        let parent_engine = self.get_engine_by_freq(parent_freq)?;
        let parents = &parent_engine.context().klus;
        let parent_idx = Self::find_parent_klu_index(parents, child.time, *parent_freq)?;
        parents.get(parent_idx)
    }

    /// 读取父级别 KLU 覆盖的次级别 KLU 列表，对齐 pychan `klu.sub_kl_list` 的查询语义。
    ///
    /// Rust 当前不在 KLU 对象内保存跨级引用；这里基于多周期管理器中的时间窗口派生。
    pub fn klu_children(
        &self,
        parent_freq: &CFreq,
        parent_klu_idx: usize,
        child_freq: &CFreq,
    ) -> Vec<&KLineUnit> {
        if parent_freq.to_seconds() <= child_freq.to_seconds() {
            return Vec::new();
        }

        let Some(parent_engine) = self.get_engine_by_freq(parent_freq) else {
            return Vec::new();
        };
        let parents = &parent_engine.context().klus;
        let Some(parent) = parents.get(parent_klu_idx) else {
            return Vec::new();
        };
        let end_time = Self::parent_klu_end_time(parents, parent_klu_idx, *parent_freq);

        self.get_engine_by_freq(child_freq)
            .map(|engine| {
                engine
                    .context()
                    .klus
                    .iter()
                    .filter(|klu| klu.time >= parent.time && klu.time < end_time)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn find_parent_klu_index(
        parents: &[KLineUnit],
        child_time: i64,
        parent_freq: CFreq,
    ) -> Option<usize> {
        let parent_idx = parents.partition_point(|klu| klu.time <= child_time);
        let parent_idx = parent_idx.checked_sub(1)?;
        let parent = parents.get(parent_idx)?;
        let end_time = Self::parent_klu_end_time(parents, parent_idx, parent_freq);
        (child_time >= parent.time && child_time < end_time).then_some(parent_idx)
    }

    fn parent_klu_end_time(parents: &[KLineUnit], parent_idx: usize, parent_freq: CFreq) -> i64 {
        parents
            .get(parent_idx + 1)
            .map(|next| next.time)
            .unwrap_or_else(|| {
                parents[parent_idx].time + i64::from(parent_freq.to_seconds()) * 1_000_000_000
            })
    }

    /// 通过周期获取引擎
    pub fn get_engine_by_freq(&self, freq: &CFreq) -> Option<&ChanEngine> {
        self.lv_list
            .iter()
            .position(|f| f == freq)
            .and_then(|idx| self.engines.get(idx))
    }

    /// pychan 语义别名：按周期获取对应级别的 K 线分析结果。
    pub fn get_kl_data(&self, freq: &CFreq) -> Option<&ChanEngine> {
        self.get_engine_by_freq(freq)
    }

    /// 通过周期获取可变引擎
    pub fn get_engine_mut_by_freq(&mut self, freq: &CFreq) -> Option<&mut ChanEngine> {
        if let Some(pos) = self.lv_list.iter().position(|f| f == freq) {
            return self.engines.get_mut(pos);
        }
        None
    }

    /// pychan 语义别名：按周期获取对应级别的可变 K 线分析结果。
    pub fn get_kl_data_mut(&mut self, freq: &CFreq) -> Option<&mut ChanEngine> {
        self.get_engine_mut_by_freq(freq)
    }

    /// 获取周期列表（从小到大）
    pub fn get_freqs(&self) -> &[CFreq] {
        &self.lv_list
    }

    /// pychan 语义别名：返回级别列表（从小到大）。
    pub fn lv_list(&self) -> &[CFreq] {
        self.get_freqs()
    }

    /// 获取基础周期。
    pub fn base_freq(&self) -> CFreq {
        self.base_freq
    }

    /// 获取只读视图
    pub fn view(&self, freq: CFreq) -> Option<EngineView<'_>> {
        let idx = *self.freq_index_map.get(&freq)?;
        self.engines
            .get(idx)
            .map(|engine| EngineView { freq, engine })
    }

    /// 迭代所有周期的只读视图
    pub fn iter_views(&self) -> impl Iterator<Item = EngineView<'_>> {
        self.lv_list
            .iter()
            .zip(self.engines.iter())
            .map(|(freq, engine)| EngineView {
                freq: *freq,
                engine,
            })
    }

    /// 直接序列化为字节
    pub fn persist_state_to_bytes(&self) -> std::result::Result<Vec<u8>, PersistError> {
        let mut buf = Vec::new();
        self.persist_state(&mut buf)?;
        Ok(buf)
    }

    /// 序列化并写入 writer
    pub fn persist_state(&self, mut writer: impl Write) -> std::result::Result<(), PersistError> {
        let blob = self.build_state_blob();
        crate::persist::serialize_blob(&blob, &mut writer)
    }

    /// 恢复到持久化尾部（或显式覆盖），不提供回放数据时仅支持 `start_override == last_bar_id`
    ///
    /// 仅当 `start_override` 等于快照尾部或为 None 时可用；若传入更早的目标且未提供重放数据会返回 `MissingReplayData`。
    pub fn restore_state(
        reader: impl Read,
        start_override: Option<usize>,
    ) -> std::result::Result<Self, RestoreError> {
        let blob = crate::persist::deserialize_blob(reader)?;
        crate::persist::validate_blob(&blob, start_override)?;

        if let Some(target) = start_override {
            if target < blob.meta.last_bar_id {
                return Err(RestoreError::MissingReplayData);
            }
        }

        Self::restore_from_blob(blob, start_override, None)
    }

    /// 基于目标时间戳恢复：仅恢复到最近的不晚于目标的快照，不自动回放后续数据。
    /// 返回 `(引擎, 锚点时间戳秒)`。
    pub fn restore_state_at_ts(
        reader: impl Read,
        target_ts: i64,
    ) -> std::result::Result<(Self, i64), RestoreError> {
        let blob = crate::persist::deserialize_blob(reader)?;
        crate::persist::validate_blob(&blob, None)?;

        if target_ts < blob.meta.base_start_ts {
            return Err(RestoreError::TimestampBeforeStart {
                target_ts,
                base_start_ts: blob.meta.base_start_ts,
            });
        }

        let anchor_idx = blob
            .timeline
            .iter()
            .rposition(|cp| cp.bar_ts <= target_ts)
            .ok_or(RestoreError::MissingTimelineCp { target: 0 })?;
        let anchor = blob.timeline[anchor_idx].clone();

        let mut restored = CMultiChan::new(
            blob.lv_list.clone(),
            blob.configs.clone(),
            Some(blob.base_freq),
        )
        .map_err(|err| RestoreError::MissingBaseFreq(err.to_string()))?;
        restored.auto_snapshot_enabled = blob.meta.auto_snapshot_enabled;
        restored.timeline_stride = blob.meta.timeline_stride;

        restored.aligner = MultiTimeframeAligner::from_state(
            &anchor.aligner,
            &restored.lv_list,
            restored.base_freq,
        )
        .map_err(|err| RestoreError::MissingBaseFreq(err.to_string()))?;

        // 使用尾部完整 EngineState 作为“基准前缀”，再按时间线快照回滚到锚点，避免空引擎缺少已确认缓冲导致的断言失败。
        let engine_state_map: HashMap<CFreq, EngineState> = blob
            .engines
            .iter()
            .map(|state| (state.freq, state.clone()))
            .collect();
        if engine_state_map.len() != restored.lv_list.len() {
            return Err(RestoreError::MissingBaseFreq(
                "engine state count mismatch".to_string(),
            ));
        }

        restored.engines.clear();
        restored.engines.reserve(restored.lv_list.len());
        for (idx, freq) in restored.lv_list.iter().enumerate() {
            restored.configs.get(freq).ok_or_else(|| {
                RestoreError::MissingBaseFreq(format!("missing config for freq {}", freq))
            })?;

            let base_state = engine_state_map.get(freq).ok_or_else(|| {
                RestoreError::MissingBaseFreq(format!("missing engine state for freq {}", freq))
            })?;
            let mut engine = ChanEngine::from_state(base_state.clone());

            let snapshot = anchor
                .snapshots
                .get(idx)
                .ok_or(RestoreError::MissingTimelineCp {
                    target: anchor.bar_id,
                })?;

            engine.restore_snapshot(snapshot);
            engine.last_committed_state = Some(snapshot.clone());
            restored.engines.push(engine);
        }

        let mut kept_timeline = blob.timeline;
        kept_timeline.truncate(anchor_idx + 1);
        restored.timeline = kept_timeline;

        Ok((restored, anchor.bar_ts))
    }

    /// 便捷 API：按时间戳恢复后，消化调用方提供的后续 Bars，直到到达目标时间戳（包含）。
    /// 数据无需连续，但必须时间递增；若未找到目标时间戳或出现逆序/缺档则返回错误。
    /// 一旦达到目标时间戳即刻返回，不再检查/消费后续回放数据，调用方需自行保证其合法性。
    pub fn restore_state_with_replay_ts(
        reader: impl Read,
        target_ts: i64,
        replay_bars: impl IntoIterator<Item = BarData>,
    ) -> std::result::Result<Self, RestoreError> {
        let (mut restored, mut current_ts) = CMultiChan::restore_state_at_ts(reader, target_ts)?;

        // 目标恰好等于锚点：直接返回，后续回放数据由调用方自行处理/丢弃。
        if current_ts == target_ts {
            return Ok(restored);
        }

        for bar in replay_bars.into_iter() {
            let ts = bar.dt.timestamp();
            if ts <= current_ts {
                return Err(RestoreError::ReplayBarGap {
                    start: current_ts as usize,
                    end: ts as usize,
                });
            }
            restored
                .push_bar(&bar)
                .map_err(|err| RestoreError::ReplayApply(err.to_string()))?;
            current_ts = ts;
            if current_ts == target_ts {
                return Ok(restored);
            }
            if current_ts > target_ts {
                return Err(RestoreError::TimestampNotFound { target_ts });
            }
        }

        Err(RestoreError::TimestampNotFound { target_ts })
    }

    fn restore_from_blob(
        mut blob: MultiStateBlob,
        start_override: Option<usize>,
        replay: Option<Vec<BarData>>,
    ) -> std::result::Result<Self, RestoreError> {
        let target = start_override.unwrap_or(blob.meta.last_bar_id);

        let mut restored = CMultiChan::new(
            blob.lv_list.clone(),
            blob.configs.clone(),
            Some(blob.base_freq),
        )
        .map_err(|err| RestoreError::MissingBaseFreq(err.to_string()))?;
        restored.auto_snapshot_enabled = blob.meta.auto_snapshot_enabled;
        restored.timeline_stride = blob.meta.timeline_stride;

        if target == blob.meta.last_bar_id {
            restored.aligner = MultiTimeframeAligner::from_state(
                &blob.aligner,
                &restored.lv_list,
                restored.base_freq,
            )
            .map_err(|err| RestoreError::MissingBaseFreq(err.to_string()))?;
            restored.engines.clear();
            restored.engines.reserve(blob.engines.len());
            for state in blob.engines {
                restored.engines.push(ChanEngine::from_state(state));
            }
            restored.timeline = blob.timeline;
            return Ok(restored);
        }

        // target 位于历史，依赖时间线快照 + 短距回放
        if blob.timeline.is_empty() {
            return Err(RestoreError::MissingTimelineCp { target });
        }
        let anchor_idx = blob
            .timeline
            .iter()
            .rposition(|cp| cp.bar_id <= target)
            .ok_or(RestoreError::MissingTimelineCp { target })?;
        let anchor = blob
            .timeline
            .get(anchor_idx)
            .cloned()
            .ok_or(RestoreError::MissingTimelineCp { target })?;

        let replay_bars = replay.ok_or(RestoreError::MissingReplayData)?;

        if anchor.snapshots.len() != restored.lv_list.len() {
            return Err(RestoreError::MissingTimelineCp { target });
        }

        restored.aligner = MultiTimeframeAligner::from_state(
            &anchor.aligner,
            &restored.lv_list,
            restored.base_freq,
        )
        .map_err(|err| RestoreError::MissingBaseFreq(err.to_string()))?;

        // 先加载持久化尾部的完整 EngineState，确保已有“不可变前缀”，再按锚点快照回滚。
        let mut engine_state_map: HashMap<CFreq, EngineState> = blob
            .engines
            .iter()
            .cloned()
            .map(|state| (state.freq, state))
            .collect();
        if engine_state_map.len() != restored.lv_list.len() {
            return Err(RestoreError::MissingBaseFreq(
                "engine state count mismatch".to_string(),
            ));
        }

        restored.engines.clear();
        restored.engines.reserve(restored.lv_list.len());
        for (idx, freq) in restored.lv_list.iter().enumerate() {
            restored.configs.get(freq).ok_or_else(|| {
                RestoreError::MissingBaseFreq(format!("missing config for freq {}", freq))
            })?;

            let base_state = engine_state_map.remove(freq).ok_or_else(|| {
                RestoreError::MissingBaseFreq(format!("missing engine state for freq {}", freq))
            })?;
            let mut engine = ChanEngine::from_state(base_state);

            let snapshot = anchor
                .snapshots
                .get(idx)
                .ok_or(RestoreError::MissingTimelineCp { target })?;
            engine.restore_snapshot(snapshot);
            engine.last_committed_state = Some(snapshot.clone());

            restored.engines.push(engine);
        }

        // 只保留 anchor 及之前的时间线，未来的快照无效
        blob.timeline.truncate(anchor_idx + 1);
        restored.timeline = blob.timeline;

        let expected = target
            .checked_sub(anchor.bar_id)
            .ok_or(RestoreError::MissingTimelineCp { target })?;
        if replay_bars.len() != expected {
            return Err(RestoreError::ReplayBarGap {
                start: anchor.bar_id + 1,
                end: target,
            });
        }

        for (idx, bar) in replay_bars.into_iter().enumerate() {
            if idx >= expected {
                break;
            }
            restored
                .push_bar(&bar)
                .map_err(|err| RestoreError::ReplayApply(err.to_string()))?;
        }

        let current_tail = restored
            .get_engine_by_freq(&restored.base_freq)
            .and_then(|engine| {
                if engine.context().klus.is_empty() {
                    None
                } else {
                    Some(engine.context().klus.len() - 1)
                }
            })
            .ok_or(RestoreError::ReplayBarGap {
                start: anchor.bar_id + 1,
                end: target,
            })?;

        if current_tail != target {
            return Err(RestoreError::ReplayBarGap {
                start: anchor.bar_id + 1,
                end: target,
            });
        }

        Ok(restored)
    }

    fn build_state_blob(&self) -> MultiStateBlob {
        let base_engine = self
            .get_engine_by_freq(&self.base_freq)
            .expect("base freq engine missing when persisting state");
        let last_bar_id = base_engine.context().klus.len().saturating_sub(1);
        let base_start_ts = base_engine
            .context()
            .klus
            .first()
            .map(|k| k.time / 1_000) // k.time 为毫秒，统一存秒
            .unwrap_or(0);

        let meta = StateMeta {
            version: STATE_VERSION,
            last_bar_id,
            auto_snapshot_enabled: self.auto_snapshot_enabled,
            timeline_stride: self.timeline_stride,
            base_start_ts,
        };

        let aligner = self.aligner.to_state();
        let engines: Vec<EngineState> = self
            .lv_list
            .iter()
            .zip(self.engines.iter())
            .map(|(freq, engine)| engine.to_state(*freq))
            .collect();

        MultiStateBlob {
            meta,
            base_freq: self.base_freq,
            lv_list: self.lv_list.clone(),
            configs: self.configs.clone(),
            aligner,
            engines,
            timeline: self.timeline.clone(),
        }
    }
}

impl std::fmt::Debug for CMultiChan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "CMultiChan {{ configs: {:?}, lv_list: {:?}, base_freq: {:?} }}",
            self.configs, self.lv_list, self.base_freq
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::CFreq;
    use chrono::{TimeZone, Utc};
    use std::collections::HashMap;

    fn make_bar(minute: i64) -> BarData {
        let dt = Utc
            .with_ymd_and_hms(2024, 10, 1, 0, minute as u32, 0)
            .unwrap();
        let base = 100.0 + minute as f64;
        BarData::new(dt, base, base + 1.0, base - 1.0, base + 0.5, 10.0)
    }

    fn run_multi(auto_snapshot: bool, bars: &[BarData]) -> Vec<String> {
        let freqs = vec![CFreq::parse("5m").unwrap(), CFreq::parse("1m").unwrap()];
        let base_freq = CFreq::parse("1m").unwrap();

        let mut configs = HashMap::new();
        let config = ChanConfig::default();
        for freq in &freqs {
            configs.insert(*freq, config.clone());
        }

        let mut multi = CMultiChan::new(freqs, configs, Some(base_freq)).unwrap();
        multi.set_auto_snapshot_enabled(auto_snapshot);
        super::timing_support::drain();
        let mut events = Vec::new();

        for bar in bars {
            if let Err(err) = multi.push_bar(bar) {
                panic!(
                    "push_bar failed (auto_snapshot={}, dt={}): {err:?}",
                    auto_snapshot, bar.dt
                );
            }
            events.extend(super::timing_support::drain());
        }

        events
    }

    #[test]
    fn multi_chan_resolves_cross_level_klu_relations() {
        let child_freq = CFreq::parse("1m").unwrap();
        let parent_freq = CFreq::parse("5m").unwrap();
        let freqs = vec![parent_freq, child_freq];

        let mut configs = HashMap::new();
        let config = ChanConfig::default();
        for freq in &freqs {
            configs.insert(*freq, config.clone());
        }

        let mut multi = CMultiChan::new(freqs, configs, Some(child_freq)).unwrap();
        for minute in 0..10 {
            multi.push_bar(&make_bar(minute)).unwrap();
        }

        let parent = multi
            .klu_parent(&child_freq, 7, &parent_freq)
            .expect("1m KLU should resolve 5m parent");
        assert_eq!(parent.idx, 1);

        let children = multi.klu_children(&parent_freq, 1, &child_freq);
        let child_indices: Vec<usize> = children.iter().map(|klu| klu.idx).collect();
        assert_eq!(child_indices, vec![5, 6, 7, 8, 9]);

        assert!(multi.klu_parent(&parent_freq, 1, &child_freq).is_none());
        assert!(multi.klu_children(&child_freq, 7, &parent_freq).is_empty());
    }

    #[test]
    fn restore_with_timeline_replay_daily_stride() {
        let freqs = vec![CFreq::parse("1m").unwrap(), CFreq::parse("5m").unwrap()];
        let base_freq = CFreq::parse("1m").unwrap();

        let mut configs = HashMap::new();
        let config = ChanConfig::default();
        for freq in &freqs {
            configs.insert(*freq, config.clone());
        }

        let bars: Vec<BarData> = (0..6).map(make_bar).collect();

        let mut full = CMultiChan::new(freqs.clone(), configs.clone(), Some(base_freq)).unwrap();
        full.set_timeline_stride(3).unwrap();
        for bar in &bars {
            full.push_bar(bar).unwrap();
        }
        let blob = full.persist_state_to_bytes().unwrap();

        let mut baseline =
            CMultiChan::new(freqs.clone(), configs.clone(), Some(base_freq)).unwrap();
        baseline.set_timeline_stride(3).unwrap();
        for bar in bars.iter().take(5) {
            baseline.push_bar(bar).unwrap();
        }

        // 从 checkpoint (bar_id=2) 之后补回 bar_id=3、4
        let replay_segment: Vec<BarData> = bars.iter().skip(3).take(2).cloned().collect();
        let mut restored = CMultiChan::restore_state_with_replay_ts(
            std::io::Cursor::new(&blob),
            bars[4].dt.timestamp(),
            replay_segment,
        )
        .expect("restore with replay ts");

        for freq in freqs {
            let baseline_snapshot = {
                let engine = baseline
                    .get_engine_mut_by_freq(&freq)
                    .expect("baseline engine missing");
                engine.capture_snapshot()
            };
            let restored_snapshot = {
                let engine = restored
                    .get_engine_mut_by_freq(&freq)
                    .expect("restored engine missing");
                engine.capture_snapshot()
            };
            if let Some(diff) = baseline_snapshot.diff(&restored_snapshot) {
                panic!("snapshot mismatch on freq {}: {}", freq, diff);
            }
        }
    }

    #[test]
    fn restore_with_timeline_replay_by_timestamp() {
        let freqs = vec![CFreq::parse("1m").unwrap(), CFreq::parse("5m").unwrap()];
        let base_freq = CFreq::parse("1m").unwrap();

        let mut configs = HashMap::new();
        let config = ChanConfig::default();
        for freq in &freqs {
            configs.insert(*freq, config.clone());
        }

        let bars: Vec<BarData> = (0..6).map(make_bar).collect();

        let mut full = CMultiChan::new(freqs.clone(), configs.clone(), Some(base_freq)).unwrap();
        full.set_timeline_stride(3).unwrap();
        for bar in &bars {
            full.push_bar(bar).unwrap();
        }
        let blob = full.persist_state_to_bytes().unwrap();

        let mut baseline =
            CMultiChan::new(freqs.clone(), configs.clone(), Some(base_freq)).unwrap();
        baseline.set_timeline_stride(3).unwrap();
        for bar in bars.iter().take(5) {
            baseline.push_bar(bar).unwrap();
        }

        // target bar idx 4 => ts = start + 4 minutes
        let start_ts = bars.first().unwrap().dt.timestamp();
        let target_ts = start_ts + 4 * 60;

        // 同上，补齐 checkpoint 之后的 bar_id=3、4
        let replay_segment: Vec<BarData> = bars.iter().skip(3).take(2).cloned().collect();
        let mut restored = CMultiChan::restore_state_with_replay_ts(
            std::io::Cursor::new(&blob),
            target_ts,
            replay_segment,
        )
        .expect("restore with replay ts");

        for freq in freqs {
            let baseline_snapshot = {
                let engine = baseline
                    .get_engine_mut_by_freq(&freq)
                    .expect("baseline engine missing");
                engine.capture_snapshot()
            };
            let restored_snapshot = {
                let engine = restored
                    .get_engine_mut_by_freq(&freq)
                    .expect("restored engine missing");
                engine.capture_snapshot()
            };
            if let Some(diff) = baseline_snapshot.diff(&restored_snapshot) {
                panic!("snapshot mismatch on freq {}: {}", freq, diff);
            }
        }
    }

    #[test]
    fn restore_at_timestamp_exact_anchor_no_replay() {
        // 目标时间戳恰好是锚点，无需回放
        let freqs = vec![CFreq::parse("1m").unwrap(), CFreq::parse("5m").unwrap()];
        let base_freq = CFreq::parse("1m").unwrap();

        let mut configs = HashMap::new();
        let config = ChanConfig::default();
        for freq in &freqs {
            configs.insert(*freq, config.clone());
        }

        let bars: Vec<BarData> = (0..3).map(make_bar).collect(); // 0,1,2分钟

        let mut full = CMultiChan::new(freqs.clone(), configs.clone(), Some(base_freq)).unwrap();
        full.set_timeline_stride(2).unwrap(); // 每2条存一次锚点
        for bar in &bars {
            full.push_bar(bar).unwrap();
        }
        let blob = full.persist_state_to_bytes().unwrap();

        // timeline_stride=2 只会在 bar_id=1、3、5... 落锚，这里选择 bar_id=1 作为目标
        let target_ts = bars[1].dt.timestamp(); // 恰为锚点 bar_ts (bar_id=1)
        let (mut restored, anchor_ts) =
            CMultiChan::restore_state_at_ts(std::io::Cursor::new(&blob), target_ts).unwrap();
        assert_eq!(anchor_ts, target_ts, "anchor should match target ts");

        // baseline 恢复到同一锚点
        let mut baseline =
            CMultiChan::new(freqs.clone(), configs.clone(), Some(base_freq)).unwrap();
        baseline.set_timeline_stride(2).unwrap();
        for bar in bars.iter().take(2) {
            baseline.push_bar(bar).unwrap();
        }
        // 非基础周期的部分快照不会提交，比较前先对齐到已提交状态
        baseline.rollback_uncommitted();
        restored.rollback_uncommitted();

        for freq in freqs {
            let base_snap = baseline
                .get_engine_mut_by_freq(&freq)
                .unwrap()
                .capture_snapshot();
            let restore_snap = restored
                .get_engine_mut_by_freq(&freq)
                .unwrap()
                .capture_snapshot();
            if let Some(diff) = base_snap.diff(&restore_snap) {
                panic!("snapshot diff at anchor freq {}: {}", freq, diff);
            }
        }
    }

    #[test]
    fn restore_timestamp_with_non_empty_klc_snapshot() {
        // 覆盖时间线快照中 klcs_len > 0 的场景，确保恢复不会因空引擎前缀而 panic。
        let freqs = vec![CFreq::parse("1m").unwrap()];
        let base_freq = freqs[0];
        let mut configs = HashMap::new();
        configs.insert(base_freq, ChanConfig::default());

        let mut multi = CMultiChan::new(freqs.clone(), configs.clone(), Some(base_freq)).unwrap();
        multi.set_timeline_stride(1).unwrap(); // 每根 bar 都存锚点

        let mut anchor_ts = None;
        for bar in (0..200).map(make_bar) {
            multi.push_bar(&bar).unwrap();
            let engine = multi
                .get_engine_by_freq(&base_freq)
                .expect("engine exists for base freq");
            if !engine.context().klcs.is_empty() {
                anchor_ts = Some(bar.dt.timestamp());
                break;
            }
        }

        let anchor_ts = anchor_ts.expect("expected klcs to be non-empty within 200 bars");
        let blob = multi.persist_state_to_bytes().unwrap();

        let (mut restored, ts) =
            CMultiChan::restore_state_at_ts(std::io::Cursor::new(&blob), anchor_ts).unwrap();
        assert_eq!(ts, anchor_ts, "returned anchor ts should match target");

        let base_snap = multi
            .get_engine_mut_by_freq(&base_freq)
            .unwrap()
            .capture_snapshot();
        let restored_snap = restored
            .get_engine_mut_by_freq(&base_freq)
            .unwrap()
            .capture_snapshot();
        if let Some(diff) = base_snap.diff(&restored_snap) {
            panic!("snapshot diff after timestamp restore: {}", diff);
        }
    }

    #[test]
    fn restore_timestamp_missing_target_err() {
        // 回放数据不包含目标时间戳，期望 TimestampNotFound
        let freqs = vec![CFreq::parse("1m").unwrap()];
        let base_freq = CFreq::parse("1m").unwrap();
        let mut configs = HashMap::new();
        configs.insert(base_freq, ChanConfig::default());

        let bars: Vec<BarData> = (0..5).map(make_bar).collect(); // 0..4
        let mut full = CMultiChan::new(freqs.clone(), configs.clone(), Some(base_freq)).unwrap();
        full.set_timeline_stride(2).unwrap();
        for bar in &bars {
            full.push_bar(bar).unwrap();
        }
        let blob = full.persist_state_to_bytes().unwrap();

        let target_ts = bars[4].dt.timestamp(); // 4分
        // 回放缺少目标时间戳
        let replay_segment: Vec<BarData> = Vec::new();
        let err = CMultiChan::restore_state_with_replay_ts(
            std::io::Cursor::new(&blob),
            target_ts,
            replay_segment,
        )
        .unwrap_err();
        assert!(matches!(err, RestoreError::TimestampNotFound { .. }));
    }

    #[test]
    fn restore_timestamp_reverse_order_ignored_after_target() {
        // 回放在命中目标后仍提供逆序数据，预期函数忽略后续条目并恢复成功
        let freqs = vec![CFreq::parse("1m").unwrap()];
        let base_freq = CFreq::parse("1m").unwrap();
        let mut configs = HashMap::new();
        configs.insert(base_freq, ChanConfig::default());

        let bars: Vec<BarData> = (0..5).map(make_bar).collect();
        let mut full = CMultiChan::new(freqs.clone(), configs.clone(), Some(base_freq)).unwrap();
        full.set_timeline_stride(2).unwrap();
        for bar in &bars {
            full.push_bar(bar).unwrap();
        }
        let blob = full.persist_state_to_bytes().unwrap();

        let target_ts = bars[4].dt.timestamp();
        // 回放逆序：4分 -> 3分（命中目标后才出现逆序，应被忽略）
        let replay_segment = vec![bars[4].clone(), bars[3].clone()];
        let mut restored = CMultiChan::restore_state_with_replay_ts(
            std::io::Cursor::new(&blob),
            target_ts,
            replay_segment,
        )
        .expect("reverse order after target should be ignored");

        // baseline: 0..4 全部应用
        let mut baseline =
            CMultiChan::new(freqs.clone(), configs.clone(), Some(base_freq)).unwrap();
        baseline.set_timeline_stride(2).unwrap();
        for bar in &bars {
            baseline.push_bar(bar).unwrap();
        }

        let base_snap = baseline
            .get_engine_mut_by_freq(&base_freq)
            .unwrap()
            .capture_snapshot();
        let restored_snap = restored
            .get_engine_mut_by_freq(&base_freq)
            .unwrap()
            .capture_snapshot();
        if let Some(diff) = base_snap.diff(&restored_snap) {
            panic!("snapshot diff when trailing reverse bars ignored: {}", diff);
        }
    }

    #[test]
    fn restore_timestamp_before_start_err() {
        // 目标时间早于 base_start_ts
        let freqs = vec![CFreq::parse("1m").unwrap()];
        let base_freq = CFreq::parse("1m").unwrap();
        let mut configs = HashMap::new();
        configs.insert(base_freq, ChanConfig::default());

        let bars: Vec<BarData> = (0..2).map(make_bar).collect(); // start at t0
        let mut full = CMultiChan::new(freqs.clone(), configs.clone(), Some(base_freq)).unwrap();
        full.set_timeline_stride(1).unwrap();
        for bar in &bars {
            full.push_bar(bar).unwrap();
        }
        let blob = full.persist_state_to_bytes().unwrap();

        let target_ts = bars[0].dt.timestamp() - 60; // 早一分钟
        let err =
            CMultiChan::restore_state_at_ts(std::io::Cursor::new(&blob), target_ts).unwrap_err();
        assert!(matches!(err, RestoreError::TimestampBeforeStart { .. }));
    }

    #[test]
    fn restore_timestamp_allows_extra_after_anchor() {
        // 目标即锚点，函数应忽略回放段（即便包含重复/后续条目）
        let freqs = vec![CFreq::parse("1m").unwrap()];
        let base_freq = freqs[0];
        let mut configs = HashMap::new();
        configs.insert(base_freq, ChanConfig::default());

        let bars: Vec<BarData> = (0..3).map(make_bar).collect(); // ts: 0,60,120

        let mut full = CMultiChan::new(freqs.clone(), configs.clone(), Some(base_freq)).unwrap();
        full.set_timeline_stride(1).unwrap(); // 每条生成锚点
        for bar in &bars {
            full.push_bar(bar).unwrap();
        }
        let blob = full.persist_state_to_bytes().unwrap();

        // 目标= bar1(ts=60)，回放段包含重复锚点与后续 bar
        let target_ts = bars[1].dt.timestamp();
        let replay_segment = vec![bars[1].clone(), bars[2].clone()];
        let mut restored = CMultiChan::restore_state_with_replay_ts(
            std::io::Cursor::new(&blob),
            target_ts,
            replay_segment,
        )
        .expect("duplicate at anchor should be ignored");

        // baseline 只包含锚点之前的数据（bar_id 0,1）
        let mut baseline =
            CMultiChan::new(freqs.clone(), configs.clone(), Some(base_freq)).unwrap();
        baseline.set_timeline_stride(1).unwrap();
        for bar in bars.iter().take(2) {
            baseline.push_bar(bar).unwrap();
        }

        let base_snap = baseline
            .get_engine_mut_by_freq(&base_freq)
            .unwrap()
            .capture_snapshot();
        let restored_snap = restored
            .get_engine_mut_by_freq(&base_freq)
            .unwrap()
            .capture_snapshot();
        if let Some(diff) = base_snap.diff(&restored_snap) {
            panic!(
                "snapshot diff when extra bars after anchor should be ignored: {}",
                diff
            );
        }
    }

    #[test]
    fn restore_timestamp_after_last_checkpoint_with_replay_ok() {
        // 目标晚于最后检查点，但有回放补齐；并校验 bar_ts 与 dt.timestamp() 一致性
        let freqs = vec![CFreq::parse("1m").unwrap()];
        let base_freq = CFreq::parse("1m").unwrap();
        let mut configs = HashMap::new();
        configs.insert(base_freq, ChanConfig::default());

        let bars: Vec<BarData> = (0..5).map(make_bar).collect(); // 0..4
        let mut full = CMultiChan::new(freqs.clone(), configs.clone(), Some(base_freq)).unwrap();
        full.set_timeline_stride(3).unwrap(); // 每 3 条落锚
        for bar in &bars {
            full.push_bar(bar).unwrap();
        }
        let blob = full.persist_state_to_bytes().unwrap();

        // target=4分，最后 cp 在 bar_id=2（第三根），需回放 bar_id 3 和 4
        let target_ts = bars[4].dt.timestamp();
        let replay_segment: Vec<BarData> = bars.iter().skip(3).take(2).cloned().collect();
        let mut restored = CMultiChan::restore_state_with_replay_ts(
            std::io::Cursor::new(&blob),
            target_ts,
            replay_segment,
        )
        .expect("restore after last checkpoint");

        // baseline
        let mut baseline =
            CMultiChan::new(freqs.clone(), configs.clone(), Some(base_freq)).unwrap();
        baseline.set_timeline_stride(3).unwrap();
        for bar in bars.iter().take(5) {
            baseline.push_bar(bar).unwrap();
        }

        // 校验存储的 bar_ts 与真实 dt.timestamp() 一致
        let decoded = crate::persist::deserialize_blob(std::io::Cursor::new(
            full.persist_state_to_bytes().unwrap(),
        ))
        .unwrap();
        let last_ts_in_blob = decoded.timeline.last().map(|cp| cp.bar_ts).unwrap();
        assert_eq!(last_ts_in_blob, bars[2].dt.timestamp()); // 最后检查点在 bar_id=2 (第3根)
        assert_eq!(decoded.meta.base_start_ts, bars[0].dt.timestamp());

        let base_snap = baseline
            .get_engine_mut_by_freq(&base_freq)
            .unwrap()
            .capture_snapshot();
        let rest_snap = restored
            .get_engine_mut_by_freq(&base_freq)
            .unwrap()
            .capture_snapshot();
        if let Some(diff) = base_snap.diff(&rest_snap) {
            panic!("snapshot diff after tail replay: {}", diff);
        }
    }

    #[test]
    fn timeline_checkpoint_requires_full_stride() {
        let freqs = vec![CFreq::parse("1m").unwrap()];
        let base_freq = freqs[0];
        let mut configs = HashMap::new();
        configs.insert(base_freq, ChanConfig::default());

        let mut multi = CMultiChan::new(freqs.clone(), configs, Some(base_freq)).unwrap();
        multi.set_timeline_stride(3).unwrap(); // 每 3 条才落锚

        // 推进 1 条，不应生成 checkpoint
        multi.push_bar(&make_bar(0)).unwrap();
        assert!(multi.timeline.is_empty(), "不足 stride 不应生成锚点");

        // 推进第 2 条，仍不足 stride
        multi.push_bar(&make_bar(1)).unwrap();
        assert!(multi.timeline.is_empty(), "不足 stride 不应生成锚点");

        // 第 3 条，达到 stride，应生成第一个锚点，bar_id=2
        multi.push_bar(&make_bar(2)).unwrap();
        assert_eq!(multi.timeline.len(), 1, "应生成首个锚点");
        assert_eq!(multi.timeline[0].bar_id, 2);
    }

    #[test]
    fn restore_timestamp_empty_timeline_err() {
        // timeline 为空（未达到 stride），应 MissingTimelineCp
        let freqs = vec![CFreq::parse("1m").unwrap()];
        let base_freq = CFreq::parse("1m").unwrap();
        let mut configs = HashMap::new();
        configs.insert(base_freq, ChanConfig::default());

        let bars: Vec<BarData> = (0..1).map(make_bar).collect(); // 仅 1 条，不触发 timeline
        let mut full = CMultiChan::new(freqs.clone(), configs.clone(), Some(base_freq)).unwrap();
        full.set_timeline_stride(5).unwrap(); // stride 大于样本长度，不会生成 cp
        for bar in &bars {
            full.push_bar(bar).unwrap();
        }
        let blob = full.persist_state_to_bytes().unwrap();

        let target_ts = bars[0].dt.timestamp();
        let err =
            CMultiChan::restore_state_at_ts(std::io::Cursor::new(&blob), target_ts).unwrap_err();
        assert!(matches!(err, RestoreError::MissingTimelineCp { .. }));
    }

    #[test]
    fn restore_timestamp_invalid_stride_err() {
        // 构造 timeline_stride=0 的 blob，当前语义是“允许关闭时间线校验”，
        // 不应再返回 InvalidTimelineStride。
        let freqs = vec![CFreq::parse("1m").unwrap()];
        let base_freq = freqs[0];
        let mut configs = std::collections::HashMap::new();
        configs.insert(base_freq, ChanConfig::default());

        let bars: Vec<BarData> = (0..3).map(make_bar).collect();
        let mut full = CMultiChan::new(freqs.clone(), configs.clone(), Some(base_freq)).unwrap();
        full.set_timeline_stride(2).unwrap();
        for bar in &bars {
            full.push_bar(bar).unwrap();
        }
        let mut blob = crate::persist::deserialize_blob(std::io::Cursor::new(
            full.persist_state_to_bytes().unwrap(),
        ))
        .unwrap();
        blob.meta.timeline_stride = 0;

        let mut buf = Vec::new();
        crate::persist::serialize_blob(&blob, &mut buf).unwrap();

        let err =
            CMultiChan::restore_state_at_ts(std::io::Cursor::new(buf), make_bar(0).dt.timestamp())
                .unwrap_err();
        assert!(
            !matches!(err, RestoreError::InvalidTimelineStride(_)),
            "timeline_stride=0 仅表示关闭时间线，不应触发无效步长错误"
        );
    }

    #[test]
    fn multi_chan_auto_snapshot_timing() {
        let bars: Vec<_> = (0..8).map(make_bar).collect();

        let baseline_events = run_multi(false, &bars);
        let snapshot_events = run_multi(true, &bars);

        fn freq_sequence(events: &[String], freq_tag: &str) -> Vec<String> {
            let mut seq = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for event in events {
                if !event.contains("|on_bar|") || !event.contains(freq_tag) {
                    continue;
                }
                let dt = event
                    .split("dt=")
                    .nth(1)
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                if seen.insert(dt.clone()) {
                    seq.push(dt);
                }
            }
            seq
        }

        let baseline_1m = freq_sequence(&baseline_events, "freq=1m");
        let snapshot_1m = freq_sequence(&snapshot_events, "freq=1m");
        assert_eq!(baseline_1m, snapshot_1m, "1m on_bar 序列不一致");

        let baseline_5m = freq_sequence(&baseline_events, "freq=5m");
        let snapshot_5m = freq_sequence(&snapshot_events, "freq=5m");
        assert!(
            baseline_5m.is_empty() || baseline_5m == snapshot_5m,
            "5m on_bar 序列不一致"
        );
    }
}
