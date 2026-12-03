// CMultiChan 构建器，封装创建与配置流程
use crate::common::{CFreq, Result};
use crate::{ChanConfig, ChanError, ErrCode};
use std::collections::{BTreeMap, HashMap};

use super::CMultiChan;

/// 面向应用层的构建器，封装多周期配置与快照开关
pub struct CMultiChanBuilder {
    /// 基础周期
    base_freq: CFreq,
    /// 周期 -> (freq, config)
    levels: BTreeMap<u32, (CFreq, ChanConfig)>,
    // None 表示沿用 CMultiChan::new 的默认策略（默认开启自动快照）
    auto_snapshot_enabled: Option<bool>,
    /// 覆盖 trigger_step 的开关
    trigger_step_override: Option<bool>,
    /// 时间线步长
    timeline_stride: Option<usize>,
}

impl CMultiChanBuilder {
    /// 创建构建器，指定基础周期
    pub fn new(base_freq: CFreq) -> Self {
        Self {
            base_freq,
            levels: BTreeMap::new(),
            auto_snapshot_enabled: None,
            trigger_step_override: None,
            timeline_stride: None,
        }
    }

    /// 添加单一周期配置
    pub fn with_level(mut self, freq: CFreq, config: ChanConfig) -> Self {
        self.levels.insert(freq.to_seconds(), (freq, config));
        self
    }

    /// 批量添加周期配置（共用同一配置）
    pub fn with_levels_from_config<I>(mut self, freqs: I, config: ChanConfig) -> Self
    where
        I: IntoIterator<Item = CFreq>,
    {
        for freq in freqs {
            self.levels
                .insert(freq.to_seconds(), (freq, config.clone()));
        }
        self
    }

    /// 批量添加周期配置（兼容旧命名）。
    pub fn with_shared_config<I>(self, freqs: I, config: ChanConfig) -> Self
    where
        I: IntoIterator<Item = CFreq>,
    {
        self.with_levels_from_config(freqs, config)
    }

    /// 设置是否启用自动快照
    pub fn enable_auto_snapshot(mut self, enabled: bool) -> Self {
        self.auto_snapshot_enabled = Some(enabled);
        self
    }

    /// 设置是否启用自动快照（兼容旧命名）。
    pub fn with_auto_snapshot(self, enabled: bool) -> Self {
        self.enable_auto_snapshot(enabled)
    }

    /// 覆盖所有周期配置的 trigger_step 设置，避免依赖外部配置文件
    pub fn with_trigger_step(mut self, enabled: bool) -> Self {
        self.trigger_step_override = Some(enabled);
        self
    }

    /// 设置时间线快照步长（基础周期 bar 数）；必须大于 0
    pub fn with_timeline_stride(mut self, stride: usize) -> Self {
        self.timeline_stride = Some(stride);
        self
    }

    /// 构建 CMultiChan（会校验周期与配置完整性）
    pub fn build(self) -> Result<CMultiChan> {
        if self.levels.is_empty() {
            return Err(ChanError::Config(
                ErrCode::ConfigError,
                "至少需要配置一个周期".to_string(),
            ));
        }

        if !self.levels.contains_key(&self.base_freq.to_seconds()) {
            return Err(ChanError::Config(
                ErrCode::ConfigError,
                format!("基础周期 {} 必须包含在多周期列表中", self.base_freq),
            ));
        }

        let mut lv_list = Vec::with_capacity(self.levels.len());
        let mut configs = HashMap::with_capacity(self.levels.len());
        for (_, (freq, config)) in self.levels {
            lv_list.push(freq);
            let mut cfg = config;
            if let Some(trigger) = self.trigger_step_override {
                cfg.global_config.trigger_step = trigger;
            }
            configs.insert(freq, cfg);
        }
        let mut multi = CMultiChan::new(lv_list, configs, Some(self.base_freq))?;
        if let Some(enabled) = self.auto_snapshot_enabled {
            multi.set_auto_snapshot_enabled(enabled);
        }
        if let Some(stride) = self.timeline_stride {
            multi.set_timeline_stride(stride)?;
        }
        Ok(multi)
    }
}
