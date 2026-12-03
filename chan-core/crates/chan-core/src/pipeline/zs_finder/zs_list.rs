// 中枢列表维护与更新逻辑（严格对齐 Python ZS/ZSList.py）
use crate::common::{ChanError, Direction, ErrCode, Result};
use crate::{
    AnalysisContext, CBi, CSeg, CZS, Element, ElementEndpointSnapshot, ElementProvider,
    SegProvider, ZSConfig, ZSProvider, ZsSnapshot,
    config::{ZSAlgo, ZSCombineMode},
    domain::structs::zs::has_overlap,
};
use serde::{Deserialize, Serialize};
use std::marker::PhantomData;

/// 中枢运行期元素能力：只在本文件内表达尾部 `next` 对象引用语义。
pub(crate) trait ZsRuntimeElement: Element + ElementProvider {
    /// 读取仍被当前元素 `next_idx` 指向、但已脱离活跃列表的后继端点事实。
    fn detached_next_endpoint_snapshot(&self, _next_idx: usize) -> Option<ElementEndpointSnapshot> {
        None
    }
}

impl ZsRuntimeElement for CBi {
    /// 笔在 `update_peak()` 删除尾笔时会保留后继端点事实。
    fn detached_next_endpoint_snapshot(&self, next_idx: usize) -> Option<ElementEndpointSnapshot> {
        CBi::detached_next_endpoint_snapshot(self, next_idx)
    }
}

impl<T> ZsRuntimeElement for CSeg<T>
where
    T: Element + ElementProvider,
    CSeg<T>: ElementProvider,
{
}

/// 中枢列表，对应 Python 的 CZSList
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZSList<T: Element + ElementProvider + SegProvider + ZSProvider> {
    pub config: ZSConfig,
    pub free_item_lst: Vec<usize>,
    pub last_sure_pos: isize,
    pub last_seg_idx: usize,
    #[serde(skip)]
    _marker: PhantomData<T>,
}

// `ZsRuntimeElement` 只服务本文件内部尾部 next 语义，不进入公开 Element API。
#[allow(private_bounds)]
impl<T: Element + ElementProvider + SegProvider + ZSProvider + ZsRuntimeElement> ZSList<T> {
    pub fn new(config: Option<ZSConfig>) -> Self {
        Self {
            config: config.unwrap_or_default(),
            free_item_lst: Vec::new(),
            last_sure_pos: -1,
            last_seg_idx: 0,
            _marker: PhantomData,
        }
    }

    fn tail_start_index(&self, ctx: &AnalysisContext) -> usize {
        if self.last_sure_pos < 0 {
            return 0;
        }
        let zs_list = T::get_zs_list(ctx);
        // 以 end_element_id 判定“可变尾部”，防止 begin 落在 last_sure_pos 之前但 end 仍可能延展的中枢被遗漏
        zs_list
            .iter()
            .position(|zs| zs.end_element_id as isize > self.last_sure_pos)
            .unwrap_or(zs_list.len())
    }

    pub fn take_snapshot(&self, ctx: &AnalysisContext) -> ZsSnapshot<T> {
        let mut snapshot = ZsSnapshot {
            confirmed_len: 0,
            immutable_len: 0,
            tail: Vec::new(),
            free_item_lst: Vec::new(),
            last_sure_pos: -1,
            last_seg_idx: 0,
        };
        self.take_snapshot_into(ctx, &mut snapshot);
        snapshot
    }

    /// 原地刷新中枢快照，复用尾部与 free list 缓冲。
    pub fn take_snapshot_into(&self, ctx: &AnalysisContext, snapshot: &mut ZsSnapshot<T>) {
        let zs_list = T::get_zs_list(ctx);
        let immutable_len = self.tail_start_index(ctx);

        snapshot.confirmed_len = immutable_len;
        snapshot.immutable_len = immutable_len;
        snapshot.tail.clear();
        snapshot.tail.extend_from_slice(&zs_list[immutable_len..]);
        snapshot.free_item_lst.clone_from(&self.free_item_lst);
        snapshot.last_sure_pos = self.last_sure_pos;
        snapshot.last_seg_idx = self.last_seg_idx;
    }

