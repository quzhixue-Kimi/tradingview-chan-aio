// chan-core 库根模块，汇总公共类型并暴露对外接口
// 全局分配器：使用 mimalloc 减少分配开销
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

pub mod common;
pub mod config;
pub mod domain;
pub mod engine;
mod infra;
pub mod multi_chan;
mod persist;
mod pipeline;
pub use crate::engine::ChanEngine;
pub use crate::engine::freq_to_kl_type;
pub use crate::multi_chan::{CMultiChan, CMultiChanBuilder, EngineView};
pub use crate::persist::{PersistError, RestoreError};
pub use crate::pipeline::bar_generator::{BarData, BarGenerator, freq_start_time};

#[doc(hidden)]
pub mod internal {
    //! Internal compatibility namespace for repository tests and tools.
    //!
    //! Items exposed here are not part of the supported public API.

    pub mod infra {
        pub use crate::infra::*;
    }

    pub mod multi_chan {
        pub use crate::multi_chan::aligner::{AlignedBar, MultiTimeframeAligner};
        pub use crate::multi_chan::manager::{DEFAULT_TIMELINE_STRIDE, DISABLED_TIMELINE_STRIDE};
    }

    pub mod engine {
        use crate::{
            AnalysisContext, BarData, BspInfo, CFreq, ChanEngine, KLineProcessorState, KLineUnit,
            Result,
        };

        pub trait ChanEngineInternalExt {
            fn context_mut(&mut self) -> &mut AnalysisContext;
            fn last_sure_seg_start_bi_idx(&self) -> i32;
            fn last_sure_segseg_start_bi_idx(&self) -> i32;
            fn kline_processor_state(&self) -> KLineProcessorState;
            fn on_bar(&mut self, klu: &KLineUnit) -> Result<()>;
            fn cal_seg_and_zs(&mut self) -> Result<()>;
            fn bi_bsp_infos(&self) -> Vec<BspInfo>;
            fn seg_bsp_infos(&self) -> Vec<BspInfo>;
            fn latest_bi_bsp_info(&self) -> Option<BspInfo>;
            fn latest_seg_bsp_info(&self) -> Option<BspInfo>;
            fn bi_bsp_related_bsp1_info(&self, info: &BspInfo) -> Option<BspInfo>;
            fn seg_bsp_related_bsp1_info(&self, info: &BspInfo) -> Option<BspInfo>;
            fn bi_bsp_last_stable_klu_index(&self) -> i32;
            fn bsp_last_sure_pos(&self) -> i32;
            fn seg_bsp_last_sure_pos(&self) -> i32;
            fn latest_bi_bsp_source_index(&self) -> Option<usize>;
            fn refresh_local_bi_level_structures_from_current_bis(
                &mut self,
                finalized: bool,
            ) -> Result<()>;
            fn need_cal_step_by_step(&self) -> bool;
            fn apply_bar(&mut self, freq: &CFreq, generated_bar: &BarData) -> Result<()>;
            fn apply_aligned_bar(
                &mut self,
                freq: &CFreq,
                bar: &BarData,
                is_final: bool,
            ) -> Result<()>;
        }

        impl ChanEngineInternalExt for ChanEngine {
            fn context_mut(&mut self) -> &mut AnalysisContext {
                ChanEngine::context_mut(self)
            }

            fn last_sure_seg_start_bi_idx(&self) -> i32 {
                ChanEngine::last_sure_seg_start_bi_idx(self)
            }

            fn last_sure_segseg_start_bi_idx(&self) -> i32 {
                ChanEngine::last_sure_segseg_start_bi_idx(self)
            }

            fn kline_processor_state(&self) -> KLineProcessorState {
                ChanEngine::kline_processor_state(self)
            }

            fn on_bar(&mut self, klu: &KLineUnit) -> Result<()> {
                ChanEngine::on_bar(self, klu)
            }

            fn cal_seg_and_zs(&mut self) -> Result<()> {
                ChanEngine::cal_seg_and_zs(self)
            }

            fn bi_bsp_infos(&self) -> Vec<BspInfo> {
                ChanEngine::bi_bsp_infos(self)
            }

            fn seg_bsp_infos(&self) -> Vec<BspInfo> {
                ChanEngine::seg_bsp_infos(self)
            }

            fn latest_bi_bsp_info(&self) -> Option<BspInfo> {
                ChanEngine::latest_bi_bsp_info(self)
            }

            fn latest_seg_bsp_info(&self) -> Option<BspInfo> {
                ChanEngine::latest_seg_bsp_info(self)
            }

            fn bi_bsp_related_bsp1_info(&self, info: &BspInfo) -> Option<BspInfo> {
                ChanEngine::bi_bsp_related_bsp1_info(self, info)
            }

            fn seg_bsp_related_bsp1_info(&self, info: &BspInfo) -> Option<BspInfo> {
                ChanEngine::seg_bsp_related_bsp1_info(self, info)
            }

            fn bi_bsp_last_stable_klu_index(&self) -> i32 {
                ChanEngine::bi_bsp_last_stable_klu_index(self)
            }

            fn bsp_last_sure_pos(&self) -> i32 {
                ChanEngine::bsp_last_sure_pos(self)
            }

            fn seg_bsp_last_sure_pos(&self) -> i32 {
                ChanEngine::seg_bsp_last_sure_pos(self)
            }

            fn latest_bi_bsp_source_index(&self) -> Option<usize> {
                ChanEngine::latest_bi_bsp_source_index(self)
            }

            fn refresh_local_bi_level_structures_from_current_bis(
                &mut self,
                finalized: bool,
            ) -> Result<()> {
                ChanEngine::refresh_local_bi_level_structures_from_current_bis(self, finalized)
            }

            fn need_cal_step_by_step(&self) -> bool {
                ChanEngine::need_cal_step_by_step(self)
            }

            fn apply_bar(&mut self, freq: &CFreq, generated_bar: &BarData) -> Result<()> {
                ChanEngine::apply_bar(self, freq, generated_bar)
            }

            fn apply_aligned_bar(
                &mut self,
                freq: &CFreq,
                bar: &BarData,
                is_final: bool,
            ) -> Result<()> {
                ChanEngine::apply_aligned_bar(self, freq, bar, is_final)
            }
        }
    }

    pub mod persist {
        pub use crate::persist::*;
    }

    pub mod pipeline {
        pub use crate::pipeline::*;

        pub mod bar_generator {
            pub use crate::pipeline::bar_generator::*;
        }
    }
}

pub mod prelude {
    pub use crate::common::{CFreq, ChanError, ErrCode, Result};
    pub use crate::config::ChanConfig;
    pub use crate::engine::ChanEngine;
    pub use crate::multi_chan::{CMultiChan, CMultiChanBuilder, EngineView};
    pub use crate::persist::{PersistError, RestoreError};
    pub use crate::pipeline::bar_generator::{BarData, BarGenerator, freq_start_time};
}

pub(crate) use common::*;
pub(crate) use domain::*;

pub use config::{
    BSPointConfig, BiConfig, CPointConfig, CSegConfig, ChanConfig, GlobalConfig, ZSConfig,
    analyze_config,
};
