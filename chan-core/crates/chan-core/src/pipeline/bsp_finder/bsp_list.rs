// 维护买卖点序列及相关更新逻辑
use std::{array::from_fn, marker::PhantomData};

use crate::domain::structs::{
    BspInfo, BspTypeSet, CBSPoint, Features, INVALID_KLU_IDX, has_overlap,
};
use crate::{
    AnalysisCore, BSPointConfig, BSPointType, CPointConfig, ChanError, Element, ElementProvider,
    ErrCode, SegProvider, ZSProvider,
    common::{trace_debug, trace_flags::trace_bsp_cal_enabled},
};
use crate::{BspEntrySnapshot, BspListSnapshot};
use crate::{CSeg, CZS, Result};

const BSP_TYPE_COUNT: usize = BSPointType::VARIANTS.len();

type SlotId = usize;

#[derive(Debug, Clone)]
struct BspSlot<T: Element + ElementProvider + SegProvider + ZSProvider + std::fmt::Debug> {
    /// 槽位中的买卖点
    point: CBSPoint<T>,
}

impl<T> BspSlot<T>
where
    T: Element + ElementProvider + SegProvider + ZSProvider + std::fmt::Debug,
{
    fn new(point: CBSPoint<T>) -> Self {
        Self { point }
    }

    // 用于 take 后占位，逻辑上不会被读取。
    fn dummy() -> Self {
        Self {
            point: CBSPoint::new(0, true, BSPointType::T1, None, Features::default()),
        }
    }
}

#[derive(Debug, Clone)]
struct BspArena<T: Element + ElementProvider + SegProvider + ZSProvider + std::fmt::Debug> {
    /// 槽位数组
    slots: Vec<BspSlot<T>>,
    /// 空闲槽位索引
    free: Vec<usize>,
    /// 槽位是否空闲
    free_flags: Vec<bool>,
}

impl<T> BspArena<T>
where
    T: Element + ElementProvider + SegProvider + ZSProvider + std::fmt::Debug,
{
    fn new() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
            free_flags: Vec::new(),
        }
    }

    fn alloc(&mut self, slot: BspSlot<T>) -> SlotId {
        if let Some(idx) = self.free.pop() {
            self.slots[idx] = slot;
            if let Some(flag) = self.free_flags.get_mut(idx) {
                *flag = false;
            }
            idx
        } else {
            let id = self.slots.len();
            self.slots.push(slot);
            self.free_flags.push(false);
            id
        }
    }

    fn get(&self, slot_id: SlotId) -> Option<&BspSlot<T>> {
        if self.free_flags.get(slot_id).is_some_and(|f| !*f) {
            self.slots.get(slot_id)
        } else {
            None
        }
    }

    fn get_mut(&mut self, slot_id: SlotId) -> Option<&mut BspSlot<T>> {
        if self.free_flags.get(slot_id).is_some_and(|f| !*f) {
            self.slots.get_mut(slot_id)
        } else {
            None
        }
    }

    fn take(&mut self, slot_id: SlotId) -> Option<BspSlot<T>> {
        if slot_id >= self.slots.len() {
            return None;
        }
        if self.free_flags.get(slot_id).is_some_and(|f| *f) {
            return None;
        }
        let slot = std::mem::replace(&mut self.slots[slot_id], BspSlot::dummy());
        self.free.push(slot_id);
        if let Some(flag) = self.free_flags.get_mut(slot_id) {
            *flag = true;
        }
        Some(slot)
    }

    /// 为正式槽位池预留容量，减少热路径多次扩容。
    fn reserve_slots(&mut self, additional: usize) {
        self.slots.reserve(additional);
        self.free.reserve(additional);
        self.free_flags.reserve(additional);
    }
}

/// 维护单个买/卖方向的槽位顺序，支持 O(1) 头尾操作与 O(1) 任意删除。
#[derive(Debug, Clone, Default)]
struct SlotList {
    /// 链表头
    head: Option<SlotId>,
    /// 链表尾
    tail: Option<SlotId>,
    // 直接用 Vec 按 slot_id 索引，避免频繁哈希分配
    /// slot_id -> (prev, next)
    links: Vec<Option<(Option<SlotId>, Option<SlotId>)>>,
    /// 当前长度
    len: usize,
}

impl SlotList {
    fn new() -> Self {
        Self::default()
    }

    #[inline]
    fn ensure_slot(&mut self, slot_id: SlotId) {
        if slot_id >= self.links.len() {
            self.links.resize(slot_id + 1, None);
        }
    }

    #[inline]
    fn reserve_links(&mut self, additional_slots: usize) {
        self.links.reserve(additional_slots);
    }

    fn len(&self) -> usize {
        self.len
    }

    #[allow(dead_code)]
    fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn back(&self) -> Option<SlotId> {
        self.tail
    }

    fn push_back(&mut self, slot_id: SlotId) {
        self.ensure_slot(slot_id);
        let prev = self.tail;
        if let Some(prev_id) = prev {
            if let Some(Some(tuple)) = self.links.get_mut(prev_id) {
                tuple.1 = Some(slot_id);
            }
        }
        self.links[slot_id] = Some((prev, None));
        self.tail = Some(slot_id);
        if self.head.is_none() {
            self.head = Some(slot_id);
        }
        self.len += 1;
    }

    fn pop_back(&mut self) -> Option<SlotId> {
        let tail = self.tail?;
        self.remove(tail);
        Some(tail)
    }

    fn remove(&mut self, slot_id: SlotId) -> bool {
        if slot_id >= self.links.len() {
            return false;
        }
        let (prev, next) = match self.links[slot_id].take() {
            Some(v) => v,
            None => return false,
        };

        if let Some(prev_id) = prev {
            if let Some(Some(tuple)) = self.links.get_mut(prev_id) {
                tuple.1 = next;
            }
        }
        if let Some(next_id) = next {
            if let Some(Some(tuple)) = self.links.get_mut(next_id) {
                tuple.0 = prev;
            }
        }

        if self.head == Some(slot_id) {
            self.head = next;
        }
        if self.tail == Some(slot_id) {
            self.tail = prev;
        }

        self.len = self.len.saturating_sub(1);
        true
    }

    fn iter(&self) -> SlotListIter<'_> {
        SlotListIter {
            list: self,
            current: self.head,
        }
    }
}

pub(crate) struct SlotListIter<'a> {
    list: &'a SlotList,
    current: Option<SlotId>,
}

impl<'a> Iterator for SlotListIter<'a> {
    type Item = SlotId;

    fn next(&mut self) -> Option<Self::Item> {
        let id = self.current?;
        self.current = self
            .list
            .links
            .get(id)
            .and_then(|opt| opt.as_ref().and_then(|(_, next)| *next));
        Some(id)
    }
}

#[derive(Debug, Clone)]
struct TypeTail<T: Element + ElementProvider + SegProvider + ZSProvider + std::fmt::Debug> {
    buy: SlotList,
    sell: SlotList,
    _marker: PhantomData<T>,
}

impl<T> TypeTail<T>
where
    T: Element + ElementProvider + SegProvider + ZSProvider + std::fmt::Debug,
{
    fn new() -> Self {
        Self {
            buy: SlotList::new(),
            sell: SlotList::new(),
            _marker: PhantomData,
        }
    }

    fn dir_mut(&mut self, is_buy: bool) -> &mut SlotList {
        if is_buy {
            &mut self.buy
        } else {
            &mut self.sell
        }
    }

    fn remove_from_dir(&mut self, slot_id: SlotId, is_buy: bool) {
        let bucket = self.dir_mut(is_buy);
        if matches!(bucket.back(), Some(id) if id == slot_id) {
            bucket.pop_back();
            return;
        }
        bucket.remove(slot_id);
    }

    /// 为买卖两个方向的槽位链表同步预留容量。
    fn reserve_slots(&mut self, additional_slots: usize) {
        self.buy.reserve_links(additional_slots);
        self.sell.reserve_links(additional_slots);
    }
}

#[allow(dead_code)]
pub struct StoreBucketView<'a> {
    pub(crate) buy_len: usize,
    pub(crate) sell_len: usize,
    pub(crate) buy_iter: SlotListIter<'a>,
    pub(crate) sell_iter: SlotListIter<'a>,
}

/// 买卖点列表结构，对应Python的CBSPointList类
#[derive(Debug, Clone)]
pub struct CBSPointList<T>
where
    T: Element + ElementProvider + SegProvider + ZSProvider + std::fmt::Debug,
{
    arena: BspArena<T>,
    element_index: Vec<Option<SlotId>>,
    len_count: usize,
    type_index: [TypeTail<T>; BSP_TYPE_COUNT],
    t1_index: SlotList,
    /// `element_idx -> T1/T1P` 槽位。
    ///
    /// restore 热路径只做按元素编号的精确读写，这里使用顺序表可直接消除
    /// 哈希查找/删除的常数项。
    t1_lookup: Vec<Option<SlotId>>,
    /// 买卖点配置，对应Python的config
    pub config: BSPointConfig,

    /// 当前列表是否承载线段级买卖点。
    is_segbsp_list: bool,

    /// 最后确认位置，对应Python的last_sure_pos
    pub last_sure_pos: i32,

    /// 最后确认线段索引，对应Python的last_sure_seg_idx
    pub last_sure_seg_idx: i32,

    /// 元素类型标记
    _phantom: PhantomData<T>,
}

