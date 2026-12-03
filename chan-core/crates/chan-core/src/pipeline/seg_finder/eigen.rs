// 计算分段特征值的辅助方法
use crate::AnalysisContext;
use crate::common::{Direction, FxType, Result};
use serde::{Deserialize, Serialize};
use std::clone::Clone;
use std::fmt::Debug;
use std::marker::PhantomData;

use crate::Element;
use crate::ElementProvider;

/// K线合并方向枚举，对应Python的KLINE_DIR
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum KLineDirection {
    /// 向上，对应KLINE_DIR.UP
    Up,
    /// 向下，对应KLINE_DIR.DOWN
    Down,
    /// 包含关系，对应KLINE_DIR.COMBINE
    Combine,
    /// 被包含，对应KLINE_DIR.INCLUDED
    Included,
}

/// 特征点结构，用于记录特征序列中的点
/// 严格对齐Python的CEigen类和KLine_Combiner类的组合
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(bound(serialize = "", deserialize = ""))]
pub struct CEigen<T: Element> {
    #[serde(default)]
    pub is_extreme: bool,
    /// 开始时间索引
    pub time_begin: usize,
    /// 结束时间索引
    pub time_end: usize,
    /// 高点价格
    pub high: f64,
    /// 低点价格
    pub low: f64,
    /// 是否有缺口
    pub gap: bool,
    /// 分型类型 (FX_TYPE.UNKNOWN/TOP/BOTTOM)
    pub fx: FxType,
    /// 元素方向 - 对应Python中的_dir
    pub direction: Direction,
    /// 开始元素索引
    pub start_index: usize,
    /// 结束元素索引
    pub end_index: usize,
    /// 类型标记
    #[serde(skip)]
    _marker: PhantomData<T>,
}

