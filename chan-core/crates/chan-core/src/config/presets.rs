//! 共享缠论配置预设。
//!
//! 离线 `/api/chan/analyze` 与实时 `/ws/chan/realtime` 必须使用完全一致的
//! `ChanConfig`，否则同一批 K 线会得到不同的笔 / 中枢 / 买卖点。
//!
//! 这里集中保存与 Python `shared_chan_config.py` 对齐的正式分析配置，
//! 两个二进制只依赖本函数，不再各自复制一份。

use crate::common::{BSPointType, MACDAlgo};

use super::types::{BSPointTypeSet, ChanConfig, ZSAlgo};

/// 正式分析配置（离线分析 API 与实时 API 共用）。
pub fn analyze_config() -> ChanConfig {
    let mut config = ChanConfig::default();

    // 对齐 Python shared_chan_config.py：必须开启 trigger_step，
    // 才会在 push_bar 时计算线段、中枢与买卖点。
    config.global_config.trigger_step = true;
    config.zs_config.zs_algo = ZSAlgo::OverSeg;

    let target_types = BSPointTypeSet::from_slice(&[
        BSPointType::T1,
        BSPointType::T2,
        BSPointType::T3A,
        BSPointType::T3B,
    ]);
    config.bs_point_config.b_conf.target_types = target_types;
    config.bs_point_config.s_conf.target_types = target_types;
    config.bs_point_config.set_divergence_rate(f64::INFINITY);
    config.bs_point_config.set_bsp2_follow_1(true);
    config.bs_point_config.set_bsp3_follow_1(false);
    config.bs_point_config.set_strict_bsp3(false);
    config.bs_point_config.set_bsp3_peak(false);
    config.bs_point_config.set_bsp2s_follow_2(false);
    config.bs_point_config.set_max_bs2_rate(0.9999);
    config.bs_point_config.set_macd_algo(MACDAlgo::Peak);
    config.bs_point_config.set_bs1_peak(false);
    config.bs_point_config.b_conf.bsp1_only_multibi_zs = false;
    config.bs_point_config.s_conf.bsp1_only_multibi_zs = false;
    config.bs_point_config.set_min_zs_cnt(0);

    config
}
