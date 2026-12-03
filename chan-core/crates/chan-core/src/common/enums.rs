// 公共枚举集合，描述方向、状态等基础语义
use serde::{Deserialize, Serialize};
use std::str::FromStr;

use super::CFreq;
use super::{ChanError, ErrCode};

/// K 线周期类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KLineType {
    Day = 0,
    Min60 = 1,
    Min30 = 2,
    Min15 = 3,
    Min5 = 4,
    Min1 = 5,
    Min3 = 6,
    Hour4 = 7,
}

impl KLineType {
    /// 返回该周期对应的默认频率
    pub fn default_freq(self) -> CFreq {
        CFreq::from_kl_type(self)
    }
}

/// K 线合并方向/关系
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KLineCombineDir {
    /// 向上，对应KLINE_DIR.UP
    Up = 0,
    /// 向下，对应KLINE_DIR.DOWN
    Down = 1,
    /// 包含关系，对应KLINE_DIR.COMBINE
    Combine = 2,
    /// 被包含，对应KLINE_DIR.INCLUDED
    Included = 3,
}

/// 分型类型
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FxType {
    Unknown = 0,
    Top = 1,
    Bottom = 2,
}

/// 上下方向
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Direction {
    Up = 0,
    Down = 1,
}

impl Direction {
    /// 获取相反方向
    pub fn opposite(&self) -> Self {
        match self {
            Direction::Up => Direction::Down,
            Direction::Down => Direction::Up,
        }
    }

    /// 判断是否是向下方向
    pub fn is_down(&self) -> bool {
        *self == Direction::Down
    }

    /// 判断是否是向上方向
    pub fn is_up(&self) -> bool {
        *self == Direction::Up
    }
}

/// 笔类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BiType {
    Unknown = 0,
    Strict = 1,
    SubValue = 2,
    TiaokongThred = 3,
    Dacheng = 4,
    TuiBi = 5,
    Unstrict = 6,
    TiaokongValue = 7,
}

/// 分型检查方法
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FxCheckMethod {
    #[serde(alias = "strict", alias = "Strict")]
    Strict = 0,
    #[serde(alias = "loose", alias = "Loose")]
    Loose = 1,
    #[serde(alias = "half", alias = "Half")]
    Half = 2,
    #[serde(alias = "totally", alias = "Totally")]
    Totally = 3,
}

/// 趋势统计类型（均值/最大/最小）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TrendType {
    #[serde(rename = "MEAN")]
    Mean,
    #[serde(rename = "MAX")]
    Max,
    #[serde(rename = "MIN")]
    Min,
}

/// 线段类型（笔或段）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SegType {
    Bi,
    Seg,
}

/// DATA_FIELD 常量，与数据源字段名一致
pub mod fields {
    pub const FIELD_TIME: &str = "time";
    pub const FIELD_OPEN: &str = "open";
    pub const FIELD_HIGH: &str = "high";
    pub const FIELD_LOW: &str = "low";
    pub const FIELD_CLOSE: &str = "close";
    pub const FIELD_VOLUME: &str = "volume";
    pub const FIELD_TURNOVER: &str = "turnover";
}

/// MACD 指标衍生算法选择
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MACDAlgo {
    #[serde(alias = "area", alias = "Area")]
    Area,
    #[serde(alias = "peak", alias = "Peak")]
    Peak,
    #[serde(
        alias = "fullarea",
        alias = "FullArea",
        alias = "full_area",
        alias = "FULL_AREA"
    )]
    FullArea,
    #[serde(alias = "diff", alias = "Diff")]
    Diff,
    #[serde(alias = "slope", alias = "Slope")]
    Slope,
    #[serde(alias = "amp", alias = "Amp")]
    Amp,
    #[serde(alias = "amount", alias = "Amount")]
    Amount,
    #[serde(alias = "volume", alias = "Volume", alias = "volumn", alias = "VOLUMN")]
    Volume,
    #[serde(
        alias = "volumeavg",
        alias = "VolumeAvg",
        alias = "volume_avg",
        alias = "volumn_avg",
        alias = "VOLUME_AVG",
        alias = "VOLUMN_AVG"
    )]
    VolumeAvg,
    #[serde(
        alias = "amountavg",
        alias = "AmountAvg",
        alias = "amount_avg",
        alias = "AMOUNT_AVG"
    )]
    AmountAvg,
    #[serde(
        alias = "turnrateavg",
        alias = "TurnrateAvg",
        alias = "turnrate_avg",
        alias = "TURNRATE_AVG"
    )]
    TurnrateAvg,
    #[serde(alias = "rsi", alias = "Rsi", alias = "RSI")]
    Rsi,
}

