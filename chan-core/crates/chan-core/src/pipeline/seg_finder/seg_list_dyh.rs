// DYH 变体分段实现
use super::CSegListComm;
use crate::CSegConfig;
use crate::SegReason;
use crate::common::{Direction, Result, SegType};
use crate::structs::{AnalysisContext, Element, ElementProvider, SegProvider};

/// 情况1判断函数
/// Python: def situation1(cur_bi, next_bi, pre_bi)
fn situation1<T: Element + ElementProvider>(
    ctx: &AnalysisContext,
    cur_bi: &T,
    next_bi: &T,
    pre_bi: &T,
) -> bool {
    (cur_bi.is_down()
        && cur_bi.low(ctx) > pre_bi.low(ctx)
        && next_bi.high(ctx) < cur_bi.high(ctx)
        && next_bi.low(ctx) < cur_bi.low(ctx))
        || (cur_bi.is_up()
            && cur_bi.high(ctx) < pre_bi.high(ctx)
            && next_bi.low(ctx) > cur_bi.low(ctx)
            && next_bi.high(ctx) > cur_bi.high(ctx))
}

/// 情况2判断函数
/// Python: def situation2(cur_bi, next_bi, pre_bi)
fn situation2<T: Element + ElementProvider>(
    ctx: &AnalysisContext,
    cur_bi: &T,
    next_bi: &T,
    pre_bi: &T,
) -> bool {
    (cur_bi.is_down()
        && cur_bi.low(ctx) < pre_bi.low(ctx)
        && next_bi.high(ctx) < cur_bi.high(ctx)
        && next_bi.low(ctx) < pre_bi.low(ctx))
        || (cur_bi.is_up()
            && cur_bi.high(ctx) > pre_bi.high(ctx)
            && next_bi.low(ctx) > cur_bi.low(ctx)
            && next_bi.high(ctx) > pre_bi.high(ctx))
}

/// DYH线段算法实现
/// 对应Python的CSegListDYH类
pub struct CSegListDYH<T>
where
    T: Element + ElementProvider + SegProvider,
{
    pub seg_list_comm: CSegListComm<T>,
    pub sure_seg_update_end: bool,
}