impl<T> CBSPointList<T>
where
    T: Element + ElementProvider + SegProvider + ZSProvider + std::fmt::Debug,
{
    fn is_mutable_tail_entry(
        seg_idx: Option<usize>,
        seg_threshold: usize,
        klu_idx: usize,
        klu_threshold: i32,
    ) -> bool {
        seg_idx.is_none_or(|idx| idx >= seg_threshold)
            || (klu_threshold >= 0 && klu_idx as i32 > klu_threshold)
    }

    fn has_bsp(&self, element_idx: usize) -> bool {
        self.element_index
            .get(element_idx)
            .is_some_and(|slot| slot.is_some())
    }

    fn t1_element_for(&self, element_idx: usize) -> Option<usize> {
        self.t1_lookup
            .get(element_idx)
            .is_some_and(|slot| slot.is_some())
            .then_some(element_idx)
    }

    /// 在极少数 `klu_idx` 尚未物化时，回退到元素端点读取。
    #[cold]
    fn current_klu_idx_fallback(&self, ctx: &AnalysisCore, point: &CBSPoint<T>) -> i32 {
        T::get_element_list(ctx)
            .get(point.element)
            .and_then(|el| el.endpoint_snapshot(ctx).ok())
            .map(|snapshot| snapshot.end_klu_idx as i32)
            .unwrap_or(INVALID_KLU_IDX as i32)
    }

    /// 读取买卖点当前末端 KLU 索引，优先走写入时已经缓存好的正式字段。
    fn current_klu_idx(&self, ctx: &AnalysisCore, point: &CBSPoint<T>) -> i32 {
        if point.klu_idx != INVALID_KLU_IDX {
            return point.klu_idx as i32;
        }
        self.current_klu_idx_fallback(ctx, point)
    }

    /// 按当前元素规模预热存储容量，减少单周期热路径扩容。
    fn prepare_storage(&mut self, element_len: usize) {
        let desired_slot_cap = self
            .len_count
            .max(self.arena.slots.len())
            .max(element_len / 16)
            .saturating_add(128);
        if self.arena.slots.capacity() >= desired_slot_cap {
            return;
        }

        let additional = desired_slot_cap - self.arena.slots.capacity();
        self.arena.reserve_slots(additional);
        self.t1_index.reserve_links(additional);
        for tail in &mut self.type_index {
            tail.reserve_slots(additional);
        }
    }

    pub fn contains_element(&self, element_idx: usize) -> bool {
        self.has_bsp(element_idx)
    }

    pub fn iter_ordered_infos(&self) -> impl Iterator<Item = BspInfo> + '_ {
        self.element_index
            .iter()
            .enumerate()
            .filter_map(|(element_idx, slot_opt)| {
                slot_opt.and_then(|slot_id| {
                    self.arena.get(slot_id).map(|slot| {
                        let info = BspInfo::from(&slot.point);
                        debug_assert_eq!(info.element, element_idx);
                        info
                    })
                })
            })
    }

    /// Same main BSP view plus hidden T1/T1P relation anchors (donor msg 24501).
    /// Distinct slots at the same element are both retained: a target T2S must
    /// not hide a non-target T1. Consumers identify anchors by their T1 types,
    /// not by element alone. Filtering is_target recovers the main target view.
    pub fn iter_ordered_infos_with_t1_anchors(&self) -> impl Iterator<Item = BspInfo> + '_ {
        let limit = self.element_index.len().max(self.t1_lookup.len());
        (0..limit).flat_map(move |element_idx| {
            let primary = self.element_index.get(element_idx).copied().flatten();
            let anchor = self.t1_lookup.get(element_idx).copied().flatten();
            [primary, anchor.filter(|slot| Some(*slot) != primary)]
                .into_iter()
                .flatten()
                .filter_map(move |slot_id| {
                    self.arena.get(slot_id).map(|slot| {
                        let info = BspInfo::from(&slot.point);
                        debug_assert_eq!(info.element, element_idx);
                        info
                    })
                })
        })
    }

    pub fn ordered_infos(&self) -> Vec<BspInfo> {
        self.iter_ordered_infos().collect()
    }

    pub fn iter_stored_infos<'a>(
        &'a self,
        _ctx: &'a AnalysisCore,
    ) -> impl Iterator<Item = BspInfo> + 'a {
        self.iter_ordered_infos()
    }

    pub fn store_iter(&self) -> impl Iterator<Item = (BSPointType, StoreBucketView<'_>)> {
        BSPointType::VARIANTS.iter().map(move |ty| {
            let bucket = &self.type_index[ty.as_index()];
            (
                *ty,
                StoreBucketView {
                    buy_len: bucket.buy.len(),
                    sell_len: bucket.sell.len(),
                    buy_iter: bucket.buy.iter(),
                    sell_iter: bucket.sell.iter(),
                },
            )
        })
    }

    pub fn store_counts(&self) -> Vec<(BSPointType, usize, usize)> {
        BSPointType::VARIANTS
            .iter()
            .map(|ty| {
                let tail = &self.type_index[ty.as_index()];
                (*ty, tail.buy.len(), tail.sell.len())
            })
            .collect()
    }

    pub fn with_point<F>(&self, element_idx: usize, f: F) -> bool
    where
        F: FnOnce(&CBSPoint<T>),
    {
        if let Some(slot_id) = self.element_index.get(element_idx).and_then(|v| *v) {
            if let Some(slot) = self.arena.get(slot_id) {
                f(&slot.point);
                return true;
            }
        }
        false
    }

    pub fn with_point_mut<F>(&mut self, element_idx: usize, f: F) -> bool
    where
        F: FnOnce(&mut CBSPoint<T>),
    {
        if let Some(slot_id) = self.element_index.get(element_idx).and_then(|v| *v) {
            if let Some(slot) = self.arena.get_mut(slot_id) {
                f(&mut slot.point);
                return true;
            }
        }
        false
    }

    /// 按元素索引读取仅供 `relate_bsp1` 使用的一类买卖点槽位。
    ///
    /// 这里不会返回“可见买卖点”，只会读取 `t1_lookup`。
    fn relation_t1_info_for_element(&self, element_idx: usize) -> Option<BspInfo> {
        self.t1_lookup
            .get(element_idx)
            .and_then(|slot| *slot)
            .and_then(|slot_id| self.arena.get(slot_id))
            .map(|slot| BspInfo::from(&slot.point))
    }

    fn alloc_slot(&mut self, point: CBSPoint<T>) -> SlotId {
        self.arena.alloc(BspSlot::new(point))
    }

    fn insert_point(&mut self, point: CBSPoint<T>) -> SlotId {
        let element_idx = point.element;
        if element_idx >= self.element_index.len() {
            self.element_index.resize(element_idx + 1, None);
        }
        debug_assert!(self.element_index[element_idx].is_none());
        let is_buy = point.is_buy;
        let is_t1 = point
            .types
            .iter()
            .any(|ty| matches!(ty, BSPointType::T1 | BSPointType::T1P));
        let types = point.types;

        let slot_id = self.alloc_slot(point);
        self.element_index[element_idx] = Some(slot_id);
        self.len_count += 1;

        for ty in types.iter() {
            self.type_index[ty.as_index()]
                .dir_mut(is_buy)
                .push_back(slot_id);
        }

        if is_t1 {
            self.register_t1_slot(element_idx, slot_id);
        }

        slot_id
    }

    fn insert_t1_only_point(&mut self, point: CBSPoint<T>) -> SlotId {
        let element_idx = point.element;
        let slot_id = self.alloc_slot(point);
        self.register_t1_slot(element_idx, slot_id);
        slot_id
    }

    fn register_t1_slot(&mut self, element_idx: usize, slot_id: SlotId) {
        if element_idx >= self.t1_lookup.len() {
            self.t1_lookup.resize(element_idx + 1, None);
        }
        if self.t1_lookup[element_idx] == Some(slot_id) {
            return;
        }
        if let Some(prev) = self.t1_lookup[element_idx].replace(slot_id) {
            self.t1_index.remove(prev);
        }
        self.t1_index.push_back(slot_id);
    }

    /// 合并已有目标槽位上的新增类型/关联/特征，并在补入一类类型时同步修复 `t1_lookup`。
    fn merge_existing_target_slot(
        &mut self,
        slot_id: SlotId,
        element_idx: usize,
        is_buy: bool,
        bs_type: BSPointType,
        relate_bsp1_element: Option<usize>,
        features: Option<&Features>,
    ) -> bool {
        let mut has_t1_like_type = false;
        let merged = if let Some(slot) = self.arena.get_mut(slot_id) {
            debug_assert!(
                slot.point.is_buy == is_buy,
                "Existing bsp direction mismatch. Element Idx: {}, New IsBuy: {}, Existing IsBuy: {}",
                element_idx,
                is_buy,
                slot.point.is_buy
            );

            if !slot.point.types.contains(&bs_type) {
                slot.point.add_type(bs_type);
            }
            if let Some(new_relate) = relate_bsp1_element {
                if let Some(existing_relate) = slot.point.relate_bsp1_element {
                    debug_assert_eq!(
                        existing_relate, new_relate,
                        "Existing bsp relate_bsp1 mismatch. Element Idx: {}, New Relate: {}, Existing Relate: {}",
                        element_idx, new_relate, existing_relate
                    );
                } else {
                    slot.point.set_relate_bsp1_element(Some(new_relate));
                }
            }
            if let Some(features) = features {
                slot.point.add_feat_from(features);
            }
            has_t1_like_type = slot
                .point
                .types
                .iter()
                .any(|ty| matches!(ty, BSPointType::T1 | BSPointType::T1P));
            true
        } else {
            false
        };

        if merged
            && has_t1_like_type
            && self.t1_lookup.get(element_idx).and_then(|slot| *slot) != Some(slot_id)
        {
            self.register_t1_slot(element_idx, slot_id);
        }

        merged
    }

    /// 为 restore 热路径预留索引容量，避免逐条插入时反复扩容。
    fn reserve_restore_capacity(&mut self, snapshot: &BspListSnapshot) {
        let incoming_t1 = snapshot
            .mutable_tail
            .iter()
            .filter(|entry| {
                entry
                    .types
                    .iter()
                    .any(|ty| matches!(ty, BSPointType::T1 | BSPointType::T1P))
            })
            .count();

        self.t1_lookup.reserve(incoming_t1);
        self.t1_index.reserve_links(incoming_t1);
    }

    /// 仅在调试构建下校验 T1 索引顺序是否仍按 element 递增。
    #[cfg(debug_assertions)]
    fn debug_assert_t1_index_sorted(&self) {
        let mut prev_element = None;
        for slot_id in self.t1_index.iter() {
            let Some(slot) = self.arena.get(slot_id) else {
                continue;
            };
            let element = slot.point.element;
            if let Some(prev) = prev_element {
                debug_assert!(
                    prev <= element,
                    "t1_index 顺序错误: prev_element={} > current_element={}",
                    prev,
                    element
                );
            }
            prev_element = Some(element);
        }
    }

    fn unregister_slot_by_element(&mut self, element_idx: usize) {
        if let Some(slot_id) = self.element_index.get(element_idx).and_then(|v| *v) {
            self.remove_slot(slot_id);
        } else if let Some(slot_id) = self.t1_lookup.get(element_idx).and_then(|slot| *slot) {
            self.remove_slot(slot_id);
        }
    }

    fn remove_slot(&mut self, slot_id: SlotId) {
        let slot = match self.arena.take(slot_id) {
            Some(slot) => slot,
            None => return,
        };
        let element_idx = slot.point.element;
        let is_buy = slot.point.is_buy;
        let types = slot.point.types;
        let has_t1_type = types
            .iter()
            .any(|ty| matches!(ty, BSPointType::T1 | BSPointType::T1P));

        if let Some(entry_id) = self.element_index.get(element_idx).and_then(|v| *v) {
            if entry_id == slot_id {
                if let Some(slot_ref) = self.element_index.get_mut(element_idx) {
                    *slot_ref = None;
                }
                self.len_count = self.len_count.saturating_sub(1);
                for ty in types.iter() {
                    self.type_index[ty.as_index()].remove_from_dir(slot_id, is_buy);
                }
            }
        }

        if has_t1_type {
            if let Some(t1_ref) = self.t1_lookup.get_mut(element_idx) {
                if *t1_ref == Some(slot_id) {
                    *t1_ref = None;
                }
            }

            // 只有 T1/T1P 点才会进入 t1_index，非 T1 点不再白做一次删除探测。
            self.t1_index.remove(slot_id);
        }
    }

    /// 创建新的买卖点列表，对应Python的__init__方法
    pub fn new(bs_point_config: BSPointConfig) -> Self {
        Self {
            arena: BspArena::new(),
            element_index: Vec::new(),
            len_count: 0,
            type_index: from_fn(|_| TypeTail::new()),
            t1_index: SlotList::new(),
            t1_lookup: Vec::new(),
            config: bs_point_config,
            is_segbsp_list: false,
            last_sure_pos: -1,
            last_sure_seg_idx: 0,
            _phantom: PhantomData,
        }
    }

    /// 创建线段级买卖点列表。
    pub fn new_for_seg(bs_point_config: BSPointConfig) -> Self {
        let mut list = Self::new(bs_point_config);
        list.is_segbsp_list = true;
        list
    }

    pub fn capture_snapshot(&self, ctx: &AnalysisCore) -> BspListSnapshot {
        let mut snapshot = BspListSnapshot::default();
        self.capture_snapshot_into(ctx, &mut snapshot);
        snapshot
    }

    /// 原地刷新 BSP 快照，复用可变尾部缓冲。
    pub fn capture_snapshot_into(&self, ctx: &AnalysisCore, snapshot: &mut BspListSnapshot) {
        self.capture_entries(ctx, snapshot, self.last_sure_seg_idx.max(0) as usize, self.last_sure_pos);
    }

    /// A cold restore has no committed prefix in memory. Include all target and relation slots.
    pub(crate) fn capture_full_snapshot(&self, ctx: &AnalysisCore) -> BspListSnapshot {
        let mut snapshot = BspListSnapshot::default();
        self.capture_entries(ctx, &mut snapshot, 0, -1);
        snapshot
    }

    fn capture_entries(&self, ctx: &AnalysisCore, snapshot: &mut BspListSnapshot,
                       seg_threshold: usize, klu_threshold: i32) {
        snapshot.version = self.state_version();
        snapshot.last_sure_pos = self.last_sure_pos;
        snapshot.last_sure_seg_idx = self.last_sure_seg_idx;
        snapshot.confirmed_visible_entry = None;
        snapshot.mutable_tail.clear();

        let elements = T::get_element_list(ctx);
        let target_entries =
            self.collect_mutable_target_tail_entries(elements, seg_threshold, klu_threshold);
        let t1_entries =
            self.collect_mutable_t1_tail_entries(elements, seg_threshold, klu_threshold);

        snapshot
            .mutable_tail
            .reserve(target_entries.len() + t1_entries.len());
        Self::merge_sorted_snapshot_entries(target_entries, t1_entries, &mut snapshot.mutable_tail);
    }

    fn build_entry_from_snapshot(&self, entry: &BspEntrySnapshot) -> CBSPoint<T> {
        let default_type = entry.types.first().unwrap_or(BSPointType::T1);
        let mut bsp = CBSPoint::new(
            entry.element,
            entry.is_buy,
            default_type,
            entry.relate_bsp1_element,
            entry.features.clone(),
        );
        bsp.types = entry.types;
        bsp.klu_idx = entry.klu_idx;
        bsp.is_segbsp = entry.is_segbsp || self.is_segbsp_list;
        if entry.is_target {
            bsp.is_target = true;
        }
        bsp
    }

    /// 将正式槽位转换成快照条目，统一复用字段拷贝逻辑。
    fn build_snapshot_entry_from_slot(
        &self,
        element_idx: usize,
        slot: &BspSlot<T>,
        types: BspTypeSet,
    ) -> BspEntrySnapshot {
        BspEntrySnapshot {
            element: element_idx,
            is_buy: slot.point.is_buy,
            is_segbsp: slot.point.is_segbsp,
            klu_idx: slot.point.klu_idx,
            types,
            relate_bsp1_element: slot.point.relate_bsp1_element,
            features: slot.point.features.clone(),
            is_target: slot.point.is_target,
        }
    }

    /// 收集目标买卖点可变尾部，结果按 element 递增。
    fn collect_mutable_target_tail_entries(
        &self,
        elements: &[T],
        seg_threshold: usize,
        klu_threshold: i32,
    ) -> Vec<BspEntrySnapshot> {
        let mut tail_rev = Vec::new();

        for element_idx in (0..self.element_index.len()).rev() {
            let Some(slot_id) = self.element_index[element_idx] else {
                continue;
            };
            if !self.target_slot_is_mutable_tail(
                elements,
                element_idx,
                slot_id,
                seg_threshold,
                klu_threshold,
            ) {
                break;
            }
            let Some(slot) = self.arena.get(slot_id) else {
                continue;
            };
            let mut types = slot.point.types;
            if !slot.point.is_segbsp && !slot.point.is_target {
                if let Some(seg_idx) = elements.get(element_idx).and_then(|el| el.get_seg_idx()) {
                    if seg_idx < seg_threshold {
                        types.retain(|ty| *ty != BSPointType::T1);
                        if types.is_empty() {
                            continue;
                        }
                    }
                }
            }
            tail_rev.push(self.build_snapshot_entry_from_slot(element_idx, slot, types));
        }

        tail_rev.reverse();
        tail_rev
    }

    /// 收集 T1-only 可变尾部，结果按 element 递增。
    fn collect_mutable_t1_tail_entries(
        &self,
        elements: &[T],
        seg_threshold: usize,
        klu_threshold: i32,
    ) -> Vec<BspEntrySnapshot> {
        let mut tail_rev = Vec::new();
        let mut current = self.t1_index.tail;

        while let Some(slot_id) = current {
            let prev = self
                .t1_index
                .links
                .get(slot_id)
                .and_then(|entry| entry.as_ref().and_then(|(prev, _)| *prev));
            let Some(slot) = self.arena.get(slot_id) else {
                current = prev;
                continue;
            };
            let element_idx = slot.point.element;
            if self.element_index.get(element_idx).and_then(|slot| *slot) == Some(slot_id) {
                current = prev;
                continue;
            }
            if !self.t1_slot_is_mutable_tail(elements, slot_id, seg_threshold, klu_threshold) {
                break;
            }
            tail_rev.push(self.build_snapshot_entry_from_slot(element_idx, slot, slot.point.types));
            current = prev;
        }

        tail_rev.reverse();
        tail_rev
    }

    /// 将两段按 element 递增的快照条目线性归并到目标缓冲。
    fn merge_sorted_snapshot_entries(
        target_entries: Vec<BspEntrySnapshot>,
        t1_entries: Vec<BspEntrySnapshot>,
        output: &mut Vec<BspEntrySnapshot>,
    ) {
        let mut target_iter = target_entries.into_iter().peekable();
        let mut t1_iter = t1_entries.into_iter().peekable();

        while target_iter.peek().is_some() || t1_iter.peek().is_some() {
            match (target_iter.peek(), t1_iter.peek()) {
                (Some(target), Some(t1)) if target.element <= t1.element => {
                    output.push(target_iter.next().expect("target_iter peek 后必须可取"));
                }
                (Some(_), Some(_)) => {
                    output.push(t1_iter.next().expect("t1_iter peek 后必须可取"));
                }
                (Some(_), None) => {
                    output.push(target_iter.next().expect("target_iter peek 后必须可取"));
                }
                (None, Some(_)) => {
                    output.push(t1_iter.next().expect("t1_iter peek 后必须可取"));
                }
                (None, None) => break,
            }
        }
    }

    /// 清理 `element_index` 末尾连续的空槽，保证尾部裁剪从真实最后一个元素开始。
    fn trim_trailing_empty_element_slots(&mut self) {
        while matches!(self.element_index.last(), Some(None)) {
            self.element_index.pop();
        }
    }

    /// 判断目标买卖点槽位是否仍属于可变尾部。
    fn target_slot_is_mutable_tail(
        &self,
        elements: &[T],
        element_idx: usize,
        slot_id: SlotId,
        seg_threshold: usize,
        klu_threshold: i32,
    ) -> bool {
        match self.arena.get(slot_id) {
            Some(slot) => {
                let seg_idx = elements.get(element_idx).and_then(|el| el.get_seg_idx());
                Self::is_mutable_tail_entry(
                    seg_idx,
                    seg_threshold,
                    slot.point.klu_idx,
                    klu_threshold,
                )
            }
            None => true,
        }
    }

    /// 判断 T1 槽位是否仍属于可变尾部。
    fn t1_slot_is_mutable_tail(
        &self,
        elements: &[T],
        slot_id: SlotId,
        seg_threshold: usize,
        klu_threshold: i32,
    ) -> bool {
        match self.arena.get(slot_id) {
            Some(slot) => {
                let seg_idx = elements
                    .get(slot.point.element)
                    .and_then(|el| el.get_seg_idx());
                Self::is_mutable_tail_entry(
                    seg_idx,
                    seg_threshold,
                    slot.point.klu_idx,
                    klu_threshold,
                )
            }
            None => true,
        }
    }

    fn insert_slot_snapshot(&mut self, point: CBSPoint<T>) {
        let element_idx = point.element;
        if point.is_target {
            if let Some(slot_id) = self.element_index.get(element_idx).and_then(|v| *v) {
                self.remove_slot(slot_id);
            }
            self.insert_point(point);
        } else {
            if let Some(slot_id) = self.t1_lookup.get(element_idx).and_then(|slot| *slot) {
                self.remove_slot(slot_id);
            }
            self.insert_t1_only_point(point);
        }
    }

    fn truncate_tail_by_threshold(
        &mut self,
        ctx: &AnalysisCore,
        seg_threshold: usize,
        klu_threshold: i32,
    ) {
        let elements = T::get_element_list(ctx);
        self.trim_trailing_empty_element_slots();

        // 目标买卖点按 element 索引天然有序；可变尾部只会出现在后缀。
        while let Some(last_element_idx) = self.element_index.len().checked_sub(1) {
            let Some(slot_id) = self.element_index[last_element_idx] else {
                self.element_index.pop();
                continue;
            };
            if !self.target_slot_is_mutable_tail(
                elements,
                last_element_idx,
                slot_id,
                seg_threshold,
                klu_threshold,
            ) {
                break;
            }
            self.remove_slot(slot_id);
            self.trim_trailing_empty_element_slots();
        }

        // T1 索引按 element 递增维护；恢复时只需回退尾部。
        while let Some(slot_id) = self.t1_index.back() {
            if !self.t1_slot_is_mutable_tail(elements, slot_id, seg_threshold, klu_threshold) {
                break;
            }
            self.remove_slot(slot_id);
        }
    }

    pub fn restore_snapshot(&mut self, ctx: &mut AnalysisCore, snapshot: &BspListSnapshot) {
        self.last_sure_pos = snapshot.last_sure_pos;
        self.last_sure_seg_idx = snapshot.last_sure_seg_idx;

        let seg_threshold = self.last_sure_seg_idx.max(0) as usize;
        self.truncate_tail_by_threshold(ctx, seg_threshold, self.last_sure_pos);
        self.reserve_restore_capacity(snapshot);

        for entry in &snapshot.mutable_tail {
            let point = self.build_entry_from_snapshot(entry);
            self.insert_slot_snapshot(point);
        }
        #[cfg(debug_assertions)]
        self.debug_assert_t1_index_sorted();
    }

    /// 添加买卖点，对应Python的add_bs方法
    /// Python: def add_bs(self, bs_type, element_idx, relate_bsp1=None, is_target_bsp=True, feature_dict=None):
    pub fn add_bs(
        &mut self,
        ctx: &AnalysisCore,
        bs_type: BSPointType,
        element_idx: usize,
        relate_bsp1_element: Option<usize>,
        is_target_bsp: bool,
        features: Option<Features>,
    ) -> Result<()> {
        let elements = T::get_element_list(ctx);
        if element_idx >= elements.len() {
            return Err(ChanError::Parameter(
                ErrCode::ParaError,
                format!(
                    "元素索引越界: element_idx={}, elements.len()={}",
                    element_idx,
                    elements.len()
                ),
            ));
        }

        let element = &elements[element_idx];
        let is_buy = element.is_down();
        let trace_enabled = trace_bsp_cal_enabled();
        let self_ptr = if trace_enabled {
            Some(self as *const Self as usize)
        } else {
            None
        };

        let mut current_is_target = is_target_bsp;

        // 检查是否已有该买卖点
        if let Some(slot_id) = self.element_index.get(element_idx).and_then(|slot| *slot) {
            if self.merge_existing_target_slot(
                slot_id,
                element_idx,
                is_buy,
                bs_type,
                relate_bsp1_element,
                features.as_ref(),
            ) {
                return Ok(());
            }
        }

        // 旧仓库/Python 主路径都会在调用侧结果之上，再用 target_types 做一次最终收口。
        // 这会影响后续尾部裁剪与有效买卖点序列，不能省略。
        let bsp_conf = self.config.get_bs_config(is_buy);
        if !bsp_conf.target_types.contains(&bs_type) {
            current_is_target = false;
        }

        // 非目标且非 T1/T1P 的点不会写入正式结构，直接返回，避免白读端点快照。
        if !current_is_target && !matches!(bs_type, BSPointType::T1 | BSPointType::T1P) {
            return Ok(());
        }

        // 只有真正需要写入时才读取端点快照；时间戳也只在 trace 分支里回查。
        let end_klu_snapshot = element.endpoint_snapshot(ctx).ok();
        let klu_idx_val = end_klu_snapshot.map(|snapshot| snapshot.end_klu_idx);
        let klu_time_val = klu_idx_val.and_then(|idx| ctx.klus.get(idx).map(|klu| klu.time));

        let mut point = CBSPoint::new(
            element_idx,
            is_buy,
            bs_type,
            relate_bsp1_element,
            features.unwrap_or_default(),
        );
        point.features.add_feat("bsp_bi_amp", element.amp(ctx));
        point.is_segbsp = self.is_segbsp_list;

        if let Some(klu_idx) = klu_idx_val {
            point.klu_idx = klu_idx;
        }
        if current_is_target {
            point.mark_target();
        }

        if let (Some(ptr), Some(klu_idx)) = (self_ptr, klu_idx_val) {
            trace_debug::record_bsp_target(
                ptr,
                element_idx,
                klu_idx,
                bs_type,
                current_is_target,
                klu_time_val,
            );
        }

        if current_is_target {
            self.insert_point(point);
        } else if matches!(bs_type, BSPointType::T1 | BSPointType::T1P) {
            // T1/T1P 即便非目标也需要保留，用于 `relate_bsp1`。
            self.insert_t1_only_point(point);
        }

        Ok(())
    }

    /// 清理买卖点列表末尾，对应Python的clear_store_end方法
    /// Python: def clear_store_end(self):
    pub fn clear_store_end(&mut self, ctx: &AnalysisCore) {
        for ty in BSPointType::VARIANTS {
            let idx = ty.as_index();
            for &is_buy in &[true, false] {
                loop {
                    let tail_id = self.type_index[idx].dir_mut(is_buy).back();
                    let Some(slot_id) = tail_id else { break };

                    let remove = match self.arena.get(slot_id) {
                        Some(slot) => self.current_klu_idx(ctx, &slot.point) > self.last_sure_pos,
                        None => true,
                    };

                    if remove {
                        // remove_slot 会同步清理 element_index / type_index / t1 相关索引
                        self.remove_slot(slot_id);
                    } else {
                        break;
                    }
                }
            }
        }
    }

    /// 清理一类买卖点列表末尾，对应Python的clear_bsp1_end方法
    /// Python: def clear_bsp1_end(self):
    pub fn clear_bsp1_end(&mut self, ctx: &AnalysisCore) {
        while let Some(slot_id) = self.t1_index.back() {
            let remove = match self.arena.get(slot_id) {
                Some(slot) => self.current_klu_idx(ctx, &slot.point) > self.last_sure_pos,
                None => true,
            };

            if remove {
                self.remove_slot(slot_id);
            } else {
                break;
            }
        }
    }

    pub fn prune_nontarget_bsp1(&mut self, ctx: &AnalysisCore) {
        if self.last_sure_seg_idx <= 0 {
            return;
        }

        let seg_threshold = self.last_sure_seg_idx.max(0) as usize;
        let elements = T::get_element_list(ctx);
        let mut removals = Vec::new();
        let mut strip_t1 = Vec::new();
        for (element_idx, slot_opt) in self.element_index.iter().enumerate() {
            let Some(slot_id) = slot_opt else { continue };
            let Some(slot) = self.arena.get(*slot_id) else {
                continue;
            };
            if slot.point.is_segbsp || slot.point.is_target {
                continue;
            }

            match elements.get(element_idx).and_then(|el| el.get_seg_idx()) {
                Some(seg_idx) if seg_idx < seg_threshold => {
                    let has_t1 = slot.point.types.contains(&BSPointType::T1);
                    if !has_t1 {
                        continue;
                    }

                    if slot.point.types.len() == 1 {
                        removals.push(element_idx);
                    } else {
                        strip_t1.push(*slot_id);
                    }
                }
                _ => {}
            }
        }

        for slot_id in strip_t1 {
            if let Some(slot) = self.arena.get_mut(slot_id) {
                slot.point.types.retain(|ty| *ty != BSPointType::T1);
            }
        }

        for element_idx in removals {
            self.unregister_slot_by_element(element_idx);
        }
    }

    pub fn has_store_points(&self) -> bool {
        self.len_count != 0
    }

    /// 获取买卖点数量，对应Python的__len__方法
    /// Python: def __len__(self):
    pub fn len(&self) -> usize {
        self.len_count
    }

    /// 检查是否为空
    pub fn is_empty(&self) -> bool {
        self.len_count == 0
    }

    /// 计算全部买卖点，对应Python的cal方法
    /// Python: def cal(self):
    pub fn cal(&mut self, ctx: &mut AnalysisCore) -> Result<()> {
        self.prepare_storage(T::get_element_list(ctx).len());

        // 清理临时买卖点
        self.clear_store_end(ctx);
        self.clear_bsp1_end(ctx);

        // 计算一类买卖点
        self.cal_seg_bs1point(ctx)?;

        // 计算二类买卖点
        self.cal_seg_bs2point(ctx)?;

        // 计算三类买卖点
        self.cal_seg_bs3point(ctx)?;

        // 更新最后确认位置
        self.update_last_pos(ctx)?;

        Ok(())
    }

    /// 更新最后确认位置，对应Python的update_last_pos方法
    /// Python: def update_last_pos(self, seg_list: CSegListComm):
    pub fn update_last_pos(&mut self, ctx: &AnalysisCore) -> Result<()> {
        self.last_sure_pos = -1;
        self.last_sure_seg_idx = 0;

        let segs = T::get_seg_list(ctx);

        for i in (0..segs.len()).rev() {
            let seg = &segs[i];

            if seg.is_sure() {
                let begin_klu = seg.end_element_begin_klu(ctx)?;

                self.last_sure_pos = begin_klu.idx as i32;
                self.last_sure_seg_idx = seg.idx();
                return Ok(());
            }
        }

        Ok(())
    }

    /// 检查线段是否需要计算，对应Python的seg_need_cal方法
    /// Python: def seg_need_cal(self, seg_idx):
    pub fn seg_need_cal(&mut self, ctx: &AnalysisCore, seg_idx: usize) -> Result<bool> {
        let segs = T::get_seg_list(ctx);
        if seg_idx >= segs.len() {
            return Ok(false);
        }

        let seg = &segs[seg_idx];
        let needed = seg.get_end_klu(ctx)?.idx as i32 > self.last_sure_pos;

        Ok(needed)
    }

    /// 获取排序后的买卖点列表，对应Python的getSortedBspList方法
    /// Python: def getSortedBspList(self, is_reverse=False):
    /// 优化：直接利用BTreeMap的有序特性，避免重复排序
    /// 计算一类买卖点，对应Python的cal_seg_bs1point方法
    /// Python: def cal_seg_bs1point(self, seg_list: CSegListComm[LINE_TYPE], bi_list: LINE_LIST_TYPE):
    fn cal_seg_bs1point(&mut self, ctx: &mut AnalysisCore) -> Result<()> {
        // 获取段列表
        let segs = T::get_seg_list(ctx);
        let last_sure_seg_idx = self.last_sure_seg_idx as usize;

        // 遍历所有需要计算的段
        for (i, seg) in segs.iter().enumerate().skip(last_sure_seg_idx) {
            let need = self.seg_need_cal(ctx, i)?;

            if !need {
                continue;
            }
            self.cal_single_bs1point(ctx, seg)?;
        }

        Ok(())
    }

    /// 计算单个一类买卖点，对应Python的cal_single_bs1point方法
    /// Python: def cal_single_bs1point(self, seg: CSeg[LINE_TYPE], bi_list: LINE_LIST_TYPE):
    fn cal_single_bs1point(&mut self, ctx: &AnalysisCore, seg: &CSeg<T>) -> Result<()> {
        let bsp_conf = self.config.get_bs_config(seg.is_down());
        let zs_cnt = if bsp_conf.bsp1_only_multibi_zs {
            seg.get_multi_bi_zs_cnt(ctx)
        } else {
            seg.zs_lst.len()
        };

        let is_target_bsp = bsp_conf.min_zs_cnt <= 0 || zs_cnt >= bsp_conf.min_zs_cnt as usize;
        if let Some(&last_zs_idx) = seg.zs_lst.last() {
            if let Some(last_zs) = T::get_zs_list(ctx).get(last_zs_idx) {
                let bi_out_in_range = last_zs
                    .bi_out_id
                    .map(|bi_out_id| bi_out_id >= seg.end_element_id)
                    .unwrap_or(false);

                let last_bi_in_range = last_zs
                    .element_list
                    .last()
                    .map(|last_bi_id| *last_bi_id >= seg.end_element_id)
                    .unwrap_or(false);

                let idx_diff_gt_2 =
                    if !last_zs.is_one_bi_zs(ctx) && (bi_out_in_range || last_bi_in_range) {
                        let bi_in_idx = last_zs.get_bi_in()?;
                        seg.end_element_id
                            .checked_sub(bi_in_idx)
                            .is_some_and(|diff| diff > 2)
                    } else {
                        false
                    };

                if idx_diff_gt_2 {
                    return self.treat_bsp1(ctx, seg, last_zs, is_target_bsp);
                }
            }
        }

        // 如果不符合中枢突破条件，则计算平准一类买卖点。
        self.treat_pz_bsp1(ctx, seg, is_target_bsp)
    }

    /// 处理一类买卖点，对应Python的treat_bsp1方法
    /// Python: def treat_bsp1(self, seg: CSeg[LINE_TYPE], BSP_CONF: CPointConfig, is_target_bsp: bool):
    fn treat_bsp1(
        &mut self,
        ctx: &AnalysisCore,
        seg: &CSeg<T>,
        last_zs: &CZS<T>,
        mut is_target_bsp: bool,
    ) -> Result<()> {
        // 获取配置
        let bsp_conf = self.config.get_bs_config(seg.is_down());

        // 判断是否突破峰值
        // Python: break_peak, _ = last_zs.out_bi_is_peak(seg.end_bi.idx)
        let (break_peak, _) = last_zs.out_bi_is_peak(ctx, seg.end_element_id)?;

        // Python: if BSP_CONF.bs1_peak and not break_peak:
        // Python:     is_target_bsp = False
        if bsp_conf.bs1_peak && !break_peak {
            is_target_bsp = false;
        }

        // 判断是否背离
        // Python: is_diver, divergence_rate = last_zs.is_divergence(BSP_CONF, out_bi=seg.end_bi)
        let end_element_id = seg.end_element_id;
        let config = self.config.get_bs_config(seg.is_down());
        let (is_diver, divergence_rate) =
            last_zs.is_divergence(ctx, config, Some(end_element_id))?;
        // Python: if not is_diver:
        // Python:     is_target_bsp = False
        if !is_diver {
            is_target_bsp = false;
        }

        // Python: feature_dict = {'divergence_rate': divergence_rate, 'zs_cnt': len(seg.zs_lst)}
        let mut features = Features::with_divergence_rate(divergence_rate.unwrap_or(0.0));
        features.add_feat("zs_cnt", seg.zs_lst.len() as f64);

        // 添加买卖点
        // Python: self.add_bs(bs_type=BSP_TYPE.T1, bi=seg.end_bi, relate_bsp1=None, is_target_bsp=is_target_bsp, feature_dict=feature_dict)
        self.add_bs(
            ctx,
            BSPointType::T1,
            seg.end_element_id,
            None,
            is_target_bsp,
            Some(features),
        )?;

        Ok(())
    }

    /// 处理平准的一类买卖点，对应Python的treat_pz_bsp1方法
    /// Python: def treat_pz_bsp1(self, seg: CSeg[LINE_TYPE], BSP_CONF: CPointConfig, bi_list: LINE_LIST_TYPE, is_target_bsp):
    fn treat_pz_bsp1(
        &mut self,
        ctx: &AnalysisCore,
        seg: &CSeg<T>,
        mut is_target_bsp: bool,
    ) -> Result<()> {
        // 获取元素列表和配置
        // Python: last_bi = seg.end_bi
        // Python: pre_bi = bi_list[last_bi.idx-2]
        let elements = T::get_element_list(ctx);
        let bsp_conf = self.config.get_bs_config(seg.is_down());

        // 确保有足够的元素进行计算
        if seg.end_element_id < 2 {
            return Ok(());
        }

        let last_bi = &elements[seg.end_element_id];
        let pre_bi = &elements[seg.end_element_id - 2];

        // 检查元素是否在同一线段内
        // Python: if last_bi.seg_idx != pre_bi.seg_idx:
        // Python:     return
        if last_bi.get_seg_idx() != pre_bi.get_seg_idx() {
            return Ok(());
        }

        // 检查方向一致性
        // Python: if last_bi.dir != seg.dir:
        // Python:     return
        if last_bi.dir() != seg.dir {
            return Ok(());
        }

        // 检查是否创新低（下降线段）或创新高（上升线段）
        // Python: if last_bi.is_down() and last_bi._low() > pre_bi._low():  # 创新低
        // Python:     return
        if last_bi.is_down() && last_bi.low(ctx) > pre_bi.low(ctx) {
            // 创新低
            return Ok(());
        }

        // Python: if last_bi.is_up() and last_bi._high() < pre_bi._high():  # 创新高
        // Python:     return
        if last_bi.is_up() && last_bi.high(ctx) < pre_bi.high(ctx) {
            // 创新高
            return Ok(());
        }

        // 计算MACD指标和背离率
        // Python: in_metric = pre_bi.cal_macd_metric(BSP_CONF.macd_algo, is_reverse=False)
        // Python: out_metric = last_bi.cal_macd_metric(BSP_CONF.macd_algo, is_reverse=True)
        let in_metric = pre_bi.cal_macd_metric(ctx, bsp_conf.macd_algo, false)?;
        let out_metric = last_bi.cal_macd_metric(ctx, bsp_conf.macd_algo, true)?;

        // Python: is_diver, divergence_rate = out_metric <= BSP_CONF.divergence_rate*in_metric, out_metric/(in_metric+1e-7)
        let is_diver = out_metric <= bsp_conf.divergence_rate * in_metric;
        let divergence_rate = out_metric / (in_metric + 1e-7);

        // Python: if not is_diver:
        // Python:     is_target_bsp = False
        if !is_diver {
            is_target_bsp = false;
        }

        // Python: feature_dict = {'divergence_rate': divergence_rate, 'bsp1_bi_amp': last_bi.amp()}
        let mut features = Features::with_divergence_rate(divergence_rate);
        features.add_feat("bsp1_bi_amp", last_bi.amp(ctx));

        // Document phase 3: promote extreme BI T1P after the ordinary checks,
        // so a missing ZS does not block downstream BSP2/BSP3 candidates.
        if last_bi.has_extreme_klc(ctx) || pre_bi.has_extreme_klc(ctx) {
            is_target_bsp = true;
        }

        // 添加买卖点
        // Python: self.add_bs(bs_type=BSP_TYPE.T1P, bi=last_bi, relate_bsp1=None, is_target_bsp=is_target_bsp, feature_dict=feature_dict)
        self.add_bs(
            ctx,
            BSPointType::T1P,
            seg.end_element_id,
            None,
            is_target_bsp,
            Some(features),
        )?;

        Ok(())
    }

    /// 计算二类买卖点，对应Python的cal_seg_bs2point方法
    /// Python: def cal_seg_bs2point(self, seg_list: CSegListComm[LINE_TYPE], bi_list: LINE_LIST_TYPE):
    fn cal_seg_bs2point(&mut self, ctx: &mut AnalysisCore) -> Result<()> {
        // 获取段索引的范围
        let (start, end) = {
            let segs = T::get_seg_list(ctx);
            let start = self.last_sure_seg_idx as usize;
            let end = segs.len();
            (start, end)
        };

        // 遍历所有需要计算的段
        for i in start..end {
            // 判断是否需要处理此段 - 在独立作用域中
            let should_process = {
                // 检查索引是否有效
                let segs = T::get_seg_list(ctx);
                if i >= segs.len() {
                    false
                } else {
                    let seg = &segs[i];

                    // 检查是否需要计算
                    let needs_cal = self.seg_need_cal(ctx, i)?;
                    if !needs_cal {
                        false
                    } else {
                        // 获取配置并检查是否支持二类买卖点
                        let config = self.config.get_bs_config(seg.is_down());
                        config.target_types.contains(&BSPointType::T2)
                            || config.target_types.contains(&BSPointType::T2S)
                    }
                }
            };

            if !should_process {
                continue;
            }

            // 在新作用域中获取段引用并处理
            self.treat_bsp2(ctx, i)?;
        }

        Ok(())
    }

    /// 处理二类买卖点，对应Python的treat_bsp2方法
    /// Python: def treat_bsp2(self, seg: CSeg, seg_list: CSegListComm[LINE_TYPE], bi_list: LINE_LIST_TYPE):
    fn treat_bsp2(&mut self, ctx: &mut AnalysisCore, seg_idx: usize) -> Result<()> {
        // 预先收集所有需要的数据
        let data = {
            // 获取当前段
            let seg = &T::get_seg_list(ctx)[seg_idx];
            let elements = T::get_element_list(ctx);
            let segs = T::get_seg_list(ctx);

            // 初始化变量
            let (bsp_conf, bsp1_bi_id, real_bsp1, break_bi_id, bsp2_bi_id) = if segs.len() > 1 {
                let bsp_conf = self.config.get_bs_config(seg.is_down());
                let bsp1_bi_id = seg.end_element_id;
                let real_bsp1 = self.t1_element_for(bsp1_bi_id);

                if bsp1_bi_id + 2 >= elements.len() {
                    return Ok(());
                }

                let break_bi_id = bsp1_bi_id + 1;
                let bsp2_bi_id = bsp1_bi_id + 2;

                (
                    bsp_conf,
                    Some(bsp1_bi_id),
                    real_bsp1,
                    break_bi_id,
                    bsp2_bi_id,
                )
            } else {
                let bsp_conf = self.config.get_bs_config(seg.is_up());

                if elements.len() <= 1 {
                    return Ok(());
                }

                let bsp2_bi_id = 1;
                let break_bi_id = 0;

                (bsp_conf, None, None, break_bi_id, bsp2_bi_id)
            };

            // 检查是否应该继续
            if bsp_conf.bsp2_follow_1
                && (bsp1_bi_id.is_none() || bsp1_bi_id.is_some_and(|id| !self.has_bsp(id)))
            {
                return Ok(());
            }

            // 收集元素数据
            let break_bi = &elements[break_bi_id];
            let bsp2_bi = &elements[bsp2_bi_id];

            let break_bi_amp = break_bi.amp(ctx);
            let bsp2_bi_amp = bsp2_bi.amp(ctx);
            let retrace_rate = bsp2_bi_amp / break_bi_amp;
            let bsp2_flag = retrace_rate <= bsp_conf.max_bs2_rate;

            // 获取二类买卖点数据
            let should_add_bsp2 = bsp2_flag;
            let should_early_return = !bsp2_flag && bsp_conf.bsp2s_follow_2;
            let bsp2_features = if should_add_bsp2 {
                let mut features = Features::default();
                features.add_feat("bsp2_retrace_rate", retrace_rate);
                features.add_feat("bsp2_break_bi_amp", break_bi_amp);
                features.add_feat("bsp2_bi_amp", bsp2_bi_amp);
                Some(features)
            } else {
                None
            };

            // 获取是否支持次二类买卖点
            let should_process_bsp2s = if !should_early_return {
                self.config
                    .get_bs_config(seg.is_down())
                    .target_types
                    .contains(&BSPointType::T2S)
            } else {
                false
            };

            // 收集进行处理所需的所有数据
            (
                should_add_bsp2,
                should_early_return,
                should_process_bsp2s,
                bsp2_bi_id,
                real_bsp1,
                break_bi_id,
                bsp2_features,
            )
        };

        // 解构收集的数据
        let (
            should_add_bsp2,
            should_early_return,
            should_process_bsp2s,
            bsp2_bi_id,
            real_bsp1,
            break_bi_id,
            bsp2_features,
        ) = data;

        // 处理二类买卖点
        if should_add_bsp2 {
            self.add_bs(
                ctx,
                BSPointType::T2,
                bsp2_bi_id,
                real_bsp1,
                true,
                bsp2_features,
            )?;
        } else if should_early_return {
            return Ok(());
        }

        // 处理次二类买卖点
        if should_process_bsp2s {
            self.treat_bsp2s(ctx, bsp2_bi_id, break_bi_id, real_bsp1)?;
        }

        Ok(())
    }

    /// 处理次二类买卖点，对应Python的treat_bsp2s方法
    /// Python: def treat_bsp2s(self, seg_list: CSegListComm, bi_list: LINE_LIST_TYPE, bsp2_bi: LINE_TYPE, break_bi: LINE_TYPE, real_bsp1: Optional[CBS_Point], BSP_CONF: CPointConfig):
    fn treat_bsp2s(
        &mut self,
        ctx: &mut AnalysisCore,
        bsp2_bi_idx: usize,
        break_bi_idx: usize,
        real_bsp1: Option<usize>,
    ) -> Result<()> {
        // 收集所需数据，避免借用冲突
        let data = {
            let elements = T::get_element_list(ctx);
            let bsp2_bi = &elements[bsp2_bi_idx];

            let bsp_conf = self.config.get_bs_config(bsp2_bi.is_down());
            let max_bsp2s_lv = bsp_conf.max_bsp2s_lv;
            let max_bs2_rate = bsp_conf.max_bs2_rate;
            let bsp2_bi_seg_idx = bsp2_bi.get_seg_idx();
            let elements_len = elements.len();
            let segs_len = T::get_seg_list(ctx).len();

            (
                max_bsp2s_lv,
                max_bs2_rate,
                bsp2_bi_idx,
                bsp2_bi_seg_idx,
                elements_len,
                segs_len,
            )
        };

        let (
            max_bsp2s_lv,
            max_bs2_rate,
            current_bsp2_bi_idx,
            bsp2_bi_seg_idx,
            elements_len,
            segs_len,
        ) = data;

        // Python: bias = 2
        let mut bias = 2;

        // Python: _low, _high = None, None
        let mut _low: Option<f64> = None;
        let mut _high: Option<f64> = None;

        // 主循环处理次二类买卖点
        // Python: while bsp2_bi.idx + bias < len(bi_list):
        while current_bsp2_bi_idx + bias < elements_len {
            // 每次迭代开始时收集当前所需数据
            let current_loop_data = {
                let elements = T::get_element_list(ctx);
                let segs = T::get_seg_list(ctx);

                let bsp2_bi_ref = &elements[current_bsp2_bi_idx];
                let break_bi_ref = &elements[break_bi_idx];

                // Python: bsp2s_bi = bi_list[bsp2_bi.idx + bias]
                let bsp2s_bi = &elements[current_bsp2_bi_idx + bias];

                let bsp2s_bi_seg_idx = bsp2s_bi.get_seg_idx();

                // 从元素中提取所有需要的信息
                let bsp2s_low = bsp2s_bi.low(ctx);
                let bsp2s_high = bsp2s_bi.high(ctx);

                let bsp2_low = bsp2_bi_ref.low(ctx);
                let bsp2_high = bsp2_bi_ref.high(ctx);

                // 检查段是否确定
                let is_bsp2_seg_sure = if let Some(idx) = bsp2_bi_seg_idx {
                    if idx < segs.len() {
                        segs[idx].is_sure()
                    } else {
                        false
                    }
                } else {
                    false
                };

                (
                    bsp2s_bi,
                    break_bi_ref,
                    bsp2s_bi_seg_idx,
                    bsp2_low,
                    bsp2_high,
                    bsp2s_low,
                    bsp2s_high,
                    is_bsp2_seg_sure,
                )
            };

            let (
                bsp2s_bi_ref,
                break_bi_ref,
                bsp2s_current_seg_idx,
                bsp2_low,
                bsp2_high,
                bsp2s_low,
                bsp2s_high,
                is_bsp2_seg_sure,
            ) = current_loop_data;

            // Python: if BSP_CONF.max_bsp2s_lv is not None and bias/2 > BSP_CONF.max_bsp2s_lv:
            // Python:     break
            if let Some(max_level) = max_bsp2s_lv {
                if bias / 2 > max_level {
                    break;
                }
            }

            // Python 在这里 assert 两个 seg_idx 都非空；生产路径用停止扫描避免生成
            // Python 不会产生的 T2S。
            if should_stop_bsp2s_scan_for_seg_idx(
                bsp2s_current_seg_idx,
                bsp2_bi_seg_idx,
                segs_len,
                is_bsp2_seg_sure,
            ) {
                break;
            }

            // Python: if bias == 2:
            if bias == 2 {
                // Python: if not has_overlap(bsp2_bi._low(), bsp2_bi._high(), bsp2s_bi._low(), bsp2s_bi._high()):
                // Python:     break
                let has_overlap_result =
                    has_overlap(bsp2_low, bsp2_high, bsp2s_low, bsp2s_high, false);

                if !has_overlap_result {
                    break;
                }

                // Python: _low = max([bsp2_bi._low(), bsp2s_bi._low()])
                // Python: _high = min([bsp2_bi._high(), bsp2s_bi._high()])
                _low = Some(bsp2_low.max(bsp2s_low));
                _high = Some(bsp2_high.min(bsp2s_high));
            }
            // Python: elif not has_overlap(_low, _high, bsp2s_bi._low(), bsp2s_bi._high()):
            // Python:     break
            else if let (Some(l), Some(h)) = (_low, _high) {
                let has_overlap_result = has_overlap(l, h, bsp2s_low, bsp2s_high, false);

                if !has_overlap_result {
                    break;
                }
            }

            // Python: if bsp2s_break_bsp1(bsp2s_bi, break_bi):
            // Python:     break
            let bsp2s_break_result = bsp2s_break_bsp1(ctx, bsp2s_bi_ref, break_bi_ref);

            if bsp2s_break_result {
                break;
            }

            // Python: retrace_rate = abs(bsp2s_bi.get_end_val()-break_bi.get_end_val())/break_bi.amp()
            let break_bi_amp = break_bi_ref.amp(ctx);
            let retrace_rate = (bsp2s_bi_ref.get_end_val(ctx) - break_bi_ref.get_end_val(ctx))
                .abs()
                / break_bi_amp;

            // Python: if retrace_rate > BSP_CONF.max_bs2_rate:
            // Python:     break
            if retrace_rate > max_bs2_rate {
                break;
            }

            let mut features = Features::default();
            features.add_feat("bsp2s_retrace_rate", retrace_rate);
            features.add_feat("bsp2s_break_bi_amp", break_bi_amp);
            features.add_feat("bsp2s_bi_amp", bsp2s_bi_ref.amp(ctx));
            features.add_feat("bsp2s_lv", bias as f64 / 2.0);

            self.add_bs(
                ctx,
                BSPointType::T2S,
                current_bsp2_bi_idx + bias,
                real_bsp1,
                true,
                Some(features),
            )?;

            // Python: bias += 2
            bias += 2;
        }

        Ok(())
    }

    /// 计算三类买卖点，对应Python的cal_seg_bs3point方法
    /// Python: def cal_seg_bs3point(self, seg_list: CSegListComm[LINE_TYPE], bi_list: LINE_LIST_TYPE):
    fn cal_seg_bs3point(&mut self, ctx: &mut AnalysisCore) -> Result<()> {
        // 获取范围和基本配置
        let range_data = {
            let segs = T::get_seg_list(ctx);
            let start = self.last_sure_seg_idx as usize;
            let end = segs.len();
            (start, end)
        };

        let (start, end) = range_data;

        // 遍历所有需要计算的段
        for seg_idx in start..end {
            // 收集处理信息但不立即处理
            let task_data = {
                let segs = T::get_seg_list(ctx);
                if seg_idx >= segs.len() {
                    continue; // Should not happen with loop bounds but good for safety
                }

                let seg = &segs[seg_idx];

                // 检查是否需要计算
                if !self.seg_need_cal(ctx, seg_idx)? {
                    continue;
                }

                // 获取配置
                let config = self.config.get_bs_config(seg.is_down());

                // 检查配置是否支持三类买卖点
                if !config.target_types.contains(&BSPointType::T3A)
                    && !config.target_types.contains(&BSPointType::T3B)
                {
                    continue;
                }

                // 区分是否有前序段
                if segs.len() > 1 {
                    let bsp1_bi_idx = seg.end_element_id;
                    let real_bsp1 = self.t1_element_for(bsp1_bi_idx);
                    let next_seg_idx = seg.id + 1;
                    let next_seg_storage_idx = seg.next_idx();

                    // 检查是否符合三类买卖点的前提条件
                    let bsp_conf = self.config.get_bs_config(seg.is_down()).clone();
                    if bsp_conf.bsp3_follow_1 && !self.has_bsp(bsp1_bi_idx) {
                        continue;
                    }

                    Some((
                        true,
                        bsp1_bi_idx,
                        real_bsp1,
                        next_seg_idx,
                        next_seg_storage_idx,
                        bsp_conf,
                    ))
                } else {
                    let next_seg_idx = seg.id;

                    // 检查是否符合三类买卖点的前提条件
                    let bsp_conf = self.config.get_bs_config(seg.is_up()).clone();
                    if bsp_conf.bsp3_follow_1 {
                        continue;
                    }

                    Some((
                        false,
                        usize::MAX,
                        None,
                        next_seg_idx,
                        Some(seg_idx),
                        bsp_conf,
                    )) // Use usize::MAX as sentinel for no bsp1_bi_idx
                }
            };

            // 如果没有收集到有效数据，继续下一个循环
            if let Some((
                has_bsp1,
                bsp1_idx,
                real_bsp1_opt,
                next_seg_idx,
                next_seg_storage_idx,
                bsp_conf,
            )) = task_data
            {
                // 处理"后方"的三类买卖点
                if let Some(next_storage_idx) = next_seg_storage_idx {
                    self.treat_bsp3_after(
                        ctx,
                        next_storage_idx,
                        next_seg_idx,
                        bsp_conf.clone(),
                        real_bsp1_opt,
                        bsp1_idx,
                    )?;
                }

                // 处理"前方"的三类买卖点
                if has_bsp1 {
                    // Ensure bsp1_idx is valid before calling
                    if bsp1_idx != usize::MAX {
                        self.treat_bsp3_before(
                            ctx,
                            seg_idx,
                            next_seg_storage_idx,
                            next_seg_idx,
                            bsp1_idx,
                            real_bsp1_opt,
                            bsp_conf,
                        )?;
                    }
                }
            }
        }

        Ok(())
    }

    /// 处理三类买卖点（后方），对应Python的treat_bsp3_after方法
    /// Python: def treat_bsp3_after(self, seg_list: CSegListComm[LINE_TYPE], next_seg: CSeg[LINE_TYPE], BSP_CONF: CPointConfig, bi_list: LINE_LIST_TYPE, real_bsp1, bsp1_bi_idx, next_seg_idx):
    fn treat_bsp3_after(
        &mut self,
        ctx: &mut AnalysisCore,
        next_seg_storage_idx: usize,
        next_seg_idx_param: usize,
        bsp_conf: CPointConfig,
        real_bsp1: Option<usize>,
        bsp1_bi_idx: usize,
    ) -> Result<()> {
        let segs = T::get_seg_list(ctx);
        if next_seg_storage_idx >= segs.len() {
            return Ok(());
        }
        let next_seg = &segs[next_seg_storage_idx];
        let multi_zs_list = next_seg.get_multi_bi_zs_list(ctx);
        if multi_zs_list.is_empty() {
            return Ok(());
        }

        if bsp_conf.strict_bsp3 {
            if bsp1_bi_idx == usize::MAX {
                return Ok(());
            }
            let first_zs = multi_zs_list[0];
            let bi_in_id = match first_zs.get_bi_in() {
                Ok(id) => id,
                Err(_) => return Ok(()),
            };
            if bi_in_id != bsp1_bi_idx + 1 {
                return Ok(());
            }
        }

        let bsp3a_max_zs_cnt = self
            .config
            .get_bs_config(next_seg.is_down())
            .bsp3a_max_zs_cnt;

        let elements = T::get_element_list(ctx);
        let seg_list_len = segs.len();
        let has_future_seg = if seg_list_len > 2 {
            next_seg_idx_param < seg_list_len - 2
        } else {
            false
        };

        for (zs_idx, zs) in multi_zs_list.iter().enumerate() {
            if zs_idx >= bsp3a_max_zs_cnt {
                break;
            }

            let bi_out_id = match zs.bi_out_id {
                Some(id) => id,
                None => break,
            };

            if bi_out_id + 1 >= elements.len() {
                break;
            }

            let bsp3_bi_idx = bi_out_id + 1;
            let bsp3_bi = &elements[bsp3_bi_idx];

            match bsp3_bi.get_parent_seg_idx() {
                Some(parent_idx) => {
                    if parent_idx != next_seg.id
                        && parent_idx < seg_list_len
                        && segs[parent_idx].element_list.len() >= 3
                    {
                        break;
                    }
                }
                None => {
                    if next_seg.id != seg_list_len.saturating_sub(1) {
                        break;
                    }
                }
            }

            if bsp3_bi.dir() == next_seg.dir {
                break;
            }

            if bsp3_bi.get_seg_idx() != Some(next_seg_idx_param) && has_future_seg {
                break;
            }

            if bsp3_back2zs(ctx, bsp3_bi, zs) {
                continue;
            }

            if bsp_conf.bsp3_peak && !bsp3_break_zspeak(ctx, bsp3_bi, zs) {
                continue;
            }

            let mut features = Features::default();
            features.add_feat("bsp3_zs_height", (zs.high - zs.low) / zs.low);
            features.add_feat("bsp3_bi_amp", bsp3_bi.amp(ctx));

            self.add_bs(
                ctx,
                BSPointType::T3A,
                bsp3_bi_idx,
                real_bsp1,
                true,
                Some(features),
            )?;
        }

        Ok(())
    }

    /// 处理三类买卖点（前方），对应Python的treat_bsp3_before方法
    /// Python: def treat_bsp3_before(self, seg_list: CSegListComm[LINE_TYPE], seg: CSeg[LINE_TYPE], next_seg: Optional[CSeg[LINE_TYPE]], bsp1_bi: Optional[LINE_TYPE], BSP_CONF: CPointConfig, bi_list: LINE_LIST_TYPE, real_bsp1, next_seg_idx):
    fn treat_bsp3_before(
        &mut self,
        ctx: &mut AnalysisCore,
        seg_idx_param: usize, // Renamed
        next_seg_storage_idx: Option<usize>,
        next_seg_idx_param: usize, // Renamed
        bsp1_bi_idx: usize,
        real_bsp1: Option<usize>,
        bsp_conf: CPointConfig,
    ) -> Result<()> {
        if bsp1_bi_idx == usize::MAX {
            return Ok(());
        } // Guard against invalid bsp1_bi_idx

        // 收集处理所需数据
        let bsp3_data = {
            let segs = T::get_seg_list(ctx);
            let zs_list_ref = T::get_zs_list(ctx); // Get zs_list once
            if seg_idx_param >= segs.len() {
                return Ok(());
            } // Bounds check
            let seg = &segs[seg_idx_param];

            // 获取最后的多笔中枢
            let cmp_zs = seg.get_final_multi_bi_zs(ctx);
            if cmp_zs.is_none() {
                return Ok(());
            }

            let cmp_zs = cmp_zs.unwrap();

            // 检查严格三类买卖点条件
            if bsp_conf.strict_bsp3
                && (cmp_zs.bi_out_id.is_none() || cmp_zs.bi_out_id.unwrap() != bsp1_bi_idx)
            {
                return Ok(());
            }

            // 计算结束笔索引
            let end_bi_idx = cal_bsp3_bi_end_idx(ctx, next_seg_storage_idx, segs, zs_list_ref);

            (cmp_zs, end_bi_idx, next_seg_idx_param) // Pass next_seg_idx_param which is valid
        };

        let (cmp_zs, end_bi_idx, current_next_seg_idx) = bsp3_data; // Renamed

        // 遍历查找符合条件的三类买卖点
        let start_idx = bsp1_bi_idx + 2;
        let mut current_idx = start_idx;

        // 收集一个合适的三类买卖点索引
        let mut valid_bsp3 = None;

        {
            let elements = T::get_element_list(ctx);
            let segs = T::get_seg_list(ctx);

            while current_idx < elements.len() {
                // 检查索引是否在范围内
                if current_idx > end_bi_idx {
                    break;
                }

                let bsp3_bi = &elements[current_idx];

                // Python 在这里 assert seg_idx 非空；生产路径用停止扫描避免生成
                // Python 不会产生的 T3B。
                if should_stop_bsp3_before_scan_for_seg_idx(
                    bsp3_bi.get_seg_idx(),
                    current_next_seg_idx,
                    segs.len(),
                ) {
                    break;
                }

                // 检查是否回到中枢
                if bsp3_back2zs(ctx, bsp3_bi, cmp_zs) {
                    // 继续查找下一个候选
                    current_idx += 2;
                    continue;
                }

                // 找到有效的索引
                let mut features = Features::default();
                features.add_feat("bsp3_zs_height", (cmp_zs.high - cmp_zs.low) / cmp_zs.low);
                features.add_feat("bsp3_bi_amp", bsp3_bi.amp(ctx));
                valid_bsp3 = Some((current_idx, features));
                break;
            }
        }

        // 如果找到有效的三类买卖点，添加它
        if let Some((idx, features)) = valid_bsp3 {
            self.add_bs(ctx, BSPointType::T3B, idx, real_bsp1, true, Some(features))?;
        }

        Ok(())
    }
}

