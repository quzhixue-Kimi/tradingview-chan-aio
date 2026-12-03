// 分型特征评估与自适应判断工具
use crate::AnalysisContext;
use crate::Element;
use crate::ElementProvider;
use crate::common::{Direction, FxType, Result};
use crate::pipeline::KLineDirection;
use serde::{Deserialize, Serialize};
use std::marker::PhantomData;

use super::CEigen;

/// 特征序列处理器，用于检测顶底分型
/// 严格对齐Python的CEigenFX类
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(bound(serialize = "", deserialize = ""))]
pub struct CEigenFX<T: Element + ElementProvider> {
    /// 线段方向，对应Python的dir
    pub dir: Direction,
    pub actual_break_flag: bool,
    /// 分型元素，对应Python的ele=[None, None, None]
    pub ele: [Option<CEigen<T>>; 3],
    /// 元素索引列表，对应Python的lst
    pub lst: Vec<usize>,
    /// 排除包含关系标志
    pub exclude_included: bool,
    /// K线方向，对应Python的kl_dir
    pub kl_dir: KLineDirection,
    /// 最后一个有效元素，对应Python的last_evidence_bi
    pub last_evidence_bi: Option<usize>,
    /// Confirmation at the time of evidence selection, including reverse fractals.
    pub(crate) last_evidence_bi_is_sure: bool,
    /// 分型级别
    pub lv: usize,
    /// 元素类型标记，不存储实际数据
    #[serde(skip)]
    pub _marker: PhantomData<T>,
}

impl<T: Element + ElementProvider> CEigenFX<T> {
    /// 创建新的特征序列处理器，严格对齐Python的__init__方法
    /// Python代码: def __init__(self, _dir: BI_DIR, exclude_included=True, lv=SEG_TYPE.BI):
    pub fn new(direction: Direction, exclude_included: Option<bool>, lv: Option<usize>) -> Self {
        Self {
            dir: direction,
            actual_break_flag: true,
            ele: [None, None, None],
            lst: Vec::with_capacity(32),
            exclude_included: exclude_included.unwrap_or(true), // 默认排除包含关系，与Python实现保持一致
            kl_dir: if direction == Direction::Up {
                KLineDirection::Up
            } else {
                KLineDirection::Down
            },
            last_evidence_bi: None,
            last_evidence_bi_is_sure: false,
            lv: lv.unwrap_or(0), // 默认对应SEG_TYPE.BI
            _marker: PhantomData,
        }
    }

    /// 清空所有数据
    pub fn clear(&mut self) {
        self.ele = [None, None, None];
        self.lst.clear();
        // Like CEigenFX.clear, retain evidence until a new third element replaces it.
    }

    /// 重置特征序列处理器，对应Python的reset方法
    pub fn reset(&mut self, ctx: &AnalysisContext) -> Result<bool> {
        // 对应Python: bi_tmp_list = list(self.lst[1:])
        let bi_tmp_list = self.lst.iter().skip(1).cloned().collect::<Vec<_>>();

        // 对应Python: if self.exclude_included:
        if self.exclude_included {
            // 对应Python: self.clear()
            self.clear();

            // 对应Python: for bi in bi_tmp_list:
            for &idx in &bi_tmp_list {
                // 对应Python: if self.add(bi):
                //                 return True
                let element = &T::get_element_list(ctx)[idx]; // 使用T::get_element_list替代get_element_by_index
                if self.add(element, ctx)? {
                    return Ok(true);
                }
            }
        }
        // 对应Python: else:
        else {
            // 对应Python: assert self.ele[1] is not None
            assert!(self.ele[1].is_some(), "重置时ele[1]不应为None");

            let ele2_begin_idx = self.ele[1].as_ref().unwrap().start_index;

            // 对应Python: self.ele[0], self.ele[1], self.ele[2] = self.ele[1], self.ele[2], None
            self.ele[0] = self.ele[1].take();
            self.ele[1] = self.ele[2].take();
            self.ele[2] = None;

            // 对应Python: self.lst = [bi for bi in bi_tmp_list if bi.idx >= ele2_begin_idx]
            self.lst = bi_tmp_list
                .into_iter()
                .filter(|&idx| idx >= ele2_begin_idx)
                .collect();
        }

        // 对应Python: return False
        Ok(false)
    }