/// 数据字段枚举（用于指标/信号计算）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataField {
    Volume,
    Turnover,
    Turnrate, // 假设
}

/// 笔方向的别名
pub type BiDir = Direction;

#[cfg(test)]
mod tests {
    use super::MACDAlgo;

    #[test]
    fn macd_algo_accepts_pychan_names_and_legacy_spellings() {
        let cases = [
            ("full_area", MACDAlgo::FullArea),
            ("FULL_AREA", MACDAlgo::FullArea),
            ("volumn", MACDAlgo::Volume),
            ("VOLUMN", MACDAlgo::Volume),
            ("volumn_avg", MACDAlgo::VolumeAvg),
            ("VOLUMN_AVG", MACDAlgo::VolumeAvg),
            ("amount_avg", MACDAlgo::AmountAvg),
            ("AMOUNT_AVG", MACDAlgo::AmountAvg),
            ("turnrate_avg", MACDAlgo::TurnrateAvg),
            ("TURNRATE_AVG", MACDAlgo::TurnrateAvg),
            ("RSI", MACDAlgo::Rsi),
        ];

        for (raw, expected) in cases {
            let yaml = format!("---\n{raw}\n");
            let parsed: MACDAlgo = serde_yml::from_str(&yaml).expect(raw);
            assert_eq!(parsed, expected, "failed to parse {raw}");
        }
    }
}

/// 毫秒级时间戳 (Unix timestamp in milliseconds)
pub type Timestamp = i64;

/// 买卖点类型
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BSPointType {
    /// 一类买卖点
    T1,
    /// 一类盘整买卖点
    T1P,
    /// 二类买卖点
    T2,
    /// 二类特殊买卖点
    T2S,
    /// 三类买卖点A
    T3A,
    /// 三类买卖点B
    T3B,
}

impl BSPointType {
    /// 买卖点枚举全集（用于迭代）
    pub const VARIANTS: [BSPointType; 6] = [
        BSPointType::T1,
        BSPointType::T1P,
        BSPointType::T2,
        BSPointType::T2S,
        BSPointType::T3A,
        BSPointType::T3B,
    ];

    /// 映射到数组索引（与 VARIANTS 顺序一致）
    #[inline]
    pub const fn as_index(&self) -> usize {
        match self {
            BSPointType::T1 => 0,
            BSPointType::T1P => 1,
            BSPointType::T2 => 2,
            BSPointType::T2S => 3,
            BSPointType::T3A => 4,
            BSPointType::T3B => 5,
        }
    }

    /// 从索引恢复买卖点类型
    #[inline]
    pub fn from_index(idx: usize) -> BSPointType {
        match idx {
            0 => BSPointType::T1,
            1 => BSPointType::T1P,
            2 => BSPointType::T2,
            3 => BSPointType::T2S,
            4 => BSPointType::T3A,
            5 => BSPointType::T3B,
            _ => unreachable!("invalid BSPointType index: {}", idx),
        }
    }

    /// 获取买卖点迭代器
    pub fn iter() -> impl Iterator<Item = BSPointType> {
        BSPointType::VARIANTS.into_iter()
    }

    /// 转换为字符串值
    pub fn value(&self) -> &'static str {
        match self {
            BSPointType::T1 => "1",
            BSPointType::T1P => "1p",
            BSPointType::T2 => "2",
            BSPointType::T2S => "2s",
            BSPointType::T3A => "3a",
            BSPointType::T3B => "3b",
        }
    }

    /// 从字符串解析类型（便捷入口，内部复用 FromStr 实现）
    pub fn parse(s: &str) -> Result<Self, ChanError> {
        s.parse()
    }
}

impl FromStr for BSPointType {
    type Err = ChanError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            // 接受数字与带前缀两种常见写法。
            "1" | "t1" => Ok(BSPointType::T1),
            "1p" | "t1p" => Ok(BSPointType::T1P),
            "2" | "t2" => Ok(BSPointType::T2),
            "2s" | "t2s" => Ok(BSPointType::T2S),
            "3a" | "t3a" => Ok(BSPointType::T3A),
            "3b" | "t3b" => Ok(BSPointType::T3B),
            _ => {
                tracing::warn!("BSPointType解析失败: 无法解析买卖点类型: '{}'", s);
                Err(ChanError::Config(
                    ErrCode::CommonError,
                    format!("无效的买卖点类型: {}", s),
                ))
            }
        }
    }
}

// 为BSPointType实现Display特征
impl std::fmt::Display for BSPointType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.value())
    }
}

/// 趋势线方向，对应Python中的TREND_LINE_SIDE
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TrendLineSide {
    /// 内侧趋势线
    Inside,
    /// 外侧趋势线
    Outside,
}