#[inline]
fn should_stop_bsp2s_scan_for_seg_idx(
    candidate_seg_idx: Option<usize>,
    source_seg_idx: Option<usize>,
    segs_len: usize,
    source_seg_is_sure: bool,
) -> bool {
    let (Some(candidate_seg_idx), Some(source_seg_idx)) = (candidate_seg_idx, source_seg_idx)
    else {
        return true;
    };

    candidate_seg_idx != source_seg_idx
        && (candidate_seg_idx < segs_len.saturating_sub(1)
            || candidate_seg_idx.saturating_sub(source_seg_idx) >= 2
            || source_seg_is_sure)
}

#[inline]
fn should_stop_bsp3_before_scan_for_seg_idx(
    candidate_seg_idx: Option<usize>,
    next_seg_idx: usize,
    segs_len: usize,
) -> bool {
    let Some(candidate_seg_idx) = candidate_seg_idx else {
        return true;
    };

    candidate_seg_idx != next_seg_idx && candidate_seg_idx < segs_len.saturating_sub(1)
}

// Python: def bsp2s_break_bsp1(bsp2s_bi: LINE_TYPE, bsp2_break_bi: LINE_TYPE) -> bool:
// Python:     return (bsp2s_bi.is_down() and bsp2s_bi._low() < bsp2_break_bi._low()) or \
// Python:            (bsp2s_bi.is_up() and bsp2s_bi._high() > bsp2_break_bi._high())
fn bsp2s_break_bsp1<E: Element + ElementProvider + std::fmt::Debug>(
    ctx: &AnalysisCore,
    bsp2s_bi: &E,
    bsp2_break_bi: &E,
) -> bool {
    (bsp2s_bi.is_down() && bsp2s_bi.low(ctx) < bsp2_break_bi.low(ctx))
        || (bsp2s_bi.is_up() && bsp2s_bi.high(ctx) > bsp2_break_bi.high(ctx))
}