    /// 判断是否是上升方向，对应Python的is_up方法
    pub fn is_up(&self) -> bool {
        self.dir == Direction::Up
    }

    /// 判断是否是下降方向，对应Python的is_down方法
    pub fn is_down(&self) -> bool {
        self.dir == Direction::Down
    }

    /// 处理第一个元素，对应Python的treat_first_ele方法
    pub fn treat_first_ele(&mut self, element: &T, ctx: &AnalysisContext) -> Result<bool> {
        // 对应Python: self.ele[0] = CEigen(bi, self.kl_dir)
        self.ele[0] = Some(CEigen::new(element.idx() as usize, self.kl_dir, ctx)?);

        // 对应Python: return False
        Ok(false)
    }

    /// 处理第二个元素，对应Python的treat_second_ele方法
    pub fn treat_second_ele(&mut self, element: &T, ctx: &AnalysisContext) -> Result<bool> {
        assert!(self.ele[0].is_some());

        // 对应Python: combine_dir = self.ele[0].try_add(bi, exclude_included=self.exclude_included)
        let first_eigen = self.ele[0].as_mut().unwrap();
        let combine_dir =
            first_eigen.try_add(element.idx() as usize, ctx, self.exclude_included, None)?;

        // 对应Python: if combine_dir != KLINE_DIR.COMBINE:
        if combine_dir != KLineDirection::Combine {
            // 不能合并
            // 对应Python: self.ele[1] = CEigen(bi, self.kl_dir)
            self.ele[1] = Some(CEigen::new(element.idx() as usize, self.kl_dir, ctx)?);

            // 对应Python: if (self.is_up() and self.ele[1].high < self.ele[0].high) or (self.is_down() and self.ele[1].low > self.ele[0].low):
            let invalid_formation = if self.is_up() {
                // 前两元素不可能成为分形
                self.ele[1].as_ref().unwrap().high < self.ele[0].as_ref().unwrap().high
            } else {
                self.ele[1].as_ref().unwrap().low > self.ele[0].as_ref().unwrap().low
            };

            // 对应Python: return self.reset()
            if invalid_formation {
                return self.reset(ctx);
            }
        }

        // 对应Python: return False
        Ok(false)
    }

    /// 更新分型，对应Python中ele[1].update_fx()的功能
    /// 这是一个辅助方法，避免在treat_third_ele中的借用冲突
    fn update_fx(&mut self, allow_top_equal: Option<i32>) -> Result<()> {
        // 安全地获取值而不持有引用
        let e0_high = self.ele[0].as_ref().unwrap().high;
        let e0_low = self.ele[0].as_ref().unwrap().low;
        let e2_high = self.ele[2].as_ref().unwrap().high;
        let e2_low = self.ele[2].as_ref().unwrap().low;

        // 获取e1的可变引用并更新fx
        if let Some(e1) = self.ele[1].as_mut() {
            // 实现Python中update_fx的逻辑
            if self.exclude_included {
                if e0_high < e1.high
                    && e2_high <= e1.high
                    && e2_low < e1.low
                    && (allow_top_equal == Some(1) || e2_high < e1.high)
                {
                    e1.fx = FxType::Top;
                } else if e2_high > e1.high
                    && e0_low > e1.low
                    && e2_low >= e1.low
                    && (allow_top_equal == Some(-1) || e2_low > e1.low)
                {
                    e1.fx = FxType::Bottom;
                }
            } else if e0_high < e1.high && e2_high < e1.high && e0_low < e1.low && e2_low < e1.low {
                e1.fx = FxType::Top;
            } else if e0_high > e1.high && e2_high > e1.high && e0_low > e1.low && e2_low > e1.low {
                e1.fx = FxType::Bottom;
            }

            // 检查是否有缺口
            if (e1.fx == FxType::Top && e0_high < e1.low)
                || (e1.fx == FxType::Bottom && e0_low > e1.high)
            {
                e1.gap = true;
            }
        }

        Ok(())
    }