impl<T> CSegListDYH<T>
where
    T: Element + ElementProvider + SegProvider,
{
    /// 创建新的DYH线段列表
    /// Python: def __init__(self, seg_config=CSegConfig(), lv=SEG_TYPE.BI)
    pub fn new(seg_config: CSegConfig, lv: SegType) -> Self {
        Self {
            seg_list_comm: CSegListComm::new(seg_config, lv),
            sure_seg_update_end: false,
        }
    }

    /// 更新线段列表
    /// Python: def update(self, bi_lst: CBiList)
    pub fn update(&mut self, ctx: &mut AnalysisContext) -> Result<()> {
        self.do_init(ctx);
        self.cal_bi_sure(ctx)?;
        self.try_update_last_seg(ctx)?;
        if self.left_bi_break(ctx) {
            self.cal_bi_unsure(ctx)?;
        }
        self.seg_list_comm.collect_left_seg(ctx)?;
        Ok(())
    }

    /// 初始化，删除末尾不确定的线段
    /// Python: self.do_init()
    fn do_init(&mut self, ctx: &mut AnalysisContext) {
        // 删除末尾不确定的线段
        loop {
            let should_remove = {
                let segs = T::get_seg_list(ctx);
                !segs.is_empty() && !segs.last().unwrap().is_sure
            };

            if !should_remove {
                break;
            }

            // 清除线段中元素的父线段引用
            let element_ids = {
                let segs = T::get_seg_list(ctx);
                segs.last().unwrap().element_list.clone()
            };

            for element_id in &element_ids {
                let elements = T::get_element_list_mut(ctx);
                if *element_id < elements.len() {
                    elements[*element_id].set_seg_idx(None);
                    elements[*element_id].set_parent_seg_idx(None);
                }
            }

            // 删除线段
            let segs = T::get_seg_list_mut(ctx);
            segs.pop();
        }
    }

    /// 计算确定的笔线段
    /// Python: def cal_bi_sure(self, bi_lst)
    fn cal_bi_sure(&mut self, ctx: &mut AnalysisContext) -> Result<()> {
        let bi_len = T::get_element_list(ctx).len();
        let mut next_begin_bi_idx = 0;

        for idx in 0..bi_len {
            if idx + 2 >= bi_len || idx < 2 {
                continue;
            }

            // 获取当前元素信息
            let bi_dir = {
                let elements = T::get_element_list(ctx);
                elements[idx].dir()
            };

            // Python: if len(self) > 0 and bi.dir != self[-1].end_bi.dir
            let should_skip_dir = {
                let segs = T::get_seg_list(ctx);
                if !segs.is_empty() {
                    let last_seg = segs.last().unwrap();
                    let elements = T::get_element_list(ctx);
                    let last_end_bi = &elements[last_seg.end_element_id];
                    bi_dir != last_end_bi.dir()
                } else {
                    false
                }
            };

            if should_skip_dir {
                continue;
            }

            // Python: if bi.is_down() and bi_lst[idx-1]._high() < next_begin_bi._low()
            if idx > 0 {
                let should_skip_range = {
                    let elements = T::get_element_list(ctx);
                    let bi = &elements[idx];
                    let prev_bi = &elements[idx - 1];
                    let next_begin_bi = &elements[next_begin_bi_idx];

                    (bi.is_down() && prev_bi.high(ctx) < next_begin_bi.low(ctx))
                        || (bi.is_up() && prev_bi.low(ctx) > next_begin_bi.high(ctx))
                };

                if should_skip_range {
                    continue;
                }
            }

            // Python: if self.sure_seg_update_end and len(self) and ((bi.is_down() and bi._low() < self[-1].end_bi._low()) or (bi.is_up() and bi._high() > self[-1].end_bi._high()))
            if self.sure_seg_update_end {
                let should_update = {
                    let segs = T::get_seg_list(ctx);
                    if !segs.is_empty() {
                        let last_seg = segs.last().unwrap();
                        let elements = T::get_element_list(ctx);
                        let bi = &elements[idx];
                        let last_end_bi = &elements[last_seg.end_element_id];

                        (bi.is_down() && bi.low(ctx) < last_end_bi.low(ctx))
                            || (bi.is_up() && bi.high(ctx) > last_end_bi.high(ctx))
                    } else {
                        false
                    }
                };

                if should_update {
                    // 更新最后线段的结束位置
                    self.update_seg_end(ctx, idx)?;

                    if idx != bi_len - 1 {
                        next_begin_bi_idx = idx + 1;
                        continue;
                    }
                }
            }

            // Python: if (len(self) == 0 or bi.idx - self[-1].end_bi.idx >= 4) and (situation1(bi, bi_lst[idx + 2], bi_lst[idx - 2]) or situation2(bi, bi_lst[idx + 2], bi_lst[idx - 2]))
            let seg_condition = {
                let segs = T::get_seg_list(ctx);
                let elements = T::get_element_list(ctx);
                let bi = &elements[idx];

                segs.is_empty()
                    || (bi.idx() - elements[segs.last().unwrap().end_element_id].idx() >= 4)
            };

            if seg_condition {
                let should_add_seg = {
                    let elements = T::get_element_list(ctx);
                    let bi = &elements[idx];
                    let next_bi = &elements[idx + 2];
                    let pre_bi = &elements[idx - 2];

                    situation1(ctx, bi, next_bi, pre_bi) || situation2(ctx, bi, next_bi, pre_bi)
                };

                if should_add_seg {
                    self.seg_list_comm.add_new_seg(
                        ctx,
                        idx - 1,
                        true,
                        None,
                        true,
                        SegReason::Normal,
                    )?;
                    next_begin_bi_idx = idx;
                }
            }
        }

        Ok(())
    }

    /// 更新线段结束位置的辅助方法
    fn update_seg_end(&mut self, ctx: &mut AnalysisContext, idx: usize) -> Result<()> {
        let (seg_id, element_indices) = {
            let segs = T::get_seg_list_mut(ctx);
            if let Some(last_seg) = segs.last_mut() {
                last_seg.end_element_id = idx;
                let element_indices: Vec<usize> = (last_seg.start_element_id..=idx).collect();
                last_seg.element_list = element_indices.clone();
                (last_seg.id, element_indices)
            } else {
                return Ok(());
            }
        };

        // 设置元素的parent_seg_idx
        let elements = T::get_element_list_mut(ctx);
        for &element_idx in &element_indices {
            if element_idx < elements.len() {
                elements[element_idx].set_parent_seg_idx(Some(seg_id));
            }
        }

        Ok(())
    }

    /// 计算不确定的笔线段
    /// Python: def cal_bi_unsure(self, bi_lst: CBiList)
    fn cal_bi_unsure(&mut self, ctx: &mut AnalysisContext) -> Result<()> {
        let (last_seg_dir, start_idx) = {
            let segs = T::get_seg_list(ctx);
            if segs.is_empty() {
                return Ok(());
            }

            let elements = T::get_element_list(ctx);
            let last_seg = segs.last().unwrap();
            let last_seg_dir = elements[last_seg.end_element_id].dir();
            let start_idx = last_seg.end_element_id + 3;
            (last_seg_dir, start_idx)
        };

        let mut end_bi_idx: Option<usize> = None;
        let mut peak_value = if last_seg_dir == Direction::Up {
            f64::INFINITY
        } else {
            f64::NEG_INFINITY
        };

        let elements = T::get_element_list(ctx);
        for (idx, bi) in elements.iter().enumerate().skip(start_idx) {
            if bi.dir() == last_seg_dir {
                continue;
            }

            let cur_value = if last_seg_dir == Direction::Up {
                bi.low(ctx)
            } else {
                bi.high(ctx)
            };

            let should_update = (last_seg_dir == Direction::Up && cur_value < peak_value)
                || (last_seg_dir == Direction::Down && cur_value > peak_value);

            if should_update {
                end_bi_idx = Some(idx);
                peak_value = cur_value;
            }
        }

        if let Some(end_idx) = end_bi_idx {
            self.seg_list_comm
                .add_new_seg(ctx, end_idx, false, None, true, SegReason::Normal)?;
        }

        Ok(())
    }

    /// 尝试更新最后线段
    /// Python: def try_update_last_seg(self, bi_lst: CBiList)
    fn try_update_last_seg(&mut self, ctx: &mut AnalysisContext) -> Result<()> {
        let (last_bi_dir, mut peak_value, start_idx) = {
            let segs = T::get_seg_list(ctx);
            if segs.is_empty() {
                return Ok(());
            }

            let elements = T::get_element_list(ctx);
            let last_seg = segs.last().unwrap();
            let last_bi = &elements[last_seg.end_element_id];
            let peak_value = last_bi.get_end_val(ctx);
            let start_idx = last_seg.end_element_id + 1;
            (last_bi.dir(), peak_value, start_idx)
        };

        let mut new_peak_bi_idx: Option<usize> = None;

        let elements = T::get_element_list(ctx);
        for (idx, bi) in elements.iter().enumerate().skip(start_idx) {
            if bi.dir() != last_bi_dir {
                continue;
            }

            let should_update = if bi.is_down() && bi.low(ctx) < peak_value {
                peak_value = bi.low(ctx);
                true
            } else if bi.is_up() && bi.high(ctx) > peak_value {
                peak_value = bi.high(ctx);
                true
            } else {
                false
            };

            if should_update {
                new_peak_bi_idx = Some(idx);
            }
        }

        if let Some(new_peak_idx) = new_peak_bi_idx {
            // 更新最后线段的结束位置和确定性
            let (seg_id, element_indices) = {
                let segs = T::get_seg_list_mut(ctx);
                if let Some(last_seg) = segs.last_mut() {
                    last_seg.end_element_id = new_peak_idx;
                    last_seg.is_sure = false;

                    let element_indices: Vec<usize> =
                        (last_seg.start_element_id..=new_peak_idx).collect();
                    last_seg.element_list = element_indices.clone();
                    (last_seg.id, element_indices)
                } else {
                    return Ok(());
                }
            };

            // 设置元素的parent_seg_idx
            let elements = T::get_element_list_mut(ctx);
            for &element_idx in &element_indices {
                if element_idx < elements.len() {
                    elements[element_idx].set_parent_seg_idx(Some(seg_id));
                }
            }
        }

        Ok(())
    }

    /// 检查左侧笔是否突破
    /// 这是一个简化的实现，具体逻辑需要根据实际需求调整
    fn left_bi_break(&self, ctx: &AnalysisContext) -> bool {
        // 简化实现：总是返回true，表示需要计算不确定线段
        // 实际实现需要根据具体的突破逻辑来判断
        let segs = T::get_seg_list(ctx);
        !segs.is_empty()
    }
}