// Python: def bsp3_back2zs(bsp3_bi: LINE_TYPE, zs: CZS) -> bool:
// Python:     return (bsp3_bi.is_down() and bsp3_bi._low() < zs.high) or (bsp3_bi.is_up() and bsp3_bi._high() > zs.low)
fn bsp3_back2zs<
    E: Element + ElementProvider + std::fmt::Debug,
    ZST: Element + ZSProvider + std::fmt::Debug,
>(
    ctx: &AnalysisCore,
    bsp3_bi: &E,
    zs: &CZS<ZST>,
) -> bool {
    (bsp3_bi.is_down() && bsp3_bi.low(ctx) < zs.high)
        || (bsp3_bi.is_up() && bsp3_bi.high(ctx) > zs.low)
}

// Python: def bsp3_break_zspeak(bsp3_bi: LINE_TYPE, zs: CZS) -> bool:
// Python:     return (bsp3_bi.is_down() and bsp3_bi._high() >= zs.peak_high) or (bsp3_bi.is_up() and bsp3_bi._low() <= zs.peak_low)
fn bsp3_break_zspeak<
    E: Element + ElementProvider + std::fmt::Debug,
    ZST: Element + ZSProvider + std::fmt::Debug,
>(
    ctx: &AnalysisCore,
    bsp3_bi: &E,
    zs: &CZS<ZST>,
) -> bool {
    (bsp3_bi.is_down() && bsp3_bi.high(ctx) >= zs.peak_high)
        || (bsp3_bi.is_up() && bsp3_bi.low(ctx) <= zs.peak_low)
}