    /// 处理第三个元素，对应Python的treat_third_ele方法
    pub fn treat_third_ele(&mut self, element: &T, ctx: &AnalysisContext) -> Result<bool> {
        // 对应Python: assert self.ele[0] is not None
        // 对应Python: assert self.ele[1] is not None
        assert!(self.ele[0].is_some());
        assert!(self.ele[1].is_some());

        // 对应Python: self.last_evidence_bi = bi
        self.last_evidence_bi = Some(element.idx() as usize);
        self.last_evidence_bi_is_sure = element.is_used_to_be_sure();

        // 对应Python: allow_top_equal = (1 if bi.is_down() else -1) if self.exclude_included else None
        let allow_top_equal = if self.exclude_included {
            Some(if element.is_down() { 1 } else { -1 })
        } else {
            None
        };

        // 对应Python: combine_dir = self.ele[1].try_add(bi, allow_top_equal=allow_top_equal)
        let combine_dir = self.ele[1].as_mut().unwrap().try_add(
            element.idx() as usize,
            ctx,
            false,
            allow_top_equal,
        )?;

        // 对应Python: if combine_dir == KLINE_DIR.COMBINE:
        if combine_dir == KLineDirection::Combine {
            // 对应Python: return False
            return Ok(false);
        }

        // 对应Python: self.ele[2] = CEigen(bi, combine_dir)
        self.ele[2] = Some(CEigen::new(element.idx() as usize, combine_dir, ctx)?);

        // 对应Python: if not self.actual_break():
        if !self.actual_break(ctx)? {
            // 对应Python: return self.reset()
            return self.reset(ctx);
        }

        // 对应Python: self.ele[1].update_fx(self.ele[0], self.ele[2], exclude_included=self.exclude_included, allow_top_equal=allow_top_equal)
        // 使用新的辅助方法避免借用冲突
        self.update_fx(allow_top_equal)?;

        // 对应Python: fx = self.ele[1].fx
        let fx = self.ele[1].as_ref().unwrap().fx;

        // 对应Python: is_fx = (self.is_up() and fx == FX_TYPE.TOP) or (self.is_down() and fx == FX_TYPE.BOTTOM)
        let is_fx = (self.is_up() && fx == FxType::Top) || (self.is_down() && fx == FxType::Bottom);

        // 对应Python: return True if is_fx else self.reset()
        if is_fx { Ok(true) } else { self.reset(ctx) }
    }

    /// 添加元素，对应Python的add方法
    /// 返回值：None表示未形成分型，Some(true)表示形成了分型
    pub fn add(&mut self, element: &T, ctx: &AnalysisContext) -> Result<bool> {
        // 检查元素方向是否与特征序列方向相反
        debug_assert!(element.dir() != self.dir, "元素方向与特征序列方向相反");

        // 添加元素到列表
        self.lst.push(element.idx() as usize);

        if self.ele[0].is_none() {
            self.treat_first_ele(element, ctx)
        } else if self.ele[1].is_none() {
            self.treat_second_ele(element, ctx)
        } else if self.ele[2].is_none() {
            self.treat_third_ele(element, ctx)
        } else {
            // 对应Python: raise CChanException
            Err(crate::common::ChanError::Logic(
                crate::common::ErrCode::CommonError,
                format!(
                    "特征序列3个元素都已找齐还没处理! 当前元素索引:{}, 当前状态:{:?}",
                    element.idx(),
                    self.ele
                ),
            ))
        }
    }

