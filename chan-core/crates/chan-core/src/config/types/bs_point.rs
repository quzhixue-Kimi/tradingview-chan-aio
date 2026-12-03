// 买卖点配置定义
//! 买卖点配置相关类型定义

use crate::{BSPointType, ConfigError, MACDAlgo};
use serde::de::Visitor;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

/// 买卖点类型总数。
const BS_POINT_TYPE_COUNT: usize = BSPointType::VARIANTS.len();

/// 买卖点目标类型集合。
///
/// 目标类型取值范围固定且很小，使用位图能避免热路径 `contains` 的哈希开销。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Vec<BSPointType>", into = "Vec<BSPointType>")]
pub struct BSPointTypeSet {
    /// 每一位对应一个 `BSPointType`
    bits: u8,
}

/// 目标买卖点集合迭代器。
///
/// 直接按位图最低位出位，避免热路径每次扫描所有枚举。
pub struct BSPointTypeSetIter {
    /// 尚未消费的位图。
    bits: u8,
}

impl BSPointTypeSet {
    /// 创建空集合。
    #[inline(always)]
    pub fn new() -> Self {
        Self::default()
    }

    /// 从切片构建集合。
    pub fn from_slice(types: &[BSPointType]) -> Self {
        let mut set = Self::default();
        for bs_type in types {
            set.insert(*bs_type);
        }
        set
    }

    /// 插入一个买卖点类型。
    #[inline(always)]
    pub fn insert(&mut self, bs_type: BSPointType) {
        self.bits |= 1u8 << bs_type.as_index();
    }

    /// 判断是否包含指定类型。
    #[inline(always)]
    pub fn contains(&self, bs_type: &BSPointType) -> bool {
        (self.bits & (1u8 << bs_type.as_index())) != 0
    }

    /// 返回集合中的类型数量。
    #[inline(always)]
    pub fn len(&self) -> usize {
        self.bits.count_ones() as usize
    }

    /// 判断集合是否为空。
    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.bits == 0
    }

    /// 按 `BSPointType::VARIANTS` 的稳定顺序遍历集合。
    pub fn iter(&self) -> BSPointTypeSetIter {
        BSPointTypeSetIter { bits: self.bits }
    }

    /// 转成 `Vec`，供配置序列化和展示使用。
    pub fn to_vec(&self) -> Vec<BSPointType> {
        let mut result = Vec::with_capacity(self.len().min(BS_POINT_TYPE_COUNT));
        result.extend(self.iter());
        result
    }
}

impl Iterator for BSPointTypeSetIter {
    type Item = BSPointType;

    fn next(&mut self) -> Option<Self::Item> {
        if self.bits == 0 {
            return None;
        }
        let bit_idx = self.bits.trailing_zeros() as usize;
        self.bits &= self.bits - 1;
        Some(BSPointType::from_index(bit_idx))
    }
}

impl From<Vec<BSPointType>> for BSPointTypeSet {
    fn from(types: Vec<BSPointType>) -> Self {
        Self::from_slice(&types)
    }
}

impl From<BSPointTypeSet> for Vec<BSPointType> {
    fn from(set: BSPointTypeSet) -> Self {
        set.to_vec()
    }
}

/// 序列化无穷大值的辅助函数
fn serialize_inf_f64<S>(value: &f64, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    if serializer.is_human_readable() && value.is_infinite() {
        if value.is_sign_positive() {
            serializer.serialize_str("inf")
        } else {
            serializer.serialize_str("-inf")
        }
    } else {
        serializer.serialize_f64(*value)
    }
}

/// 反序列化无穷大值的辅助函数：human-readable 支持数值与 "inf"/"-inf" 字符串，binary 场景仅接受数值
fn deserialize_inf_f64_direct<'de, D>(deserializer: D) -> Result<f64, D::Error>
where
    D: Deserializer<'de>,
{
    if deserializer.is_human_readable() {
        struct InfF64Visitor;

        impl<'de> Visitor<'de> for InfF64Visitor {
            type Value = f64;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a float or 'inf' string")
            }

            fn visit_f64<E>(self, value: f64) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                Ok(value)
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                match value {
                    "inf" => Ok(f64::INFINITY),
                    "-inf" => Ok(f64::NEG_INFINITY),
                    _ => value.parse().map_err(serde::de::Error::custom),
                }
            }

            fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                Ok(value as f64)
            }

            fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                Ok(value as f64)
            }
        }

        deserializer.deserialize_any(InfF64Visitor)
    } else {
        // 二进制场景（如 bincode）只接受数值，不允许字符串
        f64::deserialize(deserializer)
    }
}