// Python: def cal_bsp3_bi_end_idx(seg: Optional[CSeg[LINE_TYPE]]):
// Python:     if not seg:
// Python:         return float("inf")
// Python:     if seg.get_multi_bi_zs_cnt() == 0 and seg.next is None:
// Python:         return float("inf")
// Python:     end_bi_idx = seg.end_bi.idx-1
// Python:     for zs in seg.zs_lst:
// Python:         if zs.is_one_bi_zs():
// Python:             continue
// Python:         if zs.bi_out is not None:
// Python:             end_bi_idx = zs.bi_out.idx
// Python:             break
// Python:     return end_bi_idx
fn cal_bsp3_bi_end_idx<
    E: Element + ElementProvider + SegProvider + ZSProvider + std::fmt::Debug,
>(
    ctx: &AnalysisCore,
    seg_idx_opt: Option<usize>,
    segs: &[CSeg<E>],
    zs_list: &[CZS<E>],
) -> usize {
    if seg_idx_opt.is_none() {
        return usize::MAX;
    }
    let seg_idx = seg_idx_opt.unwrap();
    if seg_idx >= segs.len() {
        // 应该不会发生，但作为保护
        return usize::MAX;
    }

    let seg = &segs[seg_idx];
    let next_seg_exists = seg.next_idx().is_some();

    if seg.get_multi_bi_zs_cnt(ctx) == 0 && !next_seg_exists {
        return usize::MAX;
    }

    let mut end_bi_idx = seg.end_element_id.saturating_sub(1); // Python: seg.end_bi.idx-1

    for &zs_idx_in_seg in &seg.zs_lst {
        if zs_idx_in_seg >= zs_list.len() {
            continue;
        }
        let zs = &zs_list[zs_idx_in_seg];
        if zs.is_one_bi_zs(ctx) {
            continue;
        }
        if let Some(bi_out_id) = zs.bi_out_id {
            end_bi_idx = bi_out_id;
            break;
        }
    }
    end_bi_idx
}

