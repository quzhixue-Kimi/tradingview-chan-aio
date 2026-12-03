// 中枢末尾扩展规则中心：集中承载末尾扩展允许条件与写回投影。

/// `try_add_to_end` 纯规则所需的最小输入。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZSExtendInput {
    /// 当前中枢区间低点。
    pub zs_low: f64,
    /// 当前中枢区间高点。
    pub zs_high: f64,
    /// 当前中枢峰值低点。
    pub zs_peak_low: f64,
    /// 当前中枢峰值高点。
    pub zs_peak_high: f64,
    /// 当前中枢起始元素索引。
    pub begin_element_id: usize,
    /// 当前中枢结束元素索引。
    pub end_element_id: usize,
    /// 待追加元素低点。
    pub element_low: f64,
    /// 待追加元素高点。
    pub element_high: f64,
    /// 待追加元素结束 K 线单元索引。
    pub element_end_klu_id: usize,
    /// 待追加元素索引。
    pub element_id: usize,
    /// 单笔中枢起始元素低点投影。
    pub begin_element_low: Option<f64>,
    /// 单笔中枢起始元素高点投影。
    pub begin_element_high: Option<f64>,
}

/// 单笔中枢扩展时需要写回的区间投影。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZSRangeProjection {
    /// 扩展后的中枢低点。
    pub low: f64,
    /// 扩展后的中枢高点。
    pub high: f64,
    /// 扩展后的中枢中点。
    pub mid: f64,
}

/// 中枢末尾扩展成功后应写回的最小投影。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZSExtendProjection {
    /// 若是单笔中枢，需要同步更新区间。
    pub range: Option<ZSRangeProjection>,
    /// 扩展后的峰值低点。
    pub peak_low: f64,
    /// 扩展后的峰值高点。
    pub peak_high: f64,
    /// 扩展后的结束 K 线单元索引。
    pub end_klu_id: usize,
    /// 扩展后的结束元素索引。
    pub end_element_id: usize,
}

/// `try_add_to_end` 的纯规则结果。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ZSExtendResult {
    /// 当前元素不在中枢范围内，拒绝扩展。
    Reject,
    /// 当前元素允许扩展，并给出应写回的投影。
    Extend(ZSExtendProjection),
}

/// 纯判断当前元素是否允许扩展到中枢末尾，并生成写回投影。
#[inline]
pub fn decide_zs_extend(input: ZSExtendInput) -> ZSExtendResult {
    let in_range = input.element_high > input.zs_low && input.zs_high > input.element_low;
    if !in_range {
        return ZSExtendResult::Reject;
    }

    let range = if input.begin_element_id == input.end_element_id {
        if let (Some(begin_low), Some(begin_high)) =
            (input.begin_element_low, input.begin_element_high)
        {
            let low = begin_low.max(input.element_low);
            let high = begin_high.min(input.element_high);
            Some(ZSRangeProjection {
                low,
                high,
                mid: (low + high) / 2.0,
            })
        } else {
            None
        }
    } else {
        None
    };

    ZSExtendResult::Extend(ZSExtendProjection {
        range,
        peak_low: input.zs_peak_low.min(input.element_low),
        peak_high: input.zs_peak_high.max(input.element_high),
        end_klu_id: input.element_end_klu_id,
        end_element_id: input.element_id,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        ZSExtendInput, ZSExtendProjection, ZSExtendResult, ZSRangeProjection, decide_zs_extend,
    };

    /// 当前元素与中枢区间无交集时，必须拒绝扩展。
    #[test]
    fn reject_when_element_is_out_of_range() {
        let input = ZSExtendInput {
            zs_low: 10.0,
            zs_high: 20.0,
            zs_peak_low: 8.0,
            zs_peak_high: 22.0,
            begin_element_id: 1,
            end_element_id: 2,
            element_low: 21.0,
            element_high: 25.0,
            element_end_klu_id: 9,
            element_id: 3,
            begin_element_low: None,
            begin_element_high: None,
        };

        assert_eq!(decide_zs_extend(input), ZSExtendResult::Reject);
    }

    /// 单笔中枢扩展时，区间投影必须同步更新。
    #[test]
    fn extend_one_bi_zs_updates_range_projection() {
        let input = ZSExtendInput {
            zs_low: 10.0,
            zs_high: 14.0,
            zs_peak_low: 9.0,
            zs_peak_high: 15.0,
            begin_element_id: 1,
            end_element_id: 1,
            element_low: 11.0,
            element_high: 13.0,
            element_end_klu_id: 8,
            element_id: 2,
            begin_element_low: Some(10.0),
            begin_element_high: Some(14.0),
        };

        assert_eq!(
            decide_zs_extend(input),
            ZSExtendResult::Extend(ZSExtendProjection {
                range: Some(ZSRangeProjection {
                    low: 11.0,
                    high: 13.0,
                    mid: 12.0,
                }),
                peak_low: 9.0,
                peak_high: 15.0,
                end_klu_id: 8,
                end_element_id: 2,
            })
        );
    }

    /// 多元素中枢扩展时，只更新末尾和峰值，不重算主区间。
    #[test]
    fn extend_multi_element_zs_keeps_range_projection_empty() {
        let input = ZSExtendInput {
            zs_low: 10.0,
            zs_high: 20.0,
            zs_peak_low: 8.0,
            zs_peak_high: 21.0,
            begin_element_id: 1,
            end_element_id: 3,
            element_low: 12.0,
            element_high: 18.0,
            element_end_klu_id: 11,
            element_id: 4,
            begin_element_low: Some(9.0),
            begin_element_high: Some(19.0),
        };

        assert_eq!(
            decide_zs_extend(input),
            ZSExtendResult::Extend(ZSExtendProjection {
                range: None,
                peak_low: 8.0,
                peak_high: 21.0,
                end_klu_id: 11,
                end_element_id: 4,
            })
        );
    }
}
