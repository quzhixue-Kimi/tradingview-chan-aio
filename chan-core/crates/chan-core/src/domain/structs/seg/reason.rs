// 线段生成原因：集中承载正式枚举与展示语义。
use std::fmt;

use serde::{Deserialize, Serialize};

/// 线段生成原因枚举。
///
/// 该枚举是线段规则的单一正式来源，主路径与测试都必须通过枚举判断，
/// 禁止再使用裸字符串拼接或前缀匹配。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SegReason {
    /// 常规特征分型落段。
    #[serde(rename = "normal")]
    Normal,
    /// 首段拆分时落下的第一条补段。
    #[serde(rename = "split_first_1st")]
    SplitFirst1st,
    /// 首段拆分时落下的第二条补段。
    #[serde(rename = "split_first_2nd")]
    SplitFirst2nd,
    /// `0seg` 模式下按高点补第一段。
    #[serde(rename = "0seg_find_high")]
    ZeroSegFindHigh,
    /// `0seg` 模式下按低点补第一段。
    #[serde(rename = "0seg_find_low")]
    ZeroSegFindLow,
    /// `0seg` 模式下把尾部全部收成一段。
    #[serde(rename = "0seg_collect_all")]
    ZeroSegCollectAll,
    /// 左侧峰值法找到高点后的补段。
    #[serde(rename = "collectleft_find_high")]
    CollectLeftFindHigh,
    /// 左侧峰值法找到低点后的补段。
    #[serde(rename = "collectleft_find_low")]
    CollectLeftFindLow,
    /// 左侧强制补高点。
    #[serde(rename = "collectleft_find_high_force")]
    CollectLeftFindHighForce,
    /// 左侧强制补低点。
    #[serde(rename = "collectleft_find_low_force")]
    CollectLeftFindLowForce,
    /// 左侧剩余元素与尾段同向时，取最后一笔前一笔补段。
    #[serde(rename = "collect_left_1")]
    CollectLeft1,
    /// 左侧剩余元素与尾段反向时，直接取最后一笔补段。
    #[serde(rename = "collect_left_0")]
    CollectLeft0,
}

impl SegReason {
    /// 返回枚举对应的稳定字符串，仅用于日志、报表和测试展示。
    pub const fn as_str(self) -> &'static str {
        match self {
            SegReason::Normal => "normal",
            SegReason::SplitFirst1st => "split_first_1st",
            SegReason::SplitFirst2nd => "split_first_2nd",
            SegReason::ZeroSegFindHigh => "0seg_find_high",
            SegReason::ZeroSegFindLow => "0seg_find_low",
            SegReason::ZeroSegCollectAll => "0seg_collect_all",
            SegReason::CollectLeftFindHigh => "collectleft_find_high",
            SegReason::CollectLeftFindLow => "collectleft_find_low",
            SegReason::CollectLeftFindHighForce => "collectleft_find_high_force",
            SegReason::CollectLeftFindLowForce => "collectleft_find_low_force",
            SegReason::CollectLeft1 => "collect_left_1",
            SegReason::CollectLeft0 => "collect_left_0",
        }
    }

    /// 判断当前原因是否属于 `split_first_*`。
    pub const fn is_split_first(self) -> bool {
        matches!(self, SegReason::SplitFirst1st | SegReason::SplitFirst2nd)
    }

    /// 判断当前原因是否属于 `0seg_*`。
    pub const fn is_zero_seg(self) -> bool {
        matches!(
            self,
            SegReason::ZeroSegFindHigh | SegReason::ZeroSegFindLow | SegReason::ZeroSegCollectAll
        )
    }

    /// 判断当前原因是否属于左侧补段。
    pub const fn is_collect_left(self) -> bool {
        matches!(self, SegReason::CollectLeft0 | SegReason::CollectLeft1)
    }

    /// 判断当前原因是否属于左侧峰值查找补段。
    pub const fn is_collect_left_find(self) -> bool {
        matches!(
            self,
            SegReason::CollectLeftFindHigh
                | SegReason::CollectLeftFindLow
                | SegReason::CollectLeftFindHighForce
                | SegReason::CollectLeftFindLowForce
        )
    }

    /// 判断当前原因是否属于“主路径正常落段或首段拆分”。
    pub const fn is_normal_or_split_first(self) -> bool {
        matches!(
            self,
            SegReason::Normal | SegReason::SplitFirst1st | SegReason::SplitFirst2nd
        )
    }
}

impl fmt::Display for SegReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl From<&str> for SegReason {
    fn from(value: &str) -> Self {
        match value {
            "normal" => SegReason::Normal,
            "split_first_1st" => SegReason::SplitFirst1st,
            "split_first_2nd" => SegReason::SplitFirst2nd,
            "0seg_find_high" => SegReason::ZeroSegFindHigh,
            "0seg_find_low" => SegReason::ZeroSegFindLow,
            "0seg_collect_all" => SegReason::ZeroSegCollectAll,
            "collectleft_find_high" => SegReason::CollectLeftFindHigh,
            "collectleft_find_low" => SegReason::CollectLeftFindLow,
            "collectleft_find_high_force" => SegReason::CollectLeftFindHighForce,
            "collectleft_find_low_force" => SegReason::CollectLeftFindLowForce,
            "collect_left_1" => SegReason::CollectLeft1,
            "collect_left_0" => SegReason::CollectLeft0,
            _ => SegReason::Normal,
        }
    }
}