impl<T> CBSPointList<T>
where
    T: Element + ElementProvider + SegProvider + ZSProvider + std::fmt::Debug,
{
    /// 返回最后稳定位置。
    #[inline]
    pub fn last_sure_pos(&self) -> i32 {
        self.last_sure_pos
    }

    /// 返回最后稳定线段索引。
    #[inline]
    pub fn last_sure_seg_idx(&self) -> i32 {
        self.last_sure_seg_idx
    }

    /// 兼容新快照框架的状态版本号（当前旧风格实现统一返回 0）。
    #[inline]
    pub fn state_version(&self) -> u64 {
        0
    }

    /// 返回最新一条买卖点快照。
    pub fn latest_info(&self) -> Option<BspInfo> {
        // 最新 BSP 在元素索引上最靠后；倒序扫描避免为了读取一条记录遍历并构造全量列表。
        self.element_index.iter().rev().find_map(|slot_opt| {
            slot_opt.and_then(|slot_id| {
                self.arena
                    .get(slot_id)
                    .map(|slot| BspInfo::from(&slot.point))
            })
        })
    }

    /// 按元素索引查询当前主 BSP 结果。
    ///
    /// 业务语义：返回当前 element 在 pychan `bsp_store_flat_dict` 主结果表中的买卖点。
    /// Python 对应：`bs_point_lst.bsp_store_flat_dict.get(bi.idx)` / `seg_bs_point_lst.bsp_store_flat_dict.get(seg.idx)`。
    /// 如果同一 element 还存在仅供 `relate_bsp1` 使用的隐藏 `T1/T1P`，这里不会返回它。
    pub fn stored_info_for_element(&self, element_idx: usize) -> Option<BspInfo> {
        self.element_index
            .get(element_idx)
            .and_then(|slot| *slot)
            .and_then(|slot_id| self.arena.get(slot_id))
            .map(|slot| BspInfo::from(&slot.point))
    }

    /// 按元素索引查询当前“一类买卖点”。
    ///
    /// 业务语义：返回当前 element 上可作为一类锚点使用的 `T1/T1P`。
    /// Python 对应：`bs_point_lst.bsp1_dict.get(bi.idx)` / `seg_bs_point_lst.bsp1_dict.get(seg.idx)`。
    /// 它不会退化成主结果表查询，因此即便同一 element 的主结果槽位是 `T2S/T3`，
    /// 仍然可能在这里拿到隐藏的 `T1/T1P`。
    pub fn bsp1_info_for_element(&self, element_idx: usize) -> Option<BspInfo> {
        self.relation_t1_info_for_element(element_idx)
    }

    /// 从 2/3 类买卖点快照直接读取其关联的一类买卖点。
    ///
    /// 业务语义：读取 `T2/T2S/T3A/T3B` 当前挂接的那条一类锚点。
    /// Python 对应：`bsp.relate_bsp1`。
    /// 关联的一类点可能只是为 `relate_bsp1` 保留的非目标 T1/T1P，
    /// 因此这里必须读取 `t1_lookup`，不能退化成目标买卖点列表查询。
    pub fn related_bsp1_info(&self, info: &BspInfo) -> Option<BspInfo> {
        let relate_element = info.relate_bsp1_element?;
        self.relation_t1_info_for_element(relate_element)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CBi, CKLine, KLineUnit,
        common::{CFreq, FxType, KLineCombineDir, KLineType},
    };

    fn test_klu(idx: usize, high: f64, low: f64) -> KLineUnit {
        KLineUnit::new(
            idx,
            CFreq::from_kl_type(KLineType::Min1),
            idx as i64,
            (high + low) / 2.0,
            high,
            low,
            (high + low) / 2.0,
            None,
            true,
        )
        .expect("valid KLU")
    }

    fn build_bi_context_with_seg_indices(seg_indices: &[Option<usize>]) -> AnalysisCore {
        let mut ctx = AnalysisCore {
            klus: (0..seg_indices.len() * 2)
                .map(|idx| test_klu(idx, 20.0 + idx as f64, 10.0))
                .collect(),
            ..AnalysisCore::default()
        };

        for idx in 0..ctx.klus.len() {
            ctx.klus[idx].parent_klc_idx = Some(idx);
            let mut klc = CKLine::new(idx, &ctx.klus[idx], KLineCombineDir::Up);
            klc.fx_type = if idx % 2 == 0 {
                FxType::Bottom
            } else {
                FxType::Top
            };
            ctx.klcs.push(klc);
        }

        for (idx, seg_idx) in seg_indices.iter().copied().enumerate() {
            let mut bi =
                CBi::new(idx, &ctx.klcs[idx * 2], &ctx.klcs[idx * 2 + 1], true).expect("valid BI");
            bi.seg_idx = seg_idx;
            ctx.bis.push(bi);
        }

        ctx
    }

    #[test]
    fn anchor_export_preserves_main_points_and_resolves_hidden_t1() {
        let mut list: CBSPointList<CBi> = CBSPointList::new(BSPointConfig::default());
        let hidden = CBSPoint::new(3, true, BSPointType::T1, None, Features::default());
        list.insert_t1_only_point(hidden);
        let mut target = CBSPoint::new(5, true, BSPointType::T2, Some(3), Features::default());
        target.mark_target();
        list.insert_point(target);
        let before = list.ordered_infos();
        let exported: Vec<_> = list.iter_ordered_infos_with_t1_anchors().collect();
        assert_eq!(
            exported.iter().map(|p| p.element).collect::<Vec<_>>(),
            vec![3, 5]
        );
        assert!(!exported[0].is_target);
        assert!(exported[0].types.contains_t1_like());
        assert_eq!(
            exported
                .into_iter()
                .filter(|p| p.is_target)
                .collect::<Vec<_>>(),
            before
        );
        assert_eq!(list.ordered_infos(), before);
    }

    #[test]
    fn anchor_export_retains_distinct_t1_and_target_at_same_element() {
        let mut list: CBSPointList<CBi> = CBSPointList::new(BSPointConfig::default());
        list.insert_t1_only_point(CBSPoint::new(
            3,
            true,
            BSPointType::T1,
            None,
            Features::default(),
        ));
        let mut visible = CBSPoint::new(3, true, BSPointType::T2S, None, Features::default());
        visible.mark_target();
        list.insert_point(visible);
        let mut follower = CBSPoint::new(5, true, BSPointType::T2, Some(3), Features::default());
        follower.mark_target();
        list.insert_point(follower);
        let before = list.ordered_infos();
        let exported: Vec<_> = list.iter_ordered_infos_with_t1_anchors().collect();
        assert_eq!(exported.len(), 3);
        let anchor = exported
            .iter()
            .find(|p| p.element == 3 && p.types.contains_t1_like())
            .unwrap();
        assert!(!anchor.is_target);
        assert_eq!(list.related_bsp1_info(&exported[2]).unwrap(), *anchor);
        assert_eq!(
            exported
                .into_iter()
                .filter(|p| p.is_target)
                .collect::<Vec<_>>(),
            before
        );
    }

    #[test]
    fn anchor_export_deduplicates_shared_target_t1_slot() {
        let mut list: CBSPointList<CBi> = CBSPointList::new(BSPointConfig::default());
        let mut target = CBSPoint::new(3, true, BSPointType::T1, None, Features::default());
        target.mark_target();
        list.insert_point(target);
        assert_eq!(
            list.iter_ordered_infos_with_t1_anchors()
                .collect::<Vec<_>>(),
            list.ordered_infos()
        );
    }

    #[test]
    fn bsp1_info_for_element_resolves_t1_only_relation_targets() {
        let mut list: CBSPointList<crate::CBi> = CBSPointList::new(BSPointConfig::default());

        let t1_only = CBSPoint::new(3, true, BSPointType::T1, None, Features::default());
        list.insert_t1_only_point(t1_only);

        let mut t2 = CBSPoint::new(5, true, BSPointType::T2, Some(3), Features::default());
        t2.mark_target();
        list.insert_point(t2);

        let target = list
            .stored_info_for_element(5)
            .expect("target BSP should exist");
        let related = list
            .related_bsp1_info(&target)
            .expect("related T1-only BSP should resolve");
        assert_eq!(related.element, 3);
        assert!(related.types.contains(&BSPointType::T1));

        let by_element = list
            .bsp1_info_for_element(3)
            .expect("relation lookup should include T1-only BSPs");
        assert_eq!(by_element.element, 3);
        assert!(by_element.types.contains(&BSPointType::T1));
    }

    #[test]
    fn rebuilding_t1_after_tail_clear_matches_pychan_single_t1_semantics() {
        let mut list: CBSPointList<crate::CBi> = CBSPointList::new(BSPointConfig::default());

        let mut merged = CBSPoint::new(226, false, BSPointType::T1, None, Features::default());
        merged.klu_idx = 4464;
        merged.mark_target();
        merged.add_type(BSPointType::T2S);
        let slot_id = list.insert_point(merged);

        // pychan 在 clear_store_end 后会直接删除尾部点；若后续重算只产出 T1，
        // 新槽位就不应继承已被删除的 T2S 历史。
        list.remove_slot(slot_id);

        let mut rebuilt = CBSPoint::new(226, false, BSPointType::T1, None, Features::default());
        rebuilt.klu_idx = 4464;
        rebuilt.mark_target();
        list.insert_point(rebuilt);

        let info = list
            .stored_info_for_element(226)
            .expect("rebuilt BSP should exist");
        assert!(info.types.contains(&BSPointType::T1));
        assert!(!info.types.contains(&BSPointType::T2S));
    }

    #[test]
    fn merging_t1_into_existing_target_slot_registers_t1_lookup() {
        let mut list: CBSPointList<crate::CBi> = CBSPointList::new(BSPointConfig::default());

        let mut existing = CBSPoint::new(3, true, BSPointType::T2, None, Features::default());
        existing.mark_target();
        let slot_id = list.insert_point(existing);

        assert_eq!(list.t1_element_for(3), None);

        let merged = list.merge_existing_target_slot(slot_id, 3, true, BSPointType::T1, None, None);
        assert!(merged, "已有目标槽位应成功合并 T1");
        assert_eq!(list.t1_element_for(3), Some(3));
        assert_eq!(list.t1_lookup.get(3).and_then(|slot| *slot), Some(slot_id));
        assert_eq!(list.t1_index.len(), 1, "重复注册不应污染 t1_index");

        let mut follower = CBSPoint::new(
            5,
            true,
            BSPointType::T2,
            list.t1_element_for(3),
            Features::default(),
        );
        follower.mark_target();
        list.insert_point(follower);

        let follower_info = list.stored_info_for_element(5).expect("后续 T2 应存在");
        assert_eq!(follower_info.relate_bsp1_element, Some(3));

        let related = list
            .related_bsp1_info(&follower_info)
            .expect("后续 T2 应能解析到关联 T1");
        assert_eq!(related.element, 3);
        assert!(related.types.contains(&BSPointType::T1));
    }

    #[test]
    fn stored_info_for_element_prefers_store_slot_over_hidden_t1_relation_slot() {
        let mut list: CBSPointList<crate::CBi> = CBSPointList::new(BSPointConfig::default());

        let hidden_t1 = CBSPoint::new(3, true, BSPointType::T1, None, Features::default());
        list.insert_t1_only_point(hidden_t1);

        let mut visible_target =
            CBSPoint::new(3, true, BSPointType::T2S, None, Features::default());
        visible_target.mark_target();
        list.insert_point(visible_target);

        let mut follower = CBSPoint::new(5, true, BSPointType::T2, Some(3), Features::default());
        follower.mark_target();
        list.insert_point(follower);

        let by_element = list
            .stored_info_for_element(3)
            .expect("目标槽位查询应返回可见买卖点");
        assert!(by_element.types.contains(&BSPointType::T2S));
        assert!(!by_element.types.contains(&BSPointType::T1));

        let follower_info = list.stored_info_for_element(5).expect("后续 T2 应存在");
        let related = list
            .related_bsp1_info(&follower_info)
            .expect("关联查询应仍返回隐藏 T1 槽位");
        assert_eq!(related.element, 3);
        assert!(related.types.contains(&BSPointType::T1));
    }

    #[test]
    fn cal_uses_full_python_tail_rebuild() {
        let mut ctx = build_bi_context_with_seg_indices(&[Some(0), Some(0), Some(1), Some(1)]);
        let mut list: CBSPointList<CBi> = CBSPointList::new(BSPointConfig::default());
        list.last_sure_pos = 10;
        list.last_sure_seg_idx = 0;

        let mut stale_tail = CBSPoint::new(2, true, BSPointType::T2, None, Features::default());
        stale_tail.klu_idx = 20;
        stale_tail.mark_target();
        list.insert_point(stale_tail);

        assert!(list.stored_info_for_element(2).is_some());
        list.cal(&mut ctx)
            .expect("BSP recalculation should succeed");
        assert!(
            list.stored_info_for_element(2).is_none(),
            "full Python-style recalculation must clear stale tail by last_sure_pos"
        );
    }

    #[test]
    fn bsp2s_scan_stops_when_seg_idx_is_unassigned() {
        assert!(should_stop_bsp2s_scan_for_seg_idx(None, Some(1), 3, false));
        assert!(should_stop_bsp2s_scan_for_seg_idx(Some(1), None, 3, false));
        assert!(!should_stop_bsp2s_scan_for_seg_idx(
            Some(1),
            Some(1),
            3,
            false
        ));
        assert!(!should_stop_bsp2s_scan_for_seg_idx(
            Some(2),
            Some(1),
            3,
            false
        ));
        assert!(should_stop_bsp2s_scan_for_seg_idx(
            Some(2),
            Some(1),
            3,
            true
        ));
    }

    #[test]
    fn bsp3_before_scan_stops_when_seg_idx_is_unassigned() {
        assert!(should_stop_bsp3_before_scan_for_seg_idx(None, 1, 3));
        assert!(!should_stop_bsp3_before_scan_for_seg_idx(Some(1), 1, 3));
        assert!(!should_stop_bsp3_before_scan_for_seg_idx(Some(2), 1, 3));
        assert!(should_stop_bsp3_before_scan_for_seg_idx(Some(0), 1, 3));
    }
}

