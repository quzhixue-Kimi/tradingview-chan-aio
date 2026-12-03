// 时间解析辅助，支持多格式与多粒度时间戳
use anyhow::{Result, anyhow};
use chrono::{DateTime, NaiveDateTime, Utc};
use std::convert::TryFrom;

/// 将 CSV 时间列解析为 `DateTime<Utc>`，支持常见字符串格式及秒/毫秒/纳秒级时间戳。
pub fn parse_time_to_datetime(time_str: &str, row_idx: usize) -> Result<DateTime<Utc>> {
    const FORMATS: [&str; 6] = [
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y%m%d%H%M%S",
    ];

    for fmt in FORMATS {
        if let Ok(naive) = NaiveDateTime::parse_from_str(time_str, fmt) {
            return Ok(DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc));
        }
    }

    let raw = time_str
        .parse::<i128>()
        .map_err(|e| anyhow!("row {} parse ts: {e}", row_idx))?;
    let abs = raw.abs();
    let ns = if abs < 1_000_000_000_000_i128 {
        raw.checked_mul(1_000_000_000)
            .ok_or_else(|| anyhow!("row {} ts overflow when converting seconds", row_idx))?
    } else if abs < 1_000_000_000_000_000_i128 {
        raw.checked_mul(1_000_000)
            .ok_or_else(|| anyhow!("row {} ts overflow when converting millis", row_idx))?
    } else {
        raw
    };

    let ns_i64 = i64::try_from(ns)
        .map_err(|_| anyhow!("row {} ts overflows i64 nanos: {}", row_idx, time_str))?;
    let secs = ns_i64 / 1_000_000_000;
    let nsecs = (ns_i64 % 1_000_000_000).abs() as u32;
    DateTime::<Utc>::from_timestamp(secs, nsecs)
        .ok_or_else(|| anyhow!("row {} invalid ts {}", row_idx, time_str))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone};

    #[test]
    fn parse_time_supports_seconds_millis_nanos() {
        let seconds = "1720000000";
        let millis = "1720000000000";
        let nanos = "1720000000000000000";

        let dt_sec = parse_time_to_datetime(seconds, 0).unwrap();
        let dt_ms = parse_time_to_datetime(millis, 0).unwrap();
        let dt_ns = parse_time_to_datetime(nanos, 0).unwrap();

        assert_eq!(dt_sec, dt_ms);
        assert_eq!(dt_ms, dt_ns);

        let expected = Utc.timestamp_opt(1_720_000_000, 0).unwrap();
        assert_eq!(dt_sec, expected);
    }

    #[test]
    fn parse_time_supports_human_formats() {
        let dt = parse_time_to_datetime("2024-01-02 03:04:05", 1).unwrap();
        let expected = Utc.with_ymd_and_hms(2024, 1, 2, 3, 4, 5).unwrap();
        assert_eq!(dt, expected);

        let dt_ms = parse_time_to_datetime("2024-01-02T03:04:05.123", 2).unwrap();
        let expected_ms =
            Utc.with_ymd_and_hms(2024, 1, 2, 3, 4, 5).unwrap() + Duration::milliseconds(123);
        assert_eq!(dt_ms, expected_ms);
    }
}