    pub fn restore_snapshot(&mut self, ctx: &mut AnalysisContext, snapshot: &ZsSnapshot<T>) {
        let zs_list = T::get_zs_list_mut(ctx);
        let immutable_len = snapshot.immutable_len.min(zs_list.len());
        zs_list.truncate(immutable_len);
        // 中枢尾部恢复是批量克隆追加，预留容量可以避免恢复阶段的重复扩容。
        zs_list.reserve(snapshot.tail.len());
        zs_list.extend(snapshot.tail.iter().cloned());

        self.free_item_lst.clone_from(&snapshot.free_item_lst);
        self.last_sure_pos = snapshot.last_sure_pos;
        self.last_seg_idx = snapshot.last_seg_idx;
    }

    /// 更新最后确定段的位置，对齐 Python update_last_pos
    pub fn update_last_pos(&mut self, ctx: &AnalysisContext) -> Result<()> {
        self.last_sure_pos = -1;
        self.last_seg_idx = 0;

        if T::get_seg_list(ctx).is_empty() {
            return Ok(());
        }

        let mut seg_idx = T::get_seg_list(ctx).len() - 1;
        loop {
            let seg = &T::get_seg_list(ctx)[seg_idx];
            if seg.is_sure {
                self.last_sure_pos = seg.start_element_id as isize;
                self.last_seg_idx = seg_idx;
                break;
            }
            if seg_idx == 0 {
                break;
            }
            seg_idx -= 1;
        }
        Ok(())
    }

    /// seg_need_cal: 起始笔 idx >= last_sure_pos
    pub fn seg_need_cal(&self, ctx: &AnalysisContext, seg_idx: usize) -> Result<bool> {
        if self.last_sure_pos < 0 {
            return Ok(true);
        }
        let seg = &T::get_seg_list(ctx)[seg_idx];
        Ok(seg.start_element_id as isize >= self.last_sure_pos)
    }

    pub fn clear_free_lst(&mut self) {
        self.free_item_lst.clear();
    }

    pub fn add_to_free_lst(
        &mut self,
        ctx: &mut AnalysisContext,
        element_idx: usize,
        is_sure: bool,
        zs_algo: ZSAlgo,
    ) -> Result<()> {
        if !self.free_item_lst.is_empty() && self.free_item_lst.last() == Some(&element_idx) {
            self.free_item_lst.pop();
        }
        self.free_item_lst.push(element_idx);

        if let Some(zs) = self.try_construct_zs(ctx, &self.free_item_lst, is_sure, zs_algo)? {
            if zs.begin_element_id > 0 {
                T::get_zs_list_mut(ctx).push(zs);
                self.clear_free_lst();
                self.try_combine(ctx)?;
            }
        }
        Ok(())
    }

    pub fn try_add_to_end(
        &mut self,
        ctx: &mut AnalysisContext,
        element_idx: usize,
    ) -> Result<bool> {
        let zs_count = T::get_zs_list(ctx).len();
        if zs_count == 0 {
            return Ok(false);
        }
        // 先收集必要数据，避免同时持有两个可变借用
        let element_list = T::get_element_list(ctx);
        let element = &element_list[element_idx];
        let element_low = element.low(ctx);
        let element_high = element.high(ctx);
        let element_end_klu = element.get_end_klu(ctx)?;
        let element_end_klu_id = element_end_klu.idx;

        let last_snapshot = T::get_zs_list(ctx);
        let last_zs = last_snapshot.last().unwrap();
        let is_one_bi = last_zs.is_one_bi_zs(ctx);
        let (begin_low, begin_high) = if is_one_bi {
            let begin_element = &element_list[last_zs.begin_element_id];
            (Some(begin_element.low(ctx)), Some(begin_element.high(ctx)))
        } else {
            (None, None)
        };

        let added = {
            let zs_list = T::get_zs_list_mut(ctx);
            let last_mut = zs_list.last_mut().unwrap();
            last_mut.try_add_to_end_with_data(
                element_low,
                element_high,
                element_end_klu_id,
                element_idx,
                begin_low,
                begin_high,
            )
        };
        Ok(added)
    }

