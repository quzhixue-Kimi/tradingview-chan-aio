// 定义交易频率 CFreq 及相关转换工具
use crate::common::{ChanError, ErrCode, Result};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// 表示K线周期的结构体，支持秒(s)、分钟(m)、小时(h)、天(d)、周(w)
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, Default)]
pub struct CFreq {
    /// 周期对应的秒数
    seconds: u32,
}

impl CFreq {
    /// 创建一个新的频率对象
    ///
    /// # Arguments
    ///
    /// * `seconds` - 周期对应的秒数
    ///
    /// # Examples
    ///
    /// ```
    /// use chan_core::common::CFreq;
    ///
    /// let freq = CFreq::new(300); // 5分钟
    /// assert_eq!(freq.to_seconds(), 300);
    /// ```
    pub fn new(seconds: u32) -> Self {
        CFreq { seconds }
    }

    /// 从 KLineType 推导频率。
    pub fn from_kl_type(kl_type: crate::common::KLineType) -> Self {
        use crate::common::KLineType::*;
        let seconds = match kl_type {
            Min1 => 60,
            Min3 => 180,
            Min5 => 300,
            Min15 => 900,
            Min30 => 1800,
            Min60 => 3600,
            Hour4 => 14_400,
            Day => 86_400,
        };
        CFreq::new(seconds)
    }

    /// 将频率映射回标准 KLineType。
    pub fn to_kl_type(&self) -> crate::common::KLineType {
        let s = self.seconds;
        use crate::common::KLineType::*;
        match s {
            0 => Min1,
            1..=60 => Min1,
            61..=180 => Min3,
            181..=300 => Min5,
            301..=900 => Min15,
            901..=1800 => Min30,
            1801..=3600 => Min60,
            3601..=14_400 => Hour4,
            _ => Day,
        }
    }

    /// 是否为零频率（未指定/占位）
    pub fn is_zero(&self) -> bool {
        self.seconds == 0
    }

    /// 获取频率对应的秒数
    pub fn to_seconds(&self) -> u32 {
        self.seconds
    }

    /// 从逗号分隔的频率字符串列表创建 CFreq 向量
    ///
    /// # Arguments
    ///
    /// * `freq_list_str` - 频率字符串列表，例如 "1m,5m,1h,1d"
    ///
    /// # Examples
    ///
    /// ```
    /// use chan_core::common::CFreq;
    ///
    /// let freqs = CFreq::from_str_list("1m, 5m, 30m").unwrap();
    /// assert_eq!(freqs.len(), 3);
    /// assert_eq!(freqs[0].to_seconds(), 60);
    /// assert_eq!(freqs[1].to_seconds(), 300);
    /// assert_eq!(freqs[2].to_seconds(), 1800);
    ///
    /// let empty_freqs = CFreq::from_str_list("").unwrap();
    /// assert!(empty_freqs.is_empty());
    ///
    /// let single_freq = CFreq::from_str_list("1d").unwrap();
    /// assert_eq!(single_freq.len(), 1);
    /// assert_eq!(single_freq[0].to_seconds(), 86400);
    /// ```
    pub fn from_str_list(freq_list_str: &str) -> Result<Vec<CFreq>> {
        if freq_list_str.trim().is_empty() {
            return Ok(Vec::new());
        }

        freq_list_str
            .split(',')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(CFreq::parse)
            .collect()
    }
}

impl CFreq {
    /// 从字符串解析频率对象
    ///
    /// # Arguments
    ///
    /// * `freq_str` - 频率字符串，例如 "1s", "5m", "1h", "1d", "1w"
    ///
    /// # Examples
    ///
    /// ```
    /// use chan_core::common::CFreq;
    ///
    /// let freq = CFreq::parse("5m").unwrap();
    /// assert_eq!(freq.to_seconds(), 300);
    /// ```
    /// 解析字符串并转换为秒，支持 s/m/h/d/w
    pub fn parse(freq_str: &str) -> Result<Self> {
        let trimmed = freq_str.trim();
        if trimmed.is_empty() {
            return Err(ChanError::Parameter(
                ErrCode::ParaError,
                "frequency string cannot be empty".to_string(),
            ));
        }

        let normalized = trimmed.to_lowercase();
        let (value_str, unit_char) = match normalized.chars().last() {
            Some(c) if c.is_ascii_alphabetic() => {
                let value_part = normalized[..normalized.len() - 1].trim();
                if value_part.is_empty() {
                    return Err(ChanError::Parameter(
                        ErrCode::ParaError,
                        format!("missing numeric value in frequency: {}", freq_str),
                    ));
                }
                (value_part.to_string(), c)
            }
            _ => (normalized.clone(), 's'),
        };

        let value: u32 = value_str.parse().map_err(|_| {
            ChanError::Parameter(
                ErrCode::ParaError,
                format!("invalid numeric value in frequency: {}", freq_str),
            )
        })?;

        let seconds = match unit_char {
            's' => value,
            'm' => value.saturating_mul(60),
            'h' => value.saturating_mul(3600),
            'd' => value.saturating_mul(86400),
            'w' => value.saturating_mul(604800),
            other => {
                return Err(ChanError::Parameter(
                    ErrCode::ParaError,
                    format!("无效的频率单位: {}", other),
                ));
            }
        };

        Ok(CFreq::new(seconds))
    }
}

impl TryFrom<&str> for CFreq {
    type Error = ChanError;

    fn try_from(value: &str) -> Result<Self> {
        value.parse()
    }
}

impl FromStr for CFreq {
    type Err = ChanError;

    fn from_str(s: &str) -> Result<Self> {
        CFreq::parse(s)
    }
}

impl fmt::Display for CFreq {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // 尝试将秒数转换为友好的表示
        let seconds = self.seconds;

        if seconds == 0 {
            return write!(f, "0s");
        }

        if seconds % 604800 == 0 && seconds > 0 {
            // 周
            let weeks = seconds / 604800;
            write!(f, "{}w", weeks)
        } else if seconds % 86400 == 0 {
            // 天
            let days = seconds / 86400;
            write!(f, "{}d", days)
        } else if seconds % 3600 == 0 {
            // 小时
            let hours = seconds / 3600;
            write!(f, "{}h", hours)
        } else if seconds % 60 == 0 {
            // 分钟
            let minutes = seconds / 60;
            write!(f, "{}m", minutes)
        } else {
            // 秒
            write!(f, "{}s", seconds)
        }
    }
}