/// 买卖点配置结构体
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CPointConfig {
    /// 背离率
    #[serde(
        serialize_with = "serialize_inf_f64",
        deserialize_with = "deserialize_inf_f64_direct"
    )]
    pub divergence_rate: f64,
    /// 最小中枢数量
    pub min_zs_cnt: i32,
    /// 一类买卖点只考虑多笔中枢
    pub bsp1_only_multibi_zs: bool,
    /// 最大二类买卖点回调率
    pub max_bs2_rate: f64,
    /// MACD计算算法
    pub macd_algo: MACDAlgo,
    /// 一类买卖点是否必须是峰值
    pub bs1_peak: bool,
    /// 目标买卖点类型集合
    pub target_types: BSPointTypeSet,
    /// 二类买卖点是否必须跟随一类买卖点
    pub bsp2_follow_1: bool,
    /// 三类买卖点是否必须跟随一类买卖点
    pub bsp3_follow_1: bool,
    /// 三类买卖点是否必须是峰值
    pub bsp3_peak: bool,
    /// 二类特殊买卖点是否必须跟随二类买卖点
    pub bsp2s_follow_2: bool,
    /// 最大二类特殊买卖点级别
    pub max_bsp2s_lv: Option<usize>,
    /// 严格三类买卖点判断
    pub strict_bsp3: bool,
    /// 三类买卖点最大可跨越的多笔中枢数量
    #[serde(default = "default_bsp3a_max_zs_cnt")]
    pub bsp3a_max_zs_cnt: usize,
}

fn default_bsp3a_max_zs_cnt() -> usize {
    1
}

impl Default for CPointConfig {
    fn default() -> Self {
        let target_types = BSPointTypeSet::from_slice(&[
            BSPointType::T1,
            BSPointType::T2,
            BSPointType::T3A,
            BSPointType::T1P,
            BSPointType::T2S,
            BSPointType::T3B,
        ]);

        Self {
            divergence_rate: f64::INFINITY,
            min_zs_cnt: 1,
            bsp1_only_multibi_zs: true,
            max_bs2_rate: 0.9999,
            macd_algo: MACDAlgo::Peak,
            bs1_peak: true,
            target_types,
            bsp2_follow_1: true,
            bsp3_follow_1: true,
            bsp3_peak: false,
            bsp2s_follow_2: false,
            max_bsp2s_lv: None,
            strict_bsp3: false,
            bsp3a_max_zs_cnt: default_bsp3a_max_zs_cnt(),
        }
    }
}

/// 买卖点配置
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct BSPointConfig {
    /// 买点配置
    pub b_conf: CPointConfig,
    /// 卖点配置
    pub s_conf: CPointConfig,
}

impl CPointConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.max_bs2_rate > 1.0 {
            return Err(ConfigError::LogicError(
                "max_bs2_rate must be <= 1.0".to_string(),
            ));
        }

        // Python 不限制 divergence_rate 范围，这里仅保留非数检查
        if self.divergence_rate.is_nan() {
            return Err(ConfigError::LogicError(
                "divergence_rate must not be NaN".to_string(),
            ));
        }

        if self.min_zs_cnt < 0 {
            return Err(ConfigError::LogicError(
                "min_zs_cnt must be >= 0".to_string(),
            ));
        }

        if self.bsp3a_max_zs_cnt == 0 {
            return Err(ConfigError::LogicError(
                "bsp3a_max_zs_cnt must be >= 1".to_string(),
            ));
        }

        Ok(())
    }

    /// 线段买卖点专用的 MACD 校验：
    /// Python 会在运行时抛错，Rust 提前截断（与 Python 行为不一致，已获授权）。
    pub fn validate_macd_for_seg(&self) -> Result<(), ConfigError> {
        use crate::MACDAlgo::{Amp, Slope};
        if self.macd_algo != Slope && self.macd_algo != Amp {
            return Err(ConfigError::LogicError(
                "seg_bs_point_config.macd_algo must be slope or amp (Python 运行时校验，Rust 配置阶段提前截断)".to_string(),
            ));
        }
        Ok(())
    }
}

