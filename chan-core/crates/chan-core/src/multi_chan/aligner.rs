// 多时间框对齐器，负责不同频率 bar 对齐
use crate::common::{CFreq, Result};
use crate::persist::AlignerState;
use crate::pipeline::bar_generator::{BarData, BarGenerator};
use crate::{ChanError, ErrCode};
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

/// 对齐后的单条K线结果，标记该窗口是否已经完成
#[derive(Debug, Clone)]
pub struct AlignedBar {
    /// 目标周期
    pub freq: CFreq,
    /// 对齐后的 bar 数据
    pub bar: BarData,
    /// 是否为完整周期（true=已完成）
    pub is_final: bool,
}

/// 基于最小周期驱动的多周期对齐器。
///
/// 每当最小周期生成一根新K线时，调用 `on_bar` 即可拿到所有父级周期的
/// 已完成/正在生成的K线镜像，顺序保持“先父后子”。
pub struct MultiTimeframeAligner {
    /// 基础周期（最小周期）
    base_freq: CFreq,
    /// 周期列表（从大到小）
    pub(super) levels_desc: Vec<CFreq>,
    /// 上采样/聚合生成器
    generators: HashMap<CFreq, BarGenerator>,
}

impl MultiTimeframeAligner {
    /// 创建对齐器：自动去重并保证 base 为最小周期
    pub fn new(mut lv_list: Vec<CFreq>, base_freq: Option<CFreq>) -> Result<Self> {
        if lv_list.is_empty() {
            return Err(ChanError::Config(
                ErrCode::ConfigError,
                "lv_list cannot be empty".to_string(),
            ));
        }

        // 去重并保证从大到小排序（父级在前）
        let mut seen = HashSet::new();
        lv_list.retain(|freq| seen.insert(freq.to_seconds()));
        lv_list.sort_by_key(|freq| Reverse(freq.to_seconds()));

        let smallest = *lv_list
            .last()
            .ok_or_else(|| ChanError::Config(ErrCode::ConfigError, "empty levels".into()))?;

        let base = base_freq.unwrap_or(smallest);
        if !lv_list.contains(&base) {
            return Err(ChanError::Config(
                ErrCode::ConfigError,
                format!("base frequency {base} not found in lv_list"),
            ));
        }
        if base.to_seconds() != smallest.to_seconds() {
            return Err(ChanError::Config(
                ErrCode::ConfigError,
                format!(
                    "base frequency {} must be the smallest level in lv_list",
                    base
                ),
            ));
        }

        let mut generators = HashMap::new();
        for freq in &lv_list {
            if *freq == base {
                continue;
            }
            generators.insert(*freq, BarGenerator::new(base, *freq));
        }

        Ok(Self {
            base_freq: base,
            levels_desc: lv_list,
            generators,
        })
    }

    /// 输入基础周期 bar，输出各周期对齐结果
    pub fn on_bar(&mut self, bar: &BarData) -> Result<Vec<AlignedBar>> {
        let mut result = Vec::with_capacity(self.levels_desc.len());
        for freq in &self.levels_desc {
            if *freq == self.base_freq {
                result.push(AlignedBar {
                    freq: *freq,
                    bar: bar.clone(),
                    is_final: true,
                });
                continue;
            }

            let generator = self.generators.get_mut(freq).ok_or_else(|| {
                ChanError::Logic(
                    ErrCode::CommonError,
                    format!("missing bar generator for frequency {freq}"),
                )
            })?;

            let mut emitted_done = false;
            if let Some(done) = generator.update(bar) {
                emitted_done = true;
                result.push(AlignedBar {
                    freq: *freq,
                    bar: done,
                    is_final: true,
                });
            }

            if !emitted_done {
                if let Some(current) = generator.current_bar().cloned() {
                    result.push(AlignedBar {
                        freq: *freq,
                        bar: current,
                        is_final: false,
                    });
                }
            }
        }

        Ok(result)
    }

    /// 返回周期列表（从大到小）
    pub fn levels(&self) -> &[CFreq] {
        &self.levels_desc
    }

    /// 返回基础周期
    pub fn base_freq(&self) -> CFreq {
        self.base_freq
    }

    /// 持久化状态
    pub(crate) fn to_state(&self) -> AlignerState {
        AlignerState {
            parent_generators_desc: self
                .levels_desc
                .iter()
                .copied()
                .filter(|freq| *freq != self.base_freq)
                .map(|freq| {
                    self.generators
                        .get(&freq)
                        .expect("missing parent bar generator in aligner state capture")
                        .capture_state()
                })
                .collect(),
        }
    }

    /// 从持久化状态恢复
    pub(crate) fn from_state(
        state: &AlignerState,
        lv_list: &[CFreq],
        base_freq: CFreq,
    ) -> Result<Self> {
        let mut aligner = Self::new(lv_list.to_vec(), Some(base_freq))?;
        let parent_freqs: Vec<CFreq> = aligner
            .levels_desc
            .iter()
            .copied()
            .filter(|freq| *freq != aligner.base_freq)
            .collect();

        if parent_freqs.len() != state.parent_generators_desc.len() {
            return Err(ChanError::Config(
                ErrCode::ConfigError,
                format!(
                    "aligner state mismatch: parent freq count {} != state count {}",
                    parent_freqs.len(),
                    state.parent_generators_desc.len()
                ),
            ));
        }

        for (freq, gen_state) in parent_freqs.iter().zip(state.parent_generators_desc.iter()) {
            aligner.generators.insert(
                *freq,
                BarGenerator::restore_state(base_freq, *freq, gen_state),
            );
        }

        Ok(aligner)
    }
}