impl<T> CEigen<T>
where
    T: Element + ElementProvider,
{
    /// 创建新的特征点 - 对齐Python的__init__方法
    pub fn new(
        element_index: usize,
        direction: KLineDirection,
        ctx: &AnalysisContext,
    ) -> Result<Self> {
        let elements = T::get_element_list(ctx);
        let element = &elements[element_index];

        // 获取K线单位，用于获取时间信息
        let begin_klu = element.get_begin_klu(ctx)?;
        let end_klu = element.get_end_klu(ctx)?;

        // 使用正确方法获取高低点
        let high = element.high(ctx);
        let low = element.low(ctx);

        let dir = match direction {
            KLineDirection::Up => Direction::Up,
            KLineDirection::Down => Direction::Down,
            _ => panic!("不支持的方向类型"), // 默认值，实际上不应该出现
        };

        Ok(Self {
            is_extreme: element.has_extreme_klc(ctx),
            time_begin: begin_klu.idx, // 使用begin_klu的idx作为时间开始索引
            time_end: end_klu.idx,     // 使用end_klu的idx作为时间结束索引
            high,
            low,
            gap: false,
            fx: FxType::Unknown,
            direction: dir,
            start_index: element_index,
            end_index: element_index,
            _marker: PhantomData,
        })
    }

    /// 测试是否可以合并 - 对应Python的test_combine方法
    pub fn test_combine(
        &self,
        element_index: usize,
        ctx: &AnalysisContext,
        exclude_included: bool,
        allow_top_equal: Option<i32>,
    ) -> Result<KLineDirection> {
        let elements = T::get_element_list(ctx);

        // 添加边界检查
        if element_index >= elements.len() {
            return Err(crate::common::ChanError::Common(
                crate::common::ErrCode::CommonError,
                format!(
                    "测试合并时索引越界: element_index={}, 数组长度={}",
                    element_index,
                    elements.len()
                ),
            ));
        }

        let element = &elements[element_index];

        // 使用正确方法获取高低点
        let item_high = element.high(ctx);
        let item_low = element.low(ctx);

        // 检查NaN值
        if item_high.is_nan() || item_low.is_nan() || self.high.is_nan() || self.low.is_nan() {
            return Err(crate::common::ChanError::Common(
                crate::common::ErrCode::CombinerErr,
                format!(
                    "合并时发现NaN值: item_high={}, item_low={}, self.high={}, self.low={}",
                    item_high, item_low, self.high, self.low
                ),
            ));
        }

        // 完全包含的情况
        if self.high >= item_high && self.low <= item_low {
            if self.is_extreme {
                return Ok(
                    if item_high / 2.0 + item_low / 2.0 >= self.high / 2.0 + self.low / 2.0 {
                        KLineDirection::Up
                    } else {
                        KLineDirection::Down
                    },
                );
            }
            return Ok(KLineDirection::Combine);
        }

        // 被完全包含的情况
        if self.high <= item_high && self.low >= item_low {
            if self.is_extreme {
                return Ok(
                    if item_high / 2.0 + item_low / 2.0 >= self.high / 2.0 + self.low / 2.0 {
                        KLineDirection::Up
                    } else {
                        KLineDirection::Down
                    },
                );
            }
            // 检查特殊的顶部或底部相等的情况
            if let Some(1) = allow_top_equal {
                if self.high == item_high && self.low > item_low {
                    return Ok(KLineDirection::Down);
                }
            } else if let Some(-1) = allow_top_equal {
                if self.low == item_low && self.high < item_high {
                    return Ok(KLineDirection::Up);
                }
            }

            // 根据exclude_included参数决定是合并还是被包含
            return if exclude_included {
                Ok(KLineDirection::Included)
            } else {
                Ok(KLineDirection::Combine)
            };
        }

        // 向下的情况
        if self.high > item_high && self.low > item_low {
            return Ok(KLineDirection::Down);
        }

        // 向上的情况
        if self.high < item_high && self.low < item_low {
            return Ok(KLineDirection::Up);
        }

        // 未知的情况，返回错误
        Err(crate::common::ChanError::Common(
            crate::common::ErrCode::CombinerErr,
            "combine type unknown".to_string(),
        ))
    }

    /// 尝试添加元素 - 对应Python的try_add方法
    pub fn try_add(
        &mut self,
        element_index: usize,
        ctx: &AnalysisContext,
        exclude_included: bool,
        allow_top_equal: Option<i32>,
    ) -> Result<KLineDirection> {
        let direction = self.test_combine(element_index, ctx, exclude_included, allow_top_equal)?;

        if direction == KLineDirection::Combine {
            let elements = T::get_element_list(ctx);

            // 添加边界检查
            if element_index >= elements.len() {
                return Err(crate::common::ChanError::Common(
                    crate::common::ErrCode::CommonError,
                    format!(
                        "尝试添加元素时索引越界: element_index={}, 数组长度={}",
                        element_index,
                        elements.len()
                    ),
                ));
            }

            let element = &elements[element_index];

            // 获取元素属性
            let item_high = element.high(ctx);
            let item_low = element.low(ctx);
            let end_klu = element.get_end_klu(ctx)?;
            let item_time_end = end_klu.idx;

            // 根据方向更新高低点
            match self.direction {
                Direction::Up => {
                    // 检查是否是一字K线的特殊情况
                    if item_high != item_low || item_high != self.high {
                        self.high = self.high.max(item_high);
                        self.low = self.low.max(item_low);
                    }
                }
                Direction::Down => {
                    // 检查是否是一字K线的特殊情况
                    if item_high != item_low || item_low != self.low {
                        self.high = self.high.min(item_high);
                        self.low = self.low.min(item_low);
                    }
                }
            }

            // 更新结束时间和索引
            self.time_end = item_time_end;
            self.end_index = element_index;
        }

        Ok(direction)
    }

    /// 设置分型类型 - 对应Python的set_fx方法
    pub fn set_fx(&mut self, fx: FxType) {
        self.fx = fx;
    }

    /// 更新分型 - 对应Python的update_fx方法
    /// pre和next参数是直接传入的前后特征点
    pub fn update_fx(
        &mut self,
        pre: &Self,
        next: &Self,
        exclude_included: bool,
        allow_top_equal: Option<i32>,
    ) {
        // 更新分型（顶/底）
        if exclude_included {
            if pre.high < self.high
                && next.high <= self.high
                && next.low < self.low
                && (allow_top_equal == Some(1) || next.high < self.high)
            {
                self.fx = FxType::Top;
            } else if next.high > self.high
                && pre.low > self.low
                && next.low >= self.low
                && (allow_top_equal == Some(-1) || next.low > self.low)
            {
                self.fx = FxType::Bottom;
            }
        } else if pre.high < self.high
            && next.high < self.high
            && pre.low < self.low
            && next.low < self.low
        {
            self.fx = FxType::Top;
        } else if pre.high > self.high
            && next.high > self.high
            && pre.low > self.low
            && next.low > self.low
        {
            self.fx = FxType::Bottom;
        }

        // 检查是否有缺口
        if (self.fx == FxType::Top && pre.high < self.low)
            || (self.fx == FxType::Bottom && pre.low > self.high)
        {
            self.gap = true;
        }
    }

    /// 获取峰值元素 - 严格对齐Python的get_peak_klu方法
    pub fn get_peak_klu(&self, ctx: &AnalysisContext, is_high: bool) -> Result<usize> {
        // 严格对齐Python代码:
        // def get_peak_klu(self, is_high) -> T:
        //     # 获取最大值 or 最小值所在klu/bi
        //     return self.get_high_peak_klu() if is_high else self.get_low_peak_klu()

        if is_high {
            self.get_high_peak_klu(ctx)
        } else {
            self.get_low_peak_klu(ctx)
        }
    }

    /// 获取高点峰值元素 - 严格对齐Python的get_high_peak_klu方法
    pub fn get_high_peak_klu(&self, ctx: &AnalysisContext) -> Result<usize> {
        // 严格对齐Python代码:
        // @make_cache
        // def get_high_peak_klu(self) -> T:
        //     for kl in self.lst[::-1]:
        //         if CCombine_Item(kl).high == self.high:
        //             return kl
        //     raise CChanException("can't find peak...", ErrCode.COMBINER_ERR)

        // 从后向前遍历所有元素
        let elements = T::get_element_list(ctx);
        for idx in (self.start_index..=self.end_index).rev() {
            let element = &elements[idx];
            if (element.high(ctx) - self.high).abs() < f64::EPSILON {
                return Ok(idx);
            }
        }

        // 如果找不到，返回错误
        Err(crate::common::ChanError::Common(
            crate::common::ErrCode::CombinerErr,
            "can't find peak...".to_string(),
        ))
    }

    /// 获取低点峰值元素 - 严格对齐Python的get_low_peak_klu方法
    pub fn get_low_peak_klu(&self, ctx: &AnalysisContext) -> Result<usize> {
        // 严格对齐Python代码:
        // @make_cache
        // def get_low_peak_klu(self) -> T:
        //     for kl in self.lst[::-1]:
        //         if CCombine_Item(kl).low == self.low:
        //             return kl
        //     raise CChanException("can't find peak...", ErrCode.COMBINER_ERR)

        // 从后向前遍历所有元素
        let elements = T::get_element_list(ctx);
        for idx in (self.start_index..=self.end_index).rev() {
            let element = &elements[idx];
            if (element.low(ctx) - self.low).abs() < f64::EPSILON {
                return Ok(idx);
            }
        }

        // 如果找不到，返回错误
        Err(crate::common::ChanError::Common(
            crate::common::ErrCode::CombinerErr,
            "can't find peak...".to_string(),
        ))
    }

    /// 获取峰值笔索引 - 严格对齐Python的GetPeakBiIdx方法
    pub fn get_peak_bi_idx(&self, ctx: &AnalysisContext) -> Result<usize> {
        // 严格对齐Python代码:
        // def GetPeakBiIdx(self):
        //     assert self.fx != FX_TYPE.UNKNOWN
        //     bi_dir = self.lst[0].dir
        //     if bi_dir == BI_DIR.UP:  # 下降线段
        //         return self.get_peak_klu(is_high=False).idx-1
        //     else:
        //         return self.get_peak_klu(is_high=True).idx-1

        // 断言检查
        debug_assert!(self.fx != FxType::Unknown, "分型类型不能为Unknown");

        // 获取第一个元素的方向
        let elements = T::get_element_list(ctx);
        let first_element = &elements[self.start_index];
        let bi_dir = first_element.dir();

        // 根据方向决定获取高点还是低点
        if bi_dir == crate::common::Direction::Up {
            // 下降线段
            // 获取低点
            let peak_element_idx = self.get_peak_klu(ctx, false)?;
            Ok(peak_element_idx.saturating_sub(1))
        } else {
            // 获取高点
            let peak_element_idx = self.get_peak_klu(ctx, true)?;
            Ok(peak_element_idx.saturating_sub(1))
        }
    }
}