impl BSPointConfig {
    pub fn new() -> Self {
        Self::default()
    }

    /// 创建线段买卖点配置的默认值
    pub fn default_for_seg() -> Self {
        let mut config = Self::default();
        config.b_conf.macd_algo = MACDAlgo::Slope;
        config.s_conf.macd_algo = MACDAlgo::Slope;
        config.b_conf.bsp1_only_multibi_zs = false;
        config.s_conf.bsp1_only_multibi_zs = false;
        config
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        self.b_conf.validate()?;
        self.s_conf.validate()?;
        Ok(())
    }

    /// 线段买卖点专用校验，额外限制 MACD 仅可为 slope/amp
    pub fn validate_for_seg(&self) -> Result<(), ConfigError> {
        self.validate()?;
        self.b_conf.validate_macd_for_seg()?;
        self.s_conf.validate_macd_for_seg()?;
        Ok(())
    }

    /// 设置买卖点配置的发散率
    pub fn set_divergence_rate(&mut self, value: f64) {
        self.b_conf.divergence_rate = value;
        self.s_conf.divergence_rate = value;
    }

    /// 设置买卖点配置的最小中枢数量
    pub fn set_min_zs_cnt(&mut self, value: usize) {
        self.b_conf.min_zs_cnt = value as i32;
        self.s_conf.min_zs_cnt = value as i32;
    }

    /// 设置买卖点配置的最大二类买卖点回调率
    pub fn set_max_bs2_rate(&mut self, value: f64) {
        self.b_conf.max_bs2_rate = value;
        self.s_conf.max_bs2_rate = value;
    }

    /// 设置买卖点配置的MACD算法
    pub fn set_macd_algo(&mut self, algo: MACDAlgo) {
        self.b_conf.macd_algo = algo;
        self.s_conf.macd_algo = algo;
    }

    /// 设置一类买卖点是否必须是峰值
    pub fn set_bs1_peak(&mut self, value: bool) {
        self.b_conf.bs1_peak = value;
        self.s_conf.bs1_peak = value;
    }

    /// 设置二类买卖点是否必须跟随一类买卖点
    pub fn set_bsp2_follow_1(&mut self, value: bool) {
        self.b_conf.bsp2_follow_1 = value;
        self.s_conf.bsp2_follow_1 = value;
    }

    /// 设置三类买卖点是否必须跟随一类买卖点
    pub fn set_bsp3_follow_1(&mut self, value: bool) {
        self.b_conf.bsp3_follow_1 = value;
        self.s_conf.bsp3_follow_1 = value;
    }

    /// 设置三类买卖点是否必须是峰值
    pub fn set_bsp3_peak(&mut self, value: bool) {
        self.b_conf.bsp3_peak = value;
        self.s_conf.bsp3_peak = value;
    }

    /// 设置二类特殊买卖点是否必须跟随二类买卖点
    pub fn set_bsp2s_follow_2(&mut self, value: bool) {
        self.b_conf.bsp2s_follow_2 = value;
        self.s_conf.bsp2s_follow_2 = value;
    }

    /// 设置严格三类买卖点判断
    pub fn set_strict_bsp3(&mut self, value: bool) {
        self.b_conf.strict_bsp3 = value;
        self.s_conf.strict_bsp3 = value;
    }

    /// 设置三类买卖点最大可跨越的中枢数量
    pub fn set_bsp3a_max_zs_cnt(&mut self, value: usize) {
        assert!(value >= 1, "bsp3a_max_zs_cnt must be >= 1");
        self.b_conf.bsp3a_max_zs_cnt = value;
        self.s_conf.bsp3a_max_zs_cnt = value;
    }

    /// 获取买卖点配置（根据是否为买点）
    pub fn get_bs_config(&self, is_buy: bool) -> &CPointConfig {
        if is_buy { &self.b_conf } else { &self.s_conf }
    }
}