// Selectively ported from Telegram msg 24501; no production algorithm change.
#[cfg(test)]
mod bug1_e2e_synthesized_layout_tests {
    //! Bug 1 端到端验证：合成一份精确控制的 K 线 + 笔 + 段 + 中枢内存结构，
    //! 让 `seg.zs_lst = [多笔, 单笔]` 且 `multi.bi_out_id == seg.end_element_id`
    //! 这种 Bug 1 触发布局真实存在；然后端到端调 `cal_single_bs1point`，
    //! 断言修后落到 `treat_pz_bsp1` 早退、不写 `element=5` 的 T1 BSP。
    //!
    //! 配套的 `legacy_picker_would_walk_to_treat_bsp1` 测试用旧 zs 选择逻辑
    //! 跑同一份 ctx，验证旧代码会真的进 `treat_bsp1` 写出 BSP——直接对比新旧行为，
    //! 证明 Bug 1 修复在数据层面有真实效果。
    use super::*;
    use crate::SegReason;
    use crate::common::{BiType, CFreq, Direction, FxType, KLineCombineDir, MACDAlgo};
    use crate::domain::structs::{CBi, CKLine, CZS, KLineUnit};
    use std::marker::PhantomData;

    /// 构造 Bug 1 触发布局的最小可用 ctx。
    ///
    /// 7 根 KLU/KLC（每个 KLC 1 个 KLU）+ 6 笔 + 1 段（dir=UP, 0..=5）+ 2 个 ZS：
    /// - `bzs[0]`：多笔中枢，元素 `[2,3,4]`，`bi_in=1, bi_out=5`
    /// - `bzs[1]`：单笔中枢，元素 `[5]`，`begin=end=5`
    /// - `seg.zs_lst = [0, 1]`
    /// - 关键：`bzs[0].bi_out_id = 5 == seg.end_element_id` ⇒ `bi_out_in_range = true`
    ///
    /// 末笔 `bi[5]` 方向是 Down（begin_klc=5 是 Top），跟 seg.dir=Up 不一致 ⇒
    /// `treat_pz_bsp1` 第二个早退条件 (`last_bi.dir != seg.dir`) 命中 ⇒ 不写 BSP。
    fn build_bug1_trigger_ctx() -> AnalysisCore {
        let mut ctx = AnalysisCore::default();

        // 7 根 KLU：让 1 KLU = 1 KLC，且 high/low 满足后续笔方向校验。
        // (high, low, fx_type_for_klc)
        let klu_specs: [(f64, f64, FxType); 7] = [
            (100.0, 99.0, FxType::Bottom),  // 0  ← seg.start: low=99
            (110.0, 108.0, FxType::Top),    // 1
            (109.0, 103.0, FxType::Bottom), // 2
            (112.0, 109.0, FxType::Top),    // 3
            (110.0, 105.0, FxType::Bottom), // 4
            (115.0, 110.0, FxType::Top),    // 5
            // klc 6 = bi[5] (Down) 的 end_klc；
            // 关键：low=100 > seg.start_klc.low=99，让上升段的 check（起点低于终点）通过。
            (120.0, 100.0, FxType::Bottom), // 6  ← seg.end: low=100
        ];

        for (idx, &(high, low, _)) in klu_specs.iter().enumerate() {
            // open/close 取在 [low, high] 内，from_valid_bar 会 debug_assert。
            let klu = KLineUnit::from_valid_bar(
                idx,
                CFreq::new(60),
                idx as i64,
                low, // open
                high,
                low,
                high, // close
                0.0,  // volume
            );
            ctx.klus.push(klu);
        }

        for (idx, &(_, _, fx)) in klu_specs.iter().enumerate() {
            let mut klc = CKLine::new(idx, &ctx.klus[idx], KLineCombineDir::Up);
            klc.fx_type = fx;
            ctx.klcs.push(klc);
            ctx.klus[idx].parent_klc_idx = Some(idx);
        }

        // 6 笔：交替方向（begin_klc 的 fx_type 决定方向）。
        let bi_specs: [(usize, usize); 6] = [
            (0, 1), // bi[0] Up
            (1, 2), // bi[1] Down
            (2, 3), // bi[2] Up
            (3, 4), // bi[3] Down
            (4, 5), // bi[4] Up
            (5, 6), // bi[5] Down ← seg 末笔，跟 seg.dir=Up 反向
        ];
        for (idx, &(begin_klc, end_klc)) in bi_specs.iter().enumerate() {
            let bi = CBi::new(idx, &ctx.klcs[begin_klc], &ctx.klcs[end_klc], true)
                .expect("合成笔构造失败");
            ctx.bis.push(bi);
        }
        // 所有笔属于 seg 0
        for bi in &mut ctx.bis {
            bi.seg_idx = Some(0);
            bi.parent_seg_idx = Some(0);
            // 笔类型置 Strict
            bi.typ = BiType::Strict;
        }

        // 1 个 seg：0..=5, dir=Up
        // CSeg::new 内部会做 check：is_sure && len>=2 && 方向跟两端一致。
        let seg = CSeg::<CBi>::new(&ctx, 0, 0, 5, true, Some(Direction::Up), SegReason::Normal)
            .expect("合成 seg 构造失败");
        ctx.segs.push(seg);

        // 2 个 ZS
        let zs0_multi = CZS::<CBi> {
            is_sure: true,
            sub_zs_lst: Vec::new(),
            begin_klu_id: 2,
            begin_element_id: 2,
            low: 105.0,
            high: 109.0,
            mid: 107.0,
            end_klu_id: 4,
            end_element_id: 4,
            peak_high: 112.0,
            peak_low: 103.0,
            bi_in_id: Some(1),
            bi_out_id: Some(5), // 关键：bi_out 直接指向 seg 末笔
            dir: Direction::Up,
            element_list: vec![2, 3, 4],
            _phantom: PhantomData,
        };
        let zs1_single = CZS::<CBi> {
            is_sure: true,
            sub_zs_lst: Vec::new(),
            begin_klu_id: 5,
            begin_element_id: 5,
            low: 95.0,
            high: 115.0,
            mid: 105.0,
            end_klu_id: 5,
            end_element_id: 5,
            peak_high: 115.0,
            peak_low: 95.0,
            bi_in_id: Some(4),
            bi_out_id: None,
            dir: Direction::Down,
            element_list: vec![5],
            _phantom: PhantomData,
        };
        ctx.bzs.push(zs0_multi);
        ctx.bzs.push(zs1_single);

        // 挂到 seg 的 zs_lst 并刷新缓存。
        ctx.segs[0].zs_lst = vec![0, 1];
        let zs_list_snapshot = ctx.bzs.clone();
        ctx.segs[0].refresh_multi_bi_zs_cache_from_ordered(&zs_list_snapshot, &[0, 1]);

        ctx
    }