    pub fn update(
        &mut self,
        ctx: &mut AnalysisContext,
        element_idx: usize,
        is_sure: bool,
    ) -> Result<()> {
        if self.free_item_lst.is_empty() && self.try_add_to_end(ctx, element_idx)? {
            self.try_combine(ctx)?;
            return Ok(());
        }
        self.add_to_free_lst(ctx, element_idx, is_sure, ZSAlgo::Normal)
    }

    pub fn add_zs_from_iter<I>(
        &mut self,
        ctx: &mut AnalysisContext,
        elements: I,
        seg_dir: Direction,
        seg_is_sure: bool,
    ) -> Result<()>
    where
        I: IntoIterator<Item = usize>,
    {
        let mut deal_bi_cnt = 0;
        for element_idx in elements {
            let element_dir = T::get_element_list(ctx)[element_idx].dir();
            if element_dir == seg_dir {
                continue;
            }
            if deal_bi_cnt < 1 {
                self.add_to_free_lst(ctx, element_idx, seg_is_sure, ZSAlgo::Normal)?;
                deal_bi_cnt += 1;
            } else {
                self.update(ctx, element_idx, seg_is_sure)?;
            }
        }
        Ok(())
    }

    pub fn add_zs_from_bi_range(
        &mut self,
        ctx: &mut AnalysisContext,
        seg_bi_lst: &[usize],
        seg_dir: Direction,
        seg_is_sure: bool,
    ) -> Result<()> {
        self.add_zs_from_iter(ctx, seg_bi_lst.iter().copied(), seg_dir, seg_is_sure)
    }

    fn add_zs_from_index_range(
        &mut self,
        ctx: &mut AnalysisContext,
        start_idx: usize,
        end_idx: usize,
        seg_dir: Direction,
        seg_is_sure: bool,
    ) -> Result<()> {
        if start_idx > end_idx {
            return Ok(());
        }
        self.add_zs_from_iter(ctx, start_idx..=end_idx, seg_dir, seg_is_sure)
    }

    fn add_zs_from_suffix(
        &mut self,
        ctx: &mut AnalysisContext,
        start_idx: usize,
        seg_dir: Direction,
        seg_is_sure: bool,
    ) -> Result<()> {
        let element_count = T::get_element_list(ctx).len();
        if start_idx >= element_count {
            return Ok(());
        }
        self.add_zs_from_iter(ctx, start_idx..element_count, seg_dir, seg_is_sure)
    }

    pub fn try_construct_zs(
        &self,
        ctx: &AnalysisContext,
        elements: &[usize],
        is_sure: bool,
        zs_algo: ZSAlgo,
    ) -> Result<Option<CZS<T>>> {
        if elements.is_empty() {
            return Ok(None);
        }

        let processed: Vec<usize> = match zs_algo {
            ZSAlgo::Normal => {
                if !self.config.one_bi_zs {
                    if elements.len() == 1 {
                        return Ok(None);
                    }
                    elements[elements.len().saturating_sub(2)..].to_vec()
                } else {
                    elements.to_vec()
                }
            }
            ZSAlgo::OverSeg => {
                if elements.len() < 3 {
                    return Ok(None);
                }
                let last_three = elements[elements.len().saturating_sub(3)..].to_vec();
                let elements_ref = T::get_element_list(ctx);
                let first = &elements_ref[last_three[0]];
                if let Some(parent_seg_idx) = first.get_parent_seg_idx() {
                    if parent_seg_idx < T::get_seg_list(ctx).len()
                        && first.dir() == T::get_seg_list(ctx)[parent_seg_idx].dir
                    {
                        return Ok(None);
                    }
                }
                last_three
            }
            ZSAlgo::Auto => elements.to_vec(), // auto 分支在外层处理，这里保持兜底
        };

        if processed.is_empty() {
            return Ok(None);
        }

        let element_list = T::get_element_list(ctx);
        let mut min_high = f64::INFINITY;
        let mut max_low = f64::NEG_INFINITY;
        for &idx in &processed {
            let e = &element_list[idx];
            let high = e.high(ctx);
            let low = e.low(ctx);
            if high < min_high {
                min_high = high;
            }
            if low > max_low {
                max_low = low;
            }
        }

        if min_high > max_low {
            Ok(Some(CZS::new(ctx, Some(processed), is_sure)?))
        } else {
            Ok(None)
        }
    }