#[cfg(test)]
mod extreme_eigen_tests {
    use super::*;
    use crate::{CBi, CFreq, CKLine, KLineCombineDir, KLineUnit};
    #[test]
    fn extreme_bi_eigen_rejects_both_containment_directions() {
        let mut ctx = AnalysisContext::default();
        for (idx, (high, low)) in [
            (210.0, 209.0),
            (11.0, 10.0),
            (120.0, 119.0),
            (111.0, 110.0),
            (300.0, 299.0),
            (2.0, 1.0),
        ]
        .into_iter()
        .enumerate()
        {
            let klu = KLineUnit::from_valid_bar(
                idx,
                CFreq::new(60),
                idx as i64,
                low,
                high,
                low,
                high,
                0.0,
            );
            let mut klc = CKLine::new(idx, &klu, KLineCombineDir::Down);
            klc.fx_type = if idx % 2 == 0 {
                FxType::Top
            } else {
                FxType::Bottom
            };
            ctx.klus.push(klu);
            ctx.klcs.push(klc);
        }
        ctx.klcs[0].is_extreme = true;
        for idx in 0..3 {
            let bi = CBi::new(idx, &ctx.klcs[idx * 2], &ctx.klcs[idx * 2 + 1], true).unwrap();
            ctx.bis.push(bi);
        }
        let mut eigen = CEigen::<CBi>::new(0, KLineDirection::Down, &ctx).unwrap();
        assert!(eigen.is_extreme);
        for exclude in [false, true] {
            assert_eq!(
                eigen.test_combine(1, &ctx, exclude, None).unwrap(),
                KLineDirection::Up
            );
            assert_eq!(
                eigen.test_combine(2, &ctx, exclude, None).unwrap(),
                KLineDirection::Up
            );
        }
        eigen.is_extreme = false;
        assert_eq!(
            eigen.test_combine(1, &ctx, true, None).unwrap(),
            KLineDirection::Combine
        );
        assert_eq!(
            eigen.test_combine(2, &ctx, true, None).unwrap(),
            KLineDirection::Included
        );
    }
}