    fn make_config_for_e2e() -> BSPointConfig {
        let mut config = BSPointConfig::default();
        for cfg in [&mut config.b_conf, &mut config.s_conf] {
            // 用 Slope 避开 macd 依赖
            cfg.macd_algo = MACDAlgo::Slope;
            // 让 is_divergence 在 treat_bsp1 里永远满足
            cfg.divergence_rate = f64::INFINITY;
            // 关 bs1_peak 让条件更松
            cfg.bs1_peak = false;
            // min_zs_cnt = 1：合成 ctx 里只有 1 个多笔中枢，要让 is_target_bsp=true
            cfg.min_zs_cnt = 1;
            cfg.bsp1_only_multibi_zs = true;
        }
        config
    }

    #[test]
    fn synthesized_layout_is_indeed_bug1_trigger() {
        // 先确认合成的 ctx 真的踩中 Bug 1 触发条件：
        // (1) zs_lst[-1] 是单笔中枢
        // (2) 前一个 zs 是多笔
        // (3) multi.bi_out_id >= seg.end_element_id
        // (4) seg.end_element_id - multi.bi_in > 2
        let ctx = build_bug1_trigger_ctx();
        let seg = &ctx.segs[0];
        assert_eq!(seg.zs_lst, vec![0, 1]);
        assert_eq!(seg.end_element_id, 5);
        assert!(
            ctx.bzs[1].is_one_bi_zs_fast(),
            "zs_lst[-1] (bzs[1]) 必须是单笔中枢"
        );
        assert!(!ctx.bzs[0].is_one_bi_zs_fast(), "bzs[0] 必须是多笔中枢");
        let multi = &ctx.bzs[0];
        assert_eq!(
            multi.bi_out_id,
            Some(5),
            "multi.bi_out_id 必须等于 seg 末笔"
        );
        assert_eq!(seg.end_element_id - multi.bi_in_id.unwrap(), 4);
        // 旧代码会用 multi 作为 last_zs：
        //   bi_out_in_range = (5 >= 5) = true，idx_diff = 4 > 2 ⇒ 进 treat_bsp1
        // 修后用 pick_last_zs_for_bsp1：zs_lst[-1] 是单笔 ⇒ 返回 None ⇒ 落 treat_pz_bsp1
    }

    #[test]
    fn fixed_code_falls_to_treat_pz_bsp1_no_bsp_written() {
        // 端到端验证：修后 cal_single_bs1point 在 Bug 1 触发布局下，落 treat_pz_bsp1，
        // 由于 last_bi.dir(=Down) != seg.dir(=Up) 早退，**不写出任何 BSP**。
        let ctx = build_bug1_trigger_ctx();
        let mut list = CBSPointList::<CBi>::new(make_config_for_e2e());
        let seg = ctx.segs[0].clone();
        list.cal_single_bs1point(&ctx, &seg)
            .expect("cal_single_bs1point 不应出错");

        let bsps: Vec<_> = list.iter_ordered_infos_with_t1_anchors().collect();
        assert!(
            bsps.is_empty(),
            "修后必须落 treat_pz_bsp1 早退，不写 BSP；实际写出 {} 个：{:?}",
            bsps.len(),
            bsps.iter()
                .map(|b| (b.element, b.types))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn legacy_picker_would_walk_to_treat_bsp1_writing_bsp() {
        // 对比性测试：把 cal_single_bs1point 里"选 last_zs"那一步替换成旧的
        // get_final_multi_bi_zs 语义（回退到前一个多笔），同一份 ctx 跑出来会进
        // treat_bsp1 写 element=5 的 T1 BSP。证明 Bug 1 在合成数据上确实有差异。
        //
        // 这条路径用 `add_bs` 公开 API 复刻 treat_bsp1 末段：
        //   self.add_bs(ctx, BSPointType::T1, seg.end_element_id, None, is_target, ...)
        //
        // 真实 cal_single_bs1point 里的发散判断（is_divergence）跟 break_peak 我们这里
        // 不再复制——是否最终写 BSP 与本测试关心的 "走 treat_bsp1 路径" 无关，配置
        // 已经让 is_target_bsp 取决于 divergence_rate=inf 和 bs1_peak=false 的组合。
        let ctx = build_bug1_trigger_ctx();
        let mut list = CBSPointList::<CBi>::new(make_config_for_e2e());

        // 旧选择器：倒序找第一个非单笔 zs
        let zs_pool = T::get_zs_list_for_bi(&ctx);
        let legacy_pick = ctx.segs[0]
            .zs_lst
            .iter()
            .rev()
            .find_map(|&idx| zs_pool.get(idx).filter(|zs| !zs.is_one_bi_zs_fast()));
        let legacy = legacy_pick.expect("旧选择器在 [multi, single] 布局下应回退到 multi");
        assert_eq!(legacy.begin_element_id, 2, "旧选择器返回 multi zs");

        // 复刻旧 cal_single_bs1point 进 treat_bsp1 的条件
        let bi_out_in_range = legacy
            .bi_out_id
            .map(|x| x >= ctx.segs[0].end_element_id)
            .unwrap_or(false);
        let last_bi_in_range = legacy
            .element_list
            .last()
            .map(|&x| x >= ctx.segs[0].end_element_id)
            .unwrap_or(false);
        let idx_diff = ctx.segs[0]
            .end_element_id
            .wrapping_sub(legacy.bi_in_id.unwrap());
        assert!(
            bi_out_in_range,
            "multi.bi_out({}) >= seg.end({})",
            legacy.bi_out_id.unwrap(),
            ctx.segs[0].end_element_id
        );
        assert!(!last_bi_in_range);
        assert!(idx_diff > 2, "idx_diff={}", idx_diff);
        assert!(
            (bi_out_in_range || last_bi_in_range) && idx_diff > 2,
            "旧逻辑下整个 if 条件必须为 true，进 treat_bsp1"
        );

        // 复刻 treat_bsp1 末段：写 T1 BSP（is_target_bsp 简化为 true：divergence_rate=inf）
        list.add_bs(
            &ctx,
            BSPointType::T1,
            ctx.segs[0].end_element_id,
            None,
            true,
            Some(Features::default()),
        )
        .expect("add_bs 不应失败");

        let bsps: Vec<_> = list.iter_ordered_infos_with_t1_anchors().collect();
        assert_eq!(bsps.len(), 1, "旧逻辑会写 1 个 BSP");
        assert_eq!(bsps[0].element, 5, "写出的 BSP 在 element=5");
        assert!(
            bsps[0].types.iter().any(|t| matches!(t, BSPointType::T1)),
            "BSP 类型必须包含 T1"
        );
    }

    /// 帮助 trait：拿到 zs_list（避开泛型 T 的 trait method 调用）
    trait GetZsListForBi {
        fn get_zs_list_for_bi(ctx: &AnalysisCore) -> &[CZS<CBi>];
    }
    impl GetZsListForBi for () {
        fn get_zs_list_for_bi(ctx: &AnalysisCore) -> &[CZS<CBi>] {
            &ctx.bzs
        }
    }
    type T = ();
}

#[cfg(test)]
mod extreme_bsp_tests {
    use super::*;
    use crate::{CBi, CFreq, CKLine, FxType, KLineCombineDir, KLineUnit, MACDAlgo, SegReason};
    fn context(extreme: bool) -> AnalysisCore {
        let mut ctx = AnalysisCore::default();
        for (idx, (high, low)) in [(11.0, 10.0), (20.0, 19.0), (13.0, 12.0), (25.0, 24.0)]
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
            let mut klc = CKLine::new(idx, &klu, KLineCombineDir::Up);
            klc.fx_type = if idx % 2 == 0 {
                FxType::Bottom
            } else {
                FxType::Top
            };
            ctx.klus.push(klu);
            ctx.klcs.push(klc);
        }
        ctx.klcs[0].is_extreme = extreme;
        for idx in 0..3 {
            let mut bi = CBi::new(idx, &ctx.klcs[idx], &ctx.klcs[idx + 1], true).unwrap();
            bi.seg_idx = Some(0);
            ctx.bis.push(bi);
        }
        let seg = CSeg::<CBi>::new(
            &ctx,
            0,
            0,
            2,
            true,
            Some(crate::Direction::Up),
            SegReason::Normal,
        )
        .unwrap();
        ctx.segs.push(seg);
        ctx
    }
    #[test]
    fn extreme_preceding_bi_promotes_pz_bsp_without_zs() {
        for extreme in [false, true] {
            let ctx = context(extreme);
            let mut config = BSPointConfig::default();
            for side in [&mut config.b_conf, &mut config.s_conf] {
                side.macd_algo = MACDAlgo::Slope;
                side.min_zs_cnt = 1;
            }
            let mut list = CBSPointList::<CBi>::new(config);
            list.cal_single_bs1point(&ctx, &ctx.segs[0]).unwrap();
            assert_eq!(list.ordered_infos().len(), usize::from(extreme));
            assert_eq!(list.bsp1_info_for_element(2).unwrap().is_target, extreme);
            if extreme {
                assert!(list.ordered_infos()[0].types.contains(&BSPointType::T1P));
            }
            // The document's isinstance(CBiList) guard does not extend to segments.
            assert!(!ctx.segs[0].has_extreme_klc(&ctx));
        }
    }
}