    /// cal_bi_zs：Python 主入口
    pub fn cal_bi_zs(&mut self, ctx: &mut AnalysisContext) -> Result<()> {
        self.remove_unstable_zs(ctx)?;

        match self.config.zs_algo {
            ZSAlgo::Normal => {
                for seg_idx in self.last_seg_idx..T::get_seg_list(ctx).len() {
                    if !self.seg_need_cal(ctx, seg_idx)? {
                        continue;
                    }
                    self.clear_free_lst();
                    let seg = &T::get_seg_list(ctx)[seg_idx];
                    self.add_zs_from_index_range(
                        ctx,
                        seg.start_element_id,
                        seg.end_element_id,
                        seg.dir,
                        seg.is_sure,
                    )?;
                }
                if !T::get_seg_list(ctx).is_empty() {
                    self.clear_free_lst();
                    let last_seg = T::get_seg_list(ctx).last().unwrap();
                    let rev_dir = if last_seg.dir == Direction::Up {
                        Direction::Down
                    } else {
                        Direction::Up
                    };
                    self.add_zs_from_suffix(ctx, last_seg.end_element_id + 1, rev_dir, false)?;
                }
            }
            ZSAlgo::OverSeg => {
                if self.config.one_bi_zs {
                    return Err(ChanError::Parameter(
                        ErrCode::ParaError,
                        "over_seg模式下one_bi_zs必须为false".to_string(),
                    ));
                }
                self.clear_free_lst();
                let begin_idx = if let Some(last) = T::get_zs_list(ctx).last() {
                    last.end_element_id + 1
                } else {
                    0
                };
                let element_count = T::get_element_list(ctx).len();
                for idx in begin_idx..element_count {
                    self.update_overseg_zs(ctx, idx)?;
                }
            }
            ZSAlgo::Auto => {
                let mut sure_seg_appear = false;
                let exist_sure_seg = T::get_seg_list(ctx).iter().any(|s| s.is_sure);
                for seg_idx in self.last_seg_idx..T::get_seg_list(ctx).len() {
                    let seg = &T::get_seg_list(ctx)[seg_idx];
                    if seg.is_sure {
                        sure_seg_appear = true;
                    }
                    if !self.seg_need_cal(ctx, seg_idx)? {
                        continue;
                    }
                    let use_normal = seg.is_sure || (!sure_seg_appear && exist_sure_seg);
                    if use_normal {
                        let seg_begin = seg.start_element_id;
                        let seg_end = seg.end_element_id;
                        let seg_dir = seg.dir;
                        let seg_is_sure = seg.is_sure;
                        self.clear_free_lst();
                        self.add_zs_from_index_range(
                            ctx,
                            seg_begin,
                            seg_end,
                            seg_dir,
                            seg_is_sure,
                        )?;
                    } else {
                        self.clear_free_lst();
                        let element_count = T::get_element_list(ctx).len();
                        for idx in seg.start_element_id..element_count {
                            self.update_overseg_zs(ctx, idx)?;
                        }
                        break;
                    }
                }
            }
        }

        self.update_last_pos(ctx)?;
        Ok(())
    }

    fn remove_unstable_zs(&mut self, ctx: &mut AnalysisContext) -> Result<()> {
        let zs_list = T::get_zs_list_mut(ctx);
        while let Some(last) = zs_list.last() {
            if (last.begin_element_id as isize) >= self.last_sure_pos {
                zs_list.pop();
            } else {
                break;
            }
        }
        Ok(())
    }

