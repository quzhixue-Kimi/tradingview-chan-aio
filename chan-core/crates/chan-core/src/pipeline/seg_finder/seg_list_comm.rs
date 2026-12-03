// 常规版分段列表实现
use crate::AnalysisContext;
use crate::CSeg;
use crate::CSegConfig;
use crate::Element;
use crate::ElementProvider;
use crate::SegProvider;
use crate::common::{Direction, ErrCode, Result, SegType};
use crate::config::LeftSegMethod;
use crate::domain::structs::SegReason;
use serde::{Deserialize, Serialize};
use std::marker::PhantomData;

/// 线段列表通用处理
/// 严格对齐Python的CSegListComm类
#[derive(Debug, Serialize, Deserialize)]
pub struct CSegListComm<T>
where
    T: Element + ElementProvider + SegProvider,
{
    // pychan/Seg/SegListComm.py: self.lst: List[CSeg[SUB_LINE_TYPE]] = []

    // pychan/Seg/SegListComm.py: self.lv = lv
    pub lv: SegType,
    // pychan/Seg/SegListComm.py: self.config = seg_config
    pub config: CSegConfig,
    // 类型标记
    #[serde(skip)]
    _marker: PhantomData<T>,
}

impl<T> Clone for CSegListComm<T>
where
    T: Element + ElementProvider + SegProvider,
{
    fn clone(&self) -> Self {
        Self {
            lv: self.lv,
            config: self.config.clone(),
            _marker: PhantomData,
        }
    }
}