    /// 检查是否有实际的突破，对应Python的actual_break方法
    fn actual_break(&mut self, ctx: &AnalysisContext) -> Result<bool> {
        // 对应Python: if not self.exclude_included:
        if !self.exclude_included {
            // 对应Python: return True
            return Ok(true);
        }

        // 对应Python: assert self.ele[2] and self.ele[1]
        assert!(self.ele[2].is_some());
        assert!(self.ele[1].is_some());

        let e1 = self.ele[1].as_ref().unwrap();
        let e2 = self.ele[2].as_ref().unwrap();

        let e1_last = &T::get_element_list(ctx)[e1.end_index];

        // 对应Python: if (self.is_up() and self.ele[2].low < self.ele[1][-1]._low()) or (self.is_down() and self.ele[2].high > self.ele[1][-1]._high()):
        // 在Python中，self.ele[1][-1]相当于取ele[1]中的最后一个元素，我们需要获取e1的末尾元素的信息
        if (self.is_up() && e2.low < e1_last.low(ctx))
            || (self.is_down() && e2.high > e1_last.high(ctx))
        {
            // 对应Python: return True
            return Ok(true);
        }

        // 对应Python: assert len(self.ele[2]) == 1
        // 在Rust实现中，我们假设ele[2]中的元素只有一个，直接使用其e2.start_index
        assert!(e2.start_index == e2.end_index);

        // 对应Python: ele2_bi = self.ele[2][0]
        let ele2_idx = e2.start_index;
        let ele2_bi = &T::get_element_list(ctx)[ele2_idx];

        // 对应Python: if ele2_bi.next and ele2_bi.next.next:
        // 检查是否有后面两个元素
        let elements_count = T::get_element_list(ctx).len();

        if ele2_idx + 2 < elements_count {
            let next_next_idx = ele2_idx + 2;
            let next_next = &T::get_element_list(ctx)[next_next_idx];

            // 对应Python: if ele2_bi.is_down() and ele2_bi.next.next._low() < ele2_bi._low():
            if ele2_bi.is_down() {
                let next_next_low = next_next.low(ctx);
                let ele2_low = ele2_bi.low(ctx);

                if next_next_low < ele2_low {
                    // 对应Python: self.last_evidence_bi = ele2_bi.next.next
                    self.last_evidence_bi = Some(next_next_idx);
                    self.last_evidence_bi_is_sure = next_next.is_used_to_be_sure();
                    // 对应Python: return True
                    return Ok(true);
                }
            }
            // 对应Python: elif ele2_bi.is_up() and ele2_bi.next.next._high() > ele2_bi._high():
            else if ele2_bi.is_up() {
                let next_next_high = next_next.high(ctx);
                let ele2_high = ele2_bi.high(ctx);

                if next_next_high > ele2_high {
                    // 对应Python: self.last_evidence_bi = ele2_bi.next.next
                    self.last_evidence_bi = Some(next_next_idx);
                    self.last_evidence_bi_is_sure = next_next.is_used_to_be_sure();
                    // 对应Python: return True
                    return Ok(true);
                }
            }
        }

        if ele2_idx + 2 >= elements_count {
            if ele2_idx + 1 >= elements_count || !(
                (self.is_up() && T::get_element_list(ctx)[ele2_idx + 1].high(ctx) > e1.high)
                || (self.is_down() && T::get_element_list(ctx)[ele2_idx + 1].low(ctx) < e1.low)
            ) {
                self.actual_break_flag = false;
                return Ok(true);
            }
        } else if !T::get_element_list(ctx)[ele2_idx + 2].is_used_to_be_sure() || ele2_idx + 3 >= elements_count {
            self.actual_break_flag = false;
            return Ok(true);
        }
        Ok(false)
    }

    /// 获取所有元素是否确定，对应Python的all_bi_is_sure方法
    pub fn all_bi_is_sure(&self, ctx: &AnalysisContext) -> bool {
        assert!(self.last_evidence_bi.is_some());
        let elements = T::get_element_list(ctx);
        self.last_evidence_bi_is_sure
            && self.lst.iter().all(|&idx| elements[idx].is_used_to_be_sure())
    }

    /// 获取峰值笔索引，对应Python的GetPeakBiIdx方法
    pub fn get_peak_bi_idx(&self, ctx: &AnalysisContext) -> Result<usize> {
        assert!(self.ele[1].is_some());
        if let Some(e1) = &self.ele[1] {
            return e1.get_peak_bi_idx(ctx);
        }

        Err(crate::common::ChanError::Logic(
            crate::common::ErrCode::CommonError,
            "获取峰值笔索引时，中间元素必须存在".to_string(),
        ))
    }