    /// update_overseg_zs：完全按 Python 逻辑
    pub fn update_overseg_zs(
        &mut self,
        ctx: &mut AnalysisContext,
        element_idx: usize,
    ) -> Result<bool> {
        let element_count = T::get_element_list(ctx).len();
        if element_idx >= element_count {
            return Ok(false);
        }

        let free_empty = self.free_item_lst.is_empty();
        let has_zs = !T::get_zs_list(ctx).is_empty();

        if has_zs && free_empty {
            let last_zs_end = T::get_zs_list(ctx).last().unwrap().end_element_id;
            let current_idx = T::get_element_list(ctx)[element_idx].idx();
            let diff_le_1 = current_idx - T::get_element_list(ctx)[last_zs_end].idx() <= 1;

            let current_element = &T::get_element_list(ctx)[element_idx];
            let effective_next_idx = current_element.next_idx();
            if let Some(next_idx) = effective_next_idx {
                let in_range = if T::get_element_list(ctx).get(next_idx).is_some() {
                    let last_zs_ref = T::get_zs_list(ctx).last().unwrap();
                    last_zs_ref.in_range(ctx, next_idx)?
                } else if let Some(next_endpoint) =
                    current_element.detached_next_endpoint_snapshot(next_idx)
                {
                    let last_zs_ref = T::get_zs_list(ctx).last().unwrap();
                    has_overlap(
                        last_zs_ref.low,
                        last_zs_ref.high,
                        next_endpoint.low,
                        next_endpoint.high,
                        false,
                    )
                } else {
                    return Ok(true);
                };
                if diff_le_1 && in_range && self.try_add_to_end(ctx, element_idx)? {
                    return Ok(true);
                }
                // 未并入，继续后续逻辑
            } else {
                // Python: if bi.next is None: return
                return Ok(true);
            }
        }

        if has_zs && free_empty {
            let last_zs_end = T::get_zs_list(ctx).last().unwrap().end_element_id;
            let current_idx = T::get_element_list(ctx)[element_idx].idx();
            let diff_le_1 = current_idx - T::get_element_list(ctx)[last_zs_end].idx() <= 1;
            if diff_le_1
                && T::get_zs_list(ctx)
                    .last()
                    .unwrap()
                    .in_range(ctx, element_idx)?
            {
                return Ok(true);
            }
        }

        let is_sure = T::get_element_list(ctx)[element_idx].is_sure();
        self.add_to_free_lst(ctx, element_idx, is_sure, ZSAlgo::OverSeg)?;
        Ok(true)
    }

    pub fn len(&self, ctx: &AnalysisContext) -> Result<usize> {
        Ok(T::get_zs_list(ctx).len())
    }

    pub fn is_empty(&self, ctx: &AnalysisContext) -> Result<bool> {
        Ok(T::get_zs_list(ctx).is_empty())
    }

    pub fn last<'a>(&self, ctx: &'a AnalysisContext) -> Result<Option<&'a CZS<T>>> {
        Ok(T::get_zs_list(ctx).last())
    }

    pub fn get<'a>(&self, ctx: &'a AnalysisContext, index: usize) -> Result<&'a CZS<T>> {
        T::get_zs_list(ctx).get(index).ok_or_else(|| {
            ChanError::Parameter(ErrCode::ParaError, format!("中枢索引无效: {}", index))
        })
    }

    pub fn try_combine(&mut self, ctx: &mut AnalysisContext) -> Result<()> {
        if !self.config.need_combine {
            return Ok(());
        }
        loop {
            let len = T::get_zs_list(ctx).len();
            if len < 2 {
                break;
            }
            let last_id = len - 1;
            let second_last_id = len - 2;
            let combine_mode = self.config.zs_combine_mode.clone();
            let combined = self.try_combine_two_zs(ctx, second_last_id, last_id, combine_mode)?;
            if !combined {
                break;
            }
            T::get_zs_list_mut(ctx).pop();
        }
        Ok(())
    }

    fn try_combine_two_zs(
        &mut self,
        ctx: &mut AnalysisContext,
        second_last_id: usize,
        last_id: usize,
        combine_mode: ZSCombineMode,
    ) -> Result<bool> {
        let zs_list = T::get_zs_list(ctx);
        let mut second = zs_list[second_last_id].make_copy();
        let last = &zs_list[last_id];
        let element_list = T::get_element_list(ctx);
        // 旧仓库/Python 都按“中枢起始元素所属线段”判断是否允许合并。
        // 这里如果改用 end_element_id，会把跨尾部延展后的中枢误判成不同段，
        // 直接导致 seg-zs 与后续 bsp 统计持续漂移。
        let same_seg_index = element_list
            .get(second.begin_element_id)
            .and_then(|ele| ele.get_seg_idx())
            == element_list
                .get(last.begin_element_id)
                .and_then(|ele| ele.get_seg_idx());
        let combined = second.combine_with_same_seg_index(last, same_seg_index, combine_mode);
        if combined {
            T::get_zs_list_mut(ctx)[second_last_id] = second;
        }
        Ok(combined)
    }
}