impl<T> CSegListComm<T>
where
    T: Element + ElementProvider + SegProvider,
{
    /// 创建线段列表处理器
    /// pychan/Seg/SegListComm.py: def __init__(self, seg_config=CSegConfig(), lv=SEG_TYPE.BI)
    pub fn new(seg_config: CSegConfig, lv: SegType) -> Self {
        let mut seglist = Self {
            lv,
            config: seg_config,
            _marker: PhantomData,
        };
        seglist.do_init();
        seglist
    }

    /// 初始化列表
    /// pychan/Seg/SegListComm.py: def do_init(self)
    pub fn do_init(&mut self) {
        // pychan/Seg/SegListComm.py: self.lst = []
    }

    /// 检查最后一个确定线段之后的笔是否突破了该线段最后一笔
    /// pychan/Seg/SegListComm.py: def left_bi_break(self, bi_lst: CBiList)
    pub fn left_bi_break(&self, ctx: &AnalysisContext) -> bool {
        // pychan/Seg/SegListComm.py: if len(self) == 0:
        //                               return False
        let segs = T::get_seg_list(ctx);
        if segs.is_empty() {
            return false;
        }

        // 获取最后一个线段
        let last_seg = &segs[segs.len() - 1];

        // pychan/Seg/SegListComm.py: last_seg_end_bi = self[-1].end_bi
        let last_seg_end_bi_idx = last_seg.end_element_id;
        let elements = T::get_element_list(ctx);
        let last_seg_end_bi = &elements[last_seg_end_bi_idx];

        let last_seg_end_bi_idx_int = last_seg_end_bi.idx() as usize;

        // 遍历后续元素检查是否有突破
        for bi in elements.iter().skip(last_seg_end_bi_idx_int + 1) {
            if (last_seg_end_bi.is_up() && bi.high(ctx) > last_seg_end_bi.high(ctx))
                || (last_seg_end_bi.is_down() && bi.low(ctx) < last_seg_end_bi.low(ctx))
            {
                return true;
            }
        }

        false
    }

    /// 收集第一个线段
    /// pychan/Seg/SegListComm.py: def collect_first_seg(self, bi_lst: CBiList)
    pub fn collect_first_seg(&mut self, ctx: &mut AnalysisContext) -> Result<()> {
        let elements = T::get_element_list(ctx);

        // pychan/Seg/SegListComm.py: if len(bi_lst) < 3:
        //                               return
        if elements.len() < 3 {
            return Ok(());
        }

        // pychan/Seg/SegListComm.py: if self.config.left_method == LEFT_SEG_METHOD.PEAK
        if self.config.left_seg_method == LeftSegMethod::Peak {
            // 计算最高点和最低点
            let mut high = elements[0].high(ctx);
            let mut low = elements[0].low(ctx);

            for element in elements.iter() {
                high = high.max(element.high(ctx));
                low = low.min(element.low(ctx));
            }

            // 获取第一个元素的起始值
            let begin_val = elements[0].get_begin_val(ctx);

            // Python: if abs(_high-bi_lst[0].get_begin_val()) >= abs(_low-bi_lst[0].get_begin_val())
            if (high - begin_val).abs() >= (low - begin_val).abs() {
                // Python: peak_bi = FindPeakBi(bi_lst, is_high=True)
                let peak_bi_idx = find_peak_bi::<T>(ctx, 0, elements.len() - 1, true)?;

                // Python: assert peak_bi is not None
                debug_assert!(peak_bi_idx.is_some(), "找不到高点峰值");

                if let Some(peak_idx) = peak_bi_idx {
                    // Python: self.add_new_seg(bi_lst, peak_bi.idx, is_sure=False, seg_dir=BI_DIR.UP, split_first_seg=False, reason="0seg_find_high")
                    self.add_new_seg(
                        ctx,
                        peak_idx,
                        false,
                        Some(Direction::Up),
                        false,
                        SegReason::ZeroSegFindHigh,
                    )?;
                }
            } else {
                // Python: peak_bi = FindPeakBi(bi_lst, is_high=False)
                let peak_bi_idx = find_peak_bi::<T>(ctx, 0, elements.len() - 1, false)?;

                // Python: assert peak_bi is not None
                debug_assert!(peak_bi_idx.is_some(), "找不到低点峰值");

                if let Some(peak_idx) = peak_bi_idx {
                    // Python: self.add_new_seg(bi_lst, peak_bi.idx, is_sure=False, seg_dir=BI_DIR.DOWN, split_first_seg=False, reason="0seg_find_low")
                    self.add_new_seg(
                        ctx,
                        peak_idx,
                        false,
                        Some(Direction::Down),
                        false,
                        SegReason::ZeroSegFindLow,
                    )?;
                }
            }

            // Python: self.collect_left_as_seg(bi_lst)
            self.collect_left_as_seg(ctx)?;
        }
        // Python: elif self.config.left_method == LEFT_SEG_METHOD.ALL
        else if self.config.left_seg_method == LeftSegMethod::All {
            // 获取最后一个元素的结束值和第一个元素的起始值
            let end_val = elements[elements.len() - 1].get_end_val(ctx);
            let begin_val = elements[0].get_begin_val(ctx);

            // Python: _dir = BI_DIR.UP if bi_lst[-1].get_end_val() >= bi_lst[0].get_begin_val() else BI_DIR.DOWN
            let dir = if end_val >= begin_val {
                Direction::Up
            } else {
                Direction::Down
            };

            // Python: self.add_new_seg(bi_lst, bi_lst[-1].idx, is_sure=False, seg_dir=_dir, split_first_seg=False, reason="0seg_collect_all")
            self.add_new_seg(
                ctx,
                elements.len() - 1,
                false,
                Some(dir),
                false,
                SegReason::ZeroSegCollectAll,
            )?;
        } else {
            // Python: raise CChanException(f"unknown seg left_method = {self.config.left_method}", ErrCode.PARA_ERROR)
            return Err(crate::common::ChanError::Common(
                ErrCode::ParaError,
                format!("未知的线段左侧处理方法: {:?}", self.config.left_seg_method),
            ));
        }

        Ok(())
    }

    /// 使用峰值方法收集左侧线段
    /// pychan/Seg/SegListComm.py: def collect_left_seg_peak_method(self, last_seg_end_bi, bi_lst)
    pub fn collect_left_seg_peak_method(
        &mut self,
        ctx: &mut AnalysisContext,
        last_seg_end_bi_idx: usize,
    ) -> Result<()> {
        let elements = T::get_element_list(ctx);
        let last_seg_end_bi = &elements[last_seg_end_bi_idx];
        let mut find_new_seg = false;

        // Python: if last_seg_end_bi.is_down()
        if last_seg_end_bi.is_down() {
            // 获取last_seg_end_bi.idx+3及之后的元素，查找高点
            let start_idx = (last_seg_end_bi.idx() as usize) + 3;
            if start_idx < elements.len() {
                // Python: peak_bi = FindPeakBi(bi_lst[last_seg_end_bi.idx+3:], is_high=True)
                let peak_bi_idx = find_peak_bi::<T>(ctx, start_idx, elements.len() - 1, true)?;

                // Python: if peak_bi and peak_bi.idx - last_seg_end_bi.idx >= 3
                if let Some(peak_idx) = peak_bi_idx {
                    let peak_bi = &elements[peak_idx];
                    if (peak_bi.idx() as usize) - (last_seg_end_bi.idx() as usize) >= 3 {
                        // Python: self.add_new_seg(bi_lst, peak_bi.idx, is_sure=False, seg_dir=BI_DIR.UP, reason="collectleft_find_high")
                        self.add_new_seg(
                            ctx,
                            peak_idx,
                            false,
                            Some(Direction::Up),
                            true,
                            SegReason::CollectLeftFindHigh,
                        )?;
                        find_new_seg = true;
                    }
                }
            }
        } else {
            // 获取last_seg_end_bi.idx+3及之后的元素，查找低点
            let start_idx = (last_seg_end_bi.idx() as usize) + 3;
            if start_idx < elements.len() {
                // Python: peak_bi = FindPeakBi(bi_lst[last_seg_end_bi.idx+3:], is_high=False)
                let peak_bi_idx = find_peak_bi::<T>(ctx, start_idx, elements.len() - 1, false)?;

                // Python: if peak_bi and peak_bi.idx - last_seg_end_bi.idx >= 3
                if let Some(peak_idx) = peak_bi_idx {
                    let peak_bi = &elements[peak_idx];
                    if (peak_bi.idx() as usize) - (last_seg_end_bi.idx() as usize) >= 3 {
                        // Python: self.add_new_seg(bi_lst, peak_bi.idx, is_sure=False, seg_dir=BI_DIR.DOWN, reason="collectleft_find_low")
                        self.add_new_seg(
                            ctx,
                            peak_idx,
                            false,
                            Some(Direction::Down),
                            true,
                            SegReason::CollectLeftFindLow,
                        )?;
                        find_new_seg = true;
                    }
                }
            }
        }

        let segs = T::get_seg_list(ctx);
        if segs.is_empty() {
            return Ok(());
        }
        let last_seg = &segs[segs.len() - 1];
        let new_last_seg_end_bi_idx = last_seg.end_element_id;

        if !find_new_seg {
            self.collect_left_as_seg(ctx)?;
        } else {
            self.collect_left_seg_peak_method(ctx, new_last_seg_end_bi_idx)?;
        }

        Ok(())
    }

    /// 收集线段
    /// pychan/Seg/SegListComm.py: def collect_segs(self, bi_lst)
    pub fn collect_segs(&mut self, ctx: &mut AnalysisContext) -> Result<()> {
        let elements = T::get_element_list(ctx);
        let segs = T::get_seg_list(ctx);

        // 获取最后一个元素
        let last_bi_idx = elements.len() - 1;
        let last_bi = &elements[last_bi_idx];

        // 获取最后一个线段的结束元素
        let last_seg_idx = segs.len() - 1;
        let last_seg = &segs[last_seg_idx];
        let last_seg_end_bi_idx = last_seg.end_element_id;
        let last_seg_end_bi = &elements[last_seg_end_bi_idx];

        // Python: if last_bi.idx-last_seg_end_bi.idx < 3
        if (last_bi.idx() as usize) - (last_seg_end_bi.idx() as usize) < 3 {
            return Ok(());
        }

        // Python: if last_seg_end_bi.is_down() and last_bi.get_end_val() <= last_seg_end_bi.get_end_val()
        if last_seg_end_bi.is_down() && last_bi.get_end_val(ctx) <= last_seg_end_bi.get_end_val(ctx)
        {
            // 获取last_seg_end_bi.idx+3及之后的元素，查找高点
            let start_idx = (last_seg_end_bi.idx() as usize) + 3;

            // Python: if peak_bi := FindPeakBi(bi_lst[last_seg_end_bi.idx+3:], is_high=True)
            let peak_bi_idx = find_peak_bi::<T>(ctx, start_idx, elements.len() - 1, true)?;

            if let Some(peak_idx) = peak_bi_idx {
                // Python: self.add_new_seg(bi_lst, peak_bi.idx, is_sure=False, seg_dir=BI_DIR.UP, reason="collectleft_find_high_force")
                self.add_new_seg(
                    ctx,
                    peak_idx,
                    false,
                    Some(Direction::Up),
                    true,
                    SegReason::CollectLeftFindHighForce,
                )?;

                // Python: self.collect_left_seg(bi_lst)
                self.collect_left_seg(ctx)?;
            }
        }
        // Python: elif last_seg_end_bi.is_up() and last_bi.get_end_val() >= last_seg_end_bi.get_end_val()
        else if last_seg_end_bi.is_up()
            && last_bi.get_end_val(ctx) >= last_seg_end_bi.get_end_val(ctx)
        {
            // 获取last_seg_end_bi.idx+3及之后的元素，查找低点
            let start_idx = (last_seg_end_bi.idx() as usize) + 3;

            // Python: if peak_bi := FindPeakBi(bi_lst[last_seg_end_bi.idx+3:], is_high=False)
            let peak_bi_idx = find_peak_bi::<T>(ctx, start_idx, elements.len() - 1, false)?;

            if let Some(peak_idx) = peak_bi_idx {
                // Python: self.add_new_seg(bi_lst, peak_bi.idx, is_sure=False, seg_dir=BI_DIR.DOWN, reason="collectleft_find_low_force")
                self.add_new_seg(
                    ctx,
                    peak_idx,
                    false,
                    Some(Direction::Down),
                    true,
                    SegReason::CollectLeftFindLowForce,
                )?;

                // Python: self.collect_left_seg(bi_lst)
                self.collect_left_seg(ctx)?;
            }
        }
        // Python: elif self.config.left_method == LEFT_SEG_METHOD.ALL
        else if self.config.left_seg_method == LeftSegMethod::All {
            // Python: self.collect_left_as_seg(bi_lst)
            self.collect_left_as_seg(ctx)?;
        }
        // Python: elif self.config.left_method == LEFT_SEG_METHOD.PEAK
        else if self.config.left_seg_method == LeftSegMethod::Peak {
            // Python: self.collect_left_seg_peak_method(last_seg_end_bi, bi_lst)
            self.collect_left_seg_peak_method(ctx, last_seg_end_bi_idx)?;
        } else {
            // Python: raise CChanException(f"unknown seg left_method = {self.config.left_method}", ErrCode.PARA_ERROR)
            return Err(crate::common::ChanError::Common(
                ErrCode::ParaError,
                format!("未知的线段左侧处理方法: {:?}", self.config.left_seg_method),
            ));
        }

        Ok(())
    }

    /// 收集左侧线段
    /// pychan/Seg/SegListComm.py: def collect_left_seg(self, bi_lst: CBiList)
    pub fn collect_left_seg(&mut self, ctx: &mut AnalysisContext) -> Result<()> {
        // Python: if len(self) == 0
        let segs = T::get_seg_list(ctx);
        if segs.is_empty() {
            // Python: self.collect_first_seg(bi_lst)
            self.collect_first_seg(ctx)?;
        } else {
            // Python: self.collect_segs(bi_lst)
            self.collect_segs(ctx)?;
        }

        Ok(())
    }

    /// 将剩余部分收集为线段
    /// pychan/Seg/SegListComm.py: def collect_left_as_seg(self, bi_lst: CBiList)
    pub fn collect_left_as_seg(&mut self, ctx: &mut AnalysisContext) -> Result<()> {
        let elements = T::get_element_list(ctx);

        // 获取最后一个元素
        let last_bi_idx = elements.len() - 1;
        let last_bi = &elements[last_bi_idx];

        // 获取最后一个线段的结束元素
        let segs = T::get_seg_list(ctx);
        if segs.is_empty() {
            return Ok(());
        }

        let last_seg_idx = segs.len() - 1;
        let last_seg = &segs[last_seg_idx];
        let last_seg_end_bi_idx = last_seg.end_element_id;
        let last_seg_end_bi = &elements[last_seg_end_bi_idx];

        // Python: if last_seg_end_bi.idx+1 >= len(bi_lst)
        if (last_seg_end_bi.idx() as usize) + 1 >= elements.len() {
            return Ok(());
        }

        // Python: if last_seg_end_bi.dir == last_bi.dir
        if last_seg_end_bi.dir() == last_bi.dir() {
            // Python: self.add_new_seg(bi_lst, last_bi.idx-1, is_sure=False, reason="collect_left_1")
            let target_idx = last_bi_idx.saturating_sub(1);
            self.add_new_seg(ctx, target_idx, false, None, true, SegReason::CollectLeft1)?;
        } else {
            // Python: self.add_new_seg(bi_lst, last_bi.idx, is_sure=False, reason="collect_left_0")
            self.add_new_seg(ctx, last_bi_idx, false, None, true, SegReason::CollectLeft0)?;
        }

        Ok(())
    }

    /// 尝试添加新线段，可能会分割第一个线段
    /// pychan/Seg/SegListComm.py: def try_add_new_seg(self, bi_lst, end_bi_idx: int, is_sure=True, seg_dir=None, split_first_seg=True, reason="normal")
    pub fn try_add_new_seg(
        &mut self,
        ctx: &mut AnalysisContext,
        end_bi_idx: usize,
        is_sure: bool,
        seg_dir: Option<Direction>,
        split_first_seg: bool,
        reason: SegReason,
    ) -> Result<()> {
        let elements = T::get_element_list(ctx);
        let segs = T::get_seg_list(ctx);

        // Python: if len(self) == 0 and split_first_seg and end_bi_idx >= 3
        if segs.is_empty() && split_first_seg && end_bi_idx >= 3 {
            // 在end_bi_idx-3到0之间查找峰值
            let end_bi = &elements[end_bi_idx];
            // 修正: Python代码中直接传递bi_lst[end_bi_idx].is_down()作为is_high参数
            // Python: FindPeakBi(bi_lst[end_bi_idx-3::-1], bi_lst[end_bi_idx].is_down())
            let is_high = end_bi.is_down();

            let range_end = end_bi_idx.saturating_sub(3);
            // 修正：移除了 if range_end > 0 条件块
            // Python: if peak_bi := FindPeakBi(bi_lst[end_bi_idx-3::-1], bi_lst[end_bi_idx].is_down())
            let peak_bi_idx = find_peak_bi_reverse::<T>(ctx, 0, range_end, is_high)?;

            if let Some(peak_idx) = peak_bi_idx {
                let peak_bi = &elements[peak_idx];

                // Python: if (peak_bi.is_down() and (peak_bi._low() < bi_lst[0]._low() or peak_bi.idx == 0)) or (peak_bi.is_up() and (peak_bi._high() > bi_lst[0]._high() or peak_bi.idx == 0))
                let first_bi = &elements[0];
                if (peak_bi.is_down() && (peak_bi.low(ctx) < first_bi.low(ctx) || peak_idx == 0))
                    || (peak_bi.is_up()
                        && (peak_bi.high(ctx) > first_bi.high(ctx) || peak_idx == 0))
                {
                    // Python: self.add_new_seg(bi_lst, peak_bi.idx, is_sure=False, seg_dir=peak_bi.dir, reason="split_first_1st")
                    self.add_new_seg(
                        ctx,
                        peak_idx,
                        false,
                        Some(peak_bi.dir()),
                        true,
                        SegReason::SplitFirst1st,
                    )?;

                    // Python: self.add_new_seg(bi_lst, end_bi_idx, is_sure=False, reason="split_first_2nd")
                    self.add_new_seg(ctx, end_bi_idx, false, None, true, SegReason::SplitFirst2nd)?;

                    return Ok(());
                }
            }
        }

        // pychan/Seg/SegListComm.py: bi1_idx = 0 if len(self) == 0 else self[-1].end_bi.idx+1
        let bi1_idx = if segs.is_empty() {
            0
        } else {
            let last_seg_idx = segs.len() - 1;
            let last_seg = &segs[last_seg_idx];
            let last_seg_end_bi_idx = last_seg.end_element_id;
            let last_seg_end_bi = &elements[last_seg_end_bi_idx];
            (last_seg_end_bi.idx() as usize) + 1
        };

        // Python: bi1 = bi_lst[bi1_idx]
        // Python: bi2 = bi_lst[end_bi_idx]
        let _bi1 = &elements[bi1_idx];
        let bi2 = &elements[end_bi_idx];

        // 创建新的线段
        // Python: self.lst.append(CSeg(len(self.lst), bi1, bi2, is_sure=is_sure, seg_dir=seg_dir, reason=reason))
        let seg_idx = T::get_seg_list(ctx).len();

        let dir = match seg_dir {
            Some(d) => d,
            None => bi2.dir(),
        };

        // 添加新线段：直接使用正式枚举原因，避免热路径重复做字符串到枚举的转换。
        let seg = CSeg::<T>::new(
            ctx,
            seg_idx,    // id
            bi1_idx,    // start_element_id
            end_bi_idx, // end_element_id
            is_sure,    // is_sure
            Some(dir),
            reason,
        )?;

        // 添加到列表中
        T::get_seg_list_mut(ctx).push(seg);

        // Python: if len(self.lst) >= 2:
        //             self.lst[-2].next = self.lst[-1]
        //             self.lst[-1].pre = self.lst[-2]
        // Rust: 记录 next_idx 以对齐 Python 的 next 指针行为
        let segs_mut = T::get_seg_list_mut(ctx);
        let len = segs_mut.len();
        if len >= 2 {
            if let Some(prev) = segs_mut.get_mut(len - 2) {
                prev.set_next_idx(Some(seg_idx));
            }
        }

        // 更新双向链表 - 不需要
        // 注意: Rust版本不使用前后链接

        // Python: self.lst[-1].update_bi_list(bi_lst, bi1_idx, end_bi_idx)
        // 更新元素列表
        let seg_count = T::get_seg_list(ctx).len();
        let last_seg_idx = seg_count - 1;

        // 直接在正式线段对象里构建 element_list，避免先 collect 再 clone 一份临时 Vec。
        let seg_id = {
            let segs_mut = T::get_seg_list_mut(ctx);
            let seg = &mut segs_mut[last_seg_idx];
            seg.element_list.clear();
            seg.element_list
                .reserve(end_bi_idx.saturating_sub(bi1_idx) + 1);
            seg.element_list.extend(bi1_idx..=end_bi_idx);
            seg.id
        };

        if end_bi_idx + 1 >= bi1_idx + 3 {
            let members: Vec<usize> = (bi1_idx..=end_bi_idx).collect();
            let support = crate::CTrendLine::new::<T>(&members, crate::common::TrendLineSide::Inside, ctx);
            let resistance = crate::CTrendLine::new::<T>(&members, crate::common::TrendLineSide::Outside, ctx);
            let seg = &mut T::get_seg_list_mut(ctx)[last_seg_idx];
            seg.support_trend_line = Some(support);
            seg.resistance_trend_line = Some(resistance);
        }

        // 一次性借用元素列表并批量写回 parent_seg_idx，避免循环中重复获取可变借用。
        let elements = T::get_element_list_mut(ctx);
        let upper = end_bi_idx.min(elements.len().saturating_sub(1));
        for element in elements.iter_mut().take(upper + 1).skip(bi1_idx) {
            element.set_parent_seg_idx(Some(seg_id));
        }

        Ok(())
    }

    /// 添加新线段，处理可能的异常
    /// pychan/Seg/SegListComm.py: def add_new_seg(self, bi_lst: CBiList, end_bi_idx: int, is_sure=True, seg_dir=None, split_first_seg=True, reason="normal")
    pub fn add_new_seg(
        &mut self,
        ctx: &mut AnalysisContext,
        end_bi_idx: usize,
        is_sure: bool,
        seg_dir: Option<Direction>,
        split_first_seg: bool,
        reason: SegReason,
    ) -> Result<bool> {
        // Python: try:
        //             self.try_add_new_seg(bi_lst, end_bi_idx, is_sure, seg_dir, split_first_seg, reason)
        let result =
            self.try_add_new_seg(ctx, end_bi_idx, is_sure, seg_dir, split_first_seg, reason);
        let segs = T::get_seg_list(ctx);
        match result {
            // Python: except CChanException as e:
            //             if e.errcode == ErrCode.SEG_END_VALUE_ERR and len(self.lst) == 0:
            //                 return False
            //             raise e
            Err(crate::common::ChanError::Seg(ErrCode::SegEndValueErr, _)) if segs.is_empty() => {
                Ok(false)
            }
            // Python: except Exception as e:
            //             raise e
            Err(e) => Err(e),
            Ok(_) => {
                // Python: return True
                Ok(true)
            }
        }
    }

    /// 更新线段列表
    /// pychan/Seg/SegListComm.py: @abc.abstractmethod def update(self, bi_lst: CBiList)
    pub fn update(&mut self, _ctx: &mut AnalysisContext) -> Result<()> {
        // 抽象方法，由子类实现
        Ok(())
    }

    /// 检查是否存在确定线段
    /// pychan/Seg/SegListComm.py: def exist_sure_seg(self)
    pub fn exist_sure_seg(&self, ctx: &AnalysisContext) -> bool {
        // Python: return any(seg.is_sure for seg in self.lst)
        let segs = T::get_seg_list(ctx);

        segs.iter().any(|seg| seg.is_sure)
    }
}
/// 核心查找峰值元素的逻辑
/// 对齐Python的FindPeakBi函数逻辑
fn find_peak_bi_core<T>(
    ctx: &AnalysisContext,
    elements: &[T],
    start_idx: usize,
    end_idx: usize,
    is_high: bool,
    is_reverse: bool,
) -> Result<Option<usize>>
where
    T: Element,
{
    let mut peak_val = if is_high {
        f64::NEG_INFINITY
    } else {
        f64::INFINITY
    };
    let mut peak_bi_idx: Option<usize> = None;

    // 正向或反向遍历范围内的元素
    if !is_reverse {
        // 正向遍历
        for i in start_idx..=end_idx {
            if i >= elements.len() {
                break;
            }
            let bi = &elements[i];
            let end_val = bi.get_end_val(ctx);

            if (is_high && end_val >= peak_val && bi.is_up())
                || (!is_high && end_val <= peak_val && bi.is_down())
            {
                // 检查当前元素前两个元素
                if i >= 2 {
                    let pre_pre_element = &elements[i - 2];

                    if (is_high && pre_pre_element.get_end_val(ctx) > end_val)
                        || (!is_high && pre_pre_element.get_end_val(ctx) < end_val)
                    {
                        continue; // 跳过这个bi，因为它不是一个"纯粹"的峰值
                    }
                }

                // 更新峰值
                peak_val = end_val;
                peak_bi_idx = Some(i);
            }
        }
    } else {
        // 反向遍历
        for i in (start_idx..=end_idx).rev() {
            let bi = &elements[i];
            let end_val = bi.get_end_val(ctx);

            if (is_high && end_val >= peak_val && bi.is_up())
                || (!is_high && end_val <= peak_val && bi.is_down())
            {
                // 修正：反向遍历时，"前两个"元素应该是索引更小的元素
                // 对应Python的bi.pre.pre逻辑
                if i >= 2 {
                    let pre_pre_element = &elements[i - 2];

                    if (is_high && pre_pre_element.get_end_val(ctx) > end_val)
                        || (!is_high && pre_pre_element.get_end_val(ctx) < end_val)
                    {
                        continue; // 跳过这个bi，因为它不是一个"纯粹"的峰值
                    }
                }

                // 更新峰值
                peak_val = end_val;
                peak_bi_idx = Some(i);
            }
        }
    }

    Ok(peak_bi_idx)
}

/// 查找峰值笔，对齐Python的FindPeakBi函数
/// pychan/Seg/SegListComm.py: def FindPeakBi(bi_lst: Union[CBiList, List[CBi]], is_high)
pub fn find_peak_bi<T>(
    ctx: &AnalysisContext,
    start_idx: usize,
    end_idx: usize,
    is_high: bool,
) -> Result<Option<usize>>
where
    T: Element + ElementProvider,
{
    let elements = T::get_element_list(ctx);
    find_peak_bi_core::<T>(ctx, elements, start_idx, end_idx, is_high, false)
}

/// 反向查找峰值笔
pub fn find_peak_bi_reverse<T>(
    ctx: &AnalysisContext,
    start_idx: usize,
    end_idx: usize,
    is_high: bool,
) -> Result<Option<usize>>
where
    T: Element + ElementProvider,
{
    let elements = T::get_element_list(ctx);
    find_peak_bi_core::<T>(ctx, elements, start_idx, end_idx, is_high, true)
}