    /// 检查是否可以形成分型的结束，对应Python的can_be_end方法
    pub fn can_be_end(&mut self, ctx: &AnalysisContext) -> Result<Option<bool>> {
        assert!(self.ele[1].is_some());

        if self.ele[1].as_ref().unwrap().gap {
            assert!(self.ele[0].is_some());

            let end_bi_idx = self.get_peak_bi_idx(ctx)?;

            let element = &T::get_element_list(ctx)[end_bi_idx];
            let thred_value = element.get_end_val(ctx);

            let break_thred = if self.is_up() {
                self.ele[0].as_ref().unwrap().low
            } else {
                self.ele[0].as_ref().unwrap().high
            };

            self.find_revert_fx(ctx, end_bi_idx + 2, thred_value, break_thred)
        } else {
            Ok(if self.actual_break_flag { Some(true) } else { None })
        }
    }

    /// 查找反向特征序列，对齐Python版本的find_revert_fx
    pub fn find_revert_fx(
        &mut self,
        ctx: &AnalysisContext,
        begin_idx: usize,
        _thred_value: f64,
        _break_thred: f64,
    ) -> Result<Option<bool>> {
        // 对应Python: COMMON_COMBINE = True  # 是否用普通分形合并规则处理
        const COMMON_COMBINE: bool = false;

        // 检查索引范围
        if begin_idx >= T::get_element_list(ctx).len() {
            // 对应Python: 返回None，表示找到最后了
            return Ok(None);
        }

        // 对应Python: first_bi_dir = bi_list[begin_idx].dir  # down则是要找顶分型
        let first_element = &T::get_element_list(ctx)[begin_idx];
        let first_bi_dir = first_element.dir();

        // 对应Python: egien_fx = CEigenFX(revert_bi_dir(first_bi_dir), exclude_included=not COMMON_COMBINE, lv=self.lv)
        let revert_dir = match first_bi_dir {
            Direction::Up => Direction::Down,
            Direction::Down => Direction::Up,
        };

        let mut egien_fx = Self::new(revert_dir, Some(!COMMON_COMBINE), Some(self.lv));

        // 对应Python: for bi in bi_list[begin_idx::2]:
        let mut i = begin_idx;
        let elements_len = T::get_element_list(ctx).len();

        while i < elements_len {
            let element = &T::get_element_list(ctx)[i];

            // 对应Python: if egien_fx.add(bi):
            if egien_fx.add(element, ctx)? {
                // 对应Python: if COMMON_COMBINE: return True
                if COMMON_COMBINE {
                    return Ok(Some(true));
                }

                // 对应Python: while True: 循环处理
                loop {
                    // 对应Python: _test = egien_fx.can_be_end(bi_list)
                    let mut test_result = egien_fx.can_be_end(ctx)?;
                    if !egien_fx.actual_break_flag {
                        test_result = None;
                    }

                    // 对应Python: if _test in [True, None]:
                    if test_result == Some(true) || test_result.is_none() {
                        let evidence_idx = egien_fx.ele[2].as_ref().expect("reverse fractal").end_index;
                        self.last_evidence_bi = Some(evidence_idx);
                        if test_result == Some(true) {
                            self.last_evidence_bi_is_sure =
                                T::get_element_list(ctx)[evidence_idx].is_used_to_be_sure()
                                && egien_fx.last_evidence_bi_is_sure;
                        }
                        // 对应Python: return _test
                        return Ok(test_result);
                    }
                    // 对应Python: elif not egien_fx.reset():
                    else if !egien_fx.reset(ctx)? {
                        // 对应Python: break
                        break;
                    }
                }
            }

            // 移到下一个要处理的元素（每隔一个处理）
            i += 2;

            // 确保下一次循环不会越界
            if i >= elements_len {
                break;
            }
        }

        // 对应Python: return None
        Ok(None)
    }
}
