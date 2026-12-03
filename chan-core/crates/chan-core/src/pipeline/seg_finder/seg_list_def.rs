// 通用分段列表定义与公共操作
use super::CSegListComm;
use crate::CSegConfig;
use crate::SegReason;
use crate::common::{Result, SegType};
use crate::structs::{AnalysisContext, Element, ElementProvider, SegProvider};

/// 默认线段算法实现
/// 对应Python的CSegListDef类
pub struct CSegListDef<T>
where
    T: Element + ElementProvider + SegProvider,
{
    pub seg_list_comm: CSegListComm<T>,
    pub sure_seg_update_end: bool,
}

impl<T> CSegListDef<T>
where
    T: Element + ElementProvider + SegProvider,
{
    /// 创建新的默认线段列表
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

    /// 更新最后线段的结束位置
    /// Python: def update_last_end(self, bi_lst, new_endbi_idx: int)
    fn update_last_end(&mut self, ctx: &mut AnalysisContext, new_endbi_idx: usize) -> Result<()> {
        let last_endbi_idx = {
            let segs = T::get_seg_list(ctx);
            if segs.is_empty() {
                return Ok(());
            }
            segs.last().unwrap().end_element_id
        };

        debug_assert!(new_endbi_idx >= last_endbi_idx + 2);

        // 更新线段的结束元素
        {
            let segs = T::get_seg_list_mut(ctx);
            if let Some(last_seg) = segs.last_mut() {
                last_seg.end_element_id = new_endbi_idx;
                // 更新元素列表
                let element_indices: Vec<usize> =
                    (last_seg.start_element_id..=new_endbi_idx).collect();
                last_seg.element_list = element_indices.clone();

                // 设置元素的parent_seg_idx
                let seg_id = last_seg.id;
                for &element_idx in &element_indices {
                    let elements = T::get_element_list_mut(ctx);
                    if element_idx < elements.len() {
                        elements[element_idx].set_parent_seg_idx(Some(seg_id));
                    }
                }
            }
        }

        Ok(())
    }

    /// 计算确定的笔线段
    /// Python: def cal_bi_sure(self, bi_lst)
    fn cal_bi_sure(&mut self, ctx: &mut AnalysisContext) -> Result<()> {
        let mut peak_bi: Option<usize> = None;
        let bi_len = T::get_element_list(ctx).len();

        if bi_len == 0 {
            return Ok(());
        }

        for idx in 0..bi_len {
            if idx < 2 {
                continue;
            }

            // 获取当前元素信息
            let (bi_is_up, bi_is_down, bi_dir, bi_high, bi_low, bi_idx) = {
                let elements = T::get_element_list(ctx);
                let bi = &elements[idx];
                (
                    bi.is_up(),
                    bi.is_down(),
                    bi.dir(),
                    bi.high(ctx),
                    bi.low(ctx),
                    bi.idx(),
                )
            };

            // Python: if peak_bi and ((bi.is_up() and peak_bi.is_up() and bi._high() >= peak_bi._high()) or (bi.is_down() and peak_bi.is_down() and bi._low() <= peak_bi._low()))
            if let Some(peak_idx) = peak_bi {
                let (peak_is_up, peak_is_down, peak_high, peak_low) = {
                    let elements = T::get_element_list(ctx);
                    let peak_element = &elements[peak_idx];
                    (
                        peak_element.is_up(),
                        peak_element.is_down(),
                        peak_element.high(ctx),
                        peak_element.low(ctx),
                    )
                };

                let should_update_peak = (bi_is_up && peak_is_up && bi_high >= peak_high)
                    || (bi_is_down && peak_is_down && bi_low <= peak_low);

                if should_update_peak {
                    peak_bi = Some(idx);
                    continue;
                }
            }

            // Python: if self.sure_seg_update_end and len(self) and bi.dir == self[-1].dir and ((bi.is_up() and bi._high() >= self[-1].end_bi._high()) or (bi.is_down() and bi._low() <= self[-1].end_bi._low()))
            if self.sure_seg_update_end {
                let should_update_end = {
                    let segs = T::get_seg_list(ctx);
                    if !segs.is_empty() {
                        let last_seg = segs.last().unwrap();
                        let (last_end_bi_high, last_end_bi_low) = {
                            let elements = T::get_element_list(ctx);
                            let last_end_bi = &elements[last_seg.end_element_id];
                            (last_end_bi.high(ctx), last_end_bi.low(ctx))
                        };

                        bi_dir == last_seg.dir
                            && ((bi_is_up && bi_high >= last_end_bi_high)
                                || (bi_is_down && bi_low <= last_end_bi_low))
                    } else {
                        false
                    }
                };

                if should_update_end {
                    self.update_last_end(ctx, idx)?;
                    peak_bi = None;
                    continue;
                }
            }

            // 获取前一个元素信息
            let (pre_bi_high, pre_bi_low) = {
                let elements = T::get_element_list(ctx);
                let pre_bi = &elements[idx - 2];
                (pre_bi.high(ctx), pre_bi.low(ctx))
            };

            // Python: if (bi.is_up() and is_up_seg(bi, pre_bi)) or (bi.is_down() and is_down_seg(bi, pre_bi))
            let is_seg_condition =
                (bi_is_up && bi_high > pre_bi_high) || (bi_is_down && bi_low < pre_bi_low);

            if is_seg_condition {
                if peak_bi.is_none() {
                    let segs = T::get_seg_list(ctx);
                    if segs.is_empty() || bi_dir != segs.last().unwrap().dir {
                        peak_bi = Some(idx);
                        continue;
                    }
                } else if let Some(peak_idx) = peak_bi {
                    let peak_dir = {
                        let elements = T::get_element_list(ctx);
                        elements[peak_idx].dir()
                    };

                    if peak_dir != bi_dir {
                        let peak_bi_idx = {
                            let elements = T::get_element_list(ctx);
                            elements[peak_idx].idx()
                        };

                        if bi_idx - peak_bi_idx <= 2 {
                            continue;
                        }
                        self.seg_list_comm.add_new_seg(
                            ctx,
                            peak_idx,
                            true,
                            None,
                            true,
                            SegReason::Normal,
                        )?;
                        peak_bi = Some(idx);
                        continue;
                    }
                }
            }
        }

        // Python: if peak_bi is not None: self.add_new_seg(bi_lst, peak_bi.idx, is_sure=False)
        if let Some(peak_idx) = peak_bi {
            self.seg_list_comm
                .add_new_seg(ctx, peak_idx, false, None, true, SegReason::Normal)?;
        }

        Ok(())
    }
}
