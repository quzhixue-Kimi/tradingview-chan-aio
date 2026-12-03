// 实现笔识别核心算法与状态机
use crate::AnalysisContext;
use crate::BiConfig;
use crate::BiFinderState;
use crate::BiSnapshot;
use crate::CBi;
use crate::CKLine;
use crate::Element;
use crate::common::{Direction, FxType, KLineCombineDir, Result};
use crate::config::BiAlgo;
use serde::{Deserialize, Serialize};

/// Corresponds EXACTLY to Python's global end_is_peak function.
/// Checks if the end KLC is truly the peak (high for Up Bi, low for Down Bi)
/// compared to all intermediate KLCs between start_klc (exclusive) and end_klc (exclusive).
/// 使用 ctx 迭代 KLines.
/// 已对齐
/// 判断末端 KLC 是否为峰值（与 Python end_is_peak 完全一致）
fn end_is_peak(ctx: &AnalysisContext, start_klc: &CKLine, end_klc: &CKLine) -> Result<bool> {
    // Indices to iterate *between* start and end
    let start_idx_exclusive = start_klc.idx + 1;
    let end_idx_exclusive = end_klc.idx;

    // If there are no intermediate KLines, the end is trivially the peak.
    if start_idx_exclusive >= end_idx_exclusive {
        return Ok(true);
    }

    let cmp_thred: f64;
    let check_high: bool; // True if checking high points, false if checking low points

    match start_klc.fx_type {
        FxType::Bottom => {
            cmp_thred = end_klc.high;
            check_high = true;
        }
        FxType::Top => {
            cmp_thred = end_klc.low;
            check_high = false;
        }
        _ => {
            return Ok(true);
        }
    }

    // Iterate through intermediate KLines using indices
    for current_idx in start_idx_exclusive..end_idx_exclusive {
        let intermediate_klc = ctx.get_kline(current_idx)?; // Fetch intermediate KLC

        if check_high {
            if intermediate_klc.high > cmp_thred {
                return Ok(false);
            }
        } else if intermediate_klc.low < cmp_thred {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Corresponds to Python's CBiList.get_klc_span
/// Calculates the span between two KLCs, optionally counting gaps.
/// 已对齐
/// 计算两根合并 K 线之间的跨度（可选将缺口计入跨度）
fn get_klc_span(
    ctx: &AnalysisContext,
    start_klc_idx: usize,
    end_klc_idx: usize,
    count_gap: bool,
) -> Result<usize> {
    if end_klc_idx <= start_klc_idx {
        return Ok(0);
    }
    let mut span = end_klc_idx - start_klc_idx;

    // Optimization from Python: if span is already large, skip gap check
    if count_gap && span < 4 {
        let mut current_idx = start_klc_idx;
        while current_idx < end_klc_idx {
            let current_klc = ctx.get_kline(current_idx)?;
            // Check gap with the *next* KLC using the function from kline.rs
            if current_klc.has_gap_with_next(ctx)? {
                span += 1;
            }
            current_idx += 1;
        }
    }
    Ok(span)
}

/// Corresponds to Python's CBiList.satisfy_bi_span
/// Checks if the span and potentially KLU count meet the requirements.
/// 已对齐
/// 校验笔跨度是否满足配置约束（严格/非严格）
fn satisfy_bi_span(
    ctx: &AnalysisContext,
    start_klc_idx: usize,
    end_klc_idx: usize,
    config: &BiConfig,
) -> Result<bool> {
    let bi_span = get_klc_span(ctx, start_klc_idx, end_klc_idx, config.gap_as_kl)?;

    if config.bi_allow_extreme
        && (ctx.get_kline(start_klc_idx)?.is_extreme || ctx.get_kline(end_klc_idx)?.is_extreme)
    {
        return Ok(bi_span >= config.bi_extreme_span);
    }
    if config.is_strict {
        let satisfied = bi_span >= 4;
        Ok(satisfied)
    } else {
        if bi_span < 3 {
            return Ok(false);
        }

        let mut klu_count = 0;
        let mut current_klc_idx = start_klc_idx + 1;
        while current_klc_idx < end_klc_idx {
            let klc = ctx.get_kline(current_klc_idx)?;
            klu_count += klc.klu_count();

            if ctx.klcs.get(current_klc_idx + 1).is_none() {
                return Ok(false);
            }

            current_klc_idx += 1;
        }
        let satisfied = klu_count >= 3;
        Ok(satisfied)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BiFinder {
    /// 笔配置
    config: BiConfig,
    /// 最近笔结束 KLC 索引
    pub(crate) last_end_klc_idx: Option<usize>,
    /// 尚未组成笔的候选 KLC 索引
    free_klc_lst: Vec<usize>,
}

impl BiFinder {
    /// 创建笔查找器
    pub fn new(config: BiConfig) -> Self {
        BiFinder {
            config,
            last_end_klc_idx: None,
            free_klc_lst: Vec::new(),
        }
    }

    /// 判断一根笔在当前上下文下是否满足“成笔条件”。
    ///
    /// - 对确定笔（bi.is_sure=true）直接返回 true（与 Python 语义一致）。
    /// - 对非确定笔（虚笔），使用 `for_virtual=true` 的成笔判定口径。
    pub fn bi_meets_make_bi_condition(
        ctx: &AnalysisContext,
        bi: &CBi,
        config: &BiConfig,
    ) -> Result<bool> {
        if bi.is_sure {
            return Ok(true);
        }
        Self::can_make_bi_by_config(ctx, bi.begin_klc_idx, bi.end_klc_idx, config, true)
    }

    /// 占位：捕获笔查找器快照
    pub fn take_snapshot(&self, ctx: &AnalysisContext) -> BiSnapshot {
        let mut snapshot = BiSnapshot {
            bis_len: 0,
            tail: Vec::new(),
            state: BiFinderState {
                last_end_klc_idx: None,
                free_klc_lst: Vec::new(),
            },
        };
        self.take_snapshot_into(ctx, &mut snapshot);
        snapshot
    }

    /// 原地刷新笔查找器快照，复用尾部缓冲与空闲 KLC 列表容量。
    pub fn take_snapshot_into(&self, ctx: &AnalysisContext, snapshot: &mut BiSnapshot) {
        const SNAPSHOT_TAIL_LEN: usize = 4;
        let bis_len = ctx.bis.len();
        let tail_len = bis_len.min(SNAPSHOT_TAIL_LEN);
        let tail_start = bis_len.saturating_sub(tail_len);

        snapshot.bis_len = bis_len;
        snapshot.tail.clear();
        snapshot
            .tail
            .extend_from_slice(&ctx.bis[tail_start..bis_len]);
        snapshot.state.last_end_klc_idx = self.last_end_klc_idx;
        snapshot.state.free_klc_lst.clone_from(&self.free_klc_lst);
    }

    /// 根据快照恢复笔查找器
    pub fn restore_snapshot(&mut self, ctx: &mut AnalysisContext, snapshot: &BiSnapshot) {
        let base_len = snapshot.bis_len.saturating_sub(snapshot.tail.len());

        if ctx.bis.len() > base_len {
            ctx.bis.truncate(base_len);
        } else {
            debug_assert_eq!(
                ctx.bis.len(),
                base_len,
                "Bi list length shorter than snapshot base"
            );
        }

        // 恢复阶段会批量追加尾笔，先一次性预留容量，避免 `Vec` 在克隆尾部时反复扩容。
        ctx.bis.reserve(snapshot.tail.len());
        ctx.bis.extend(snapshot.tail.iter().cloned());

        self.last_end_klc_idx = snapshot.state.last_end_klc_idx;
        self.free_klc_lst.clone_from(&snapshot.state.free_klc_lst);
    }

    // 已完备
    fn try_create_first_bi(&mut self, ctx: &mut AnalysisContext, klc_idx: usize) -> Result<bool> {
        let klc = ctx.get_kline(klc_idx)?;

        debug_assert!(klc.fx_type != FxType::Unknown);

        for &exist_free_klc_idx in &self.free_klc_lst {
            let exist_free_klc = ctx.get_kline(exist_free_klc_idx)?;

            if exist_free_klc.fx_type == klc.fx_type {
                continue;
            }

            if self.can_make_bi(ctx, exist_free_klc_idx, klc_idx, false)? {
                // 创建第一笔 (is_sure = true)
                self.add_new_bi(ctx, exist_free_klc_idx, klc_idx, true)?;
                self.free_klc_lst.clear();
                self.last_end_klc_idx = Some(klc_idx);
                return Ok(true);
            }
        }

        if self.free_klc_lst.last().copied() != Some(klc_idx) {
            self.free_klc_lst.push(klc_idx);
        }
        self.last_end_klc_idx = Some(klc_idx); // 追踪潜在物理结束点

        Ok(false)
    }

    /// 对应 Python BiList.update_bi
    /// 已对齐
    pub fn update_bi(
        &mut self,
        ctx: &mut AnalysisContext,
        klc_idx: usize,        // klc: 倒数第2根klc
        latest_klc_idx: usize, // last_klc: 倒数第1根klc
        cal_virtual: bool,
    ) -> Result<bool> {
        // Pass only klc_idx to update_bi_sure, matching Python
        let flag1 = self.update_bi_sure(ctx, klc_idx)?;

        if cal_virtual {
            let flag2 = self.try_add_virtual_bi(ctx, latest_klc_idx, false)?;
            return Ok(flag1 || flag2);
        }
        Ok(flag1)
    }

    /// 对应 Python BiList.can_update_peak
    /// 已对齐
    fn can_update_peak(&self, ctx: &AnalysisContext, klc_idx: usize) -> Result<bool> {
        // Check 1: Sub-peak allowance or insufficient history
        if self.config.bi_allow_sub_peak || ctx.bis.len() < 2 {
            return Ok(false);
        }

        let bis_len = ctx.bis.len();
        let last_bi = &ctx.bis[bis_len - 1];
        let second_last_bi = &ctx.bis[bis_len - 2];
        let klc = ctx.get_kline(klc_idx)?;

        // Check 2: Basic range check
        // If last Bi is Down, its start value is high. Check if klc.high crossed it.
        if last_bi.is_down() && klc.high < last_bi.get_begin_val(ctx) {
            return Ok(false);
        }
        // If last Bi is Up, its start value is low. Check if klc.low crossed it.
        if last_bi.is_up() && klc.low > last_bi.get_begin_val(ctx) {
            return Ok(false);
        }

        // Check 3: End is Peak check between second-to-last bi's start and current klc
        let second_last_start_klc = ctx.get_kline(second_last_bi.begin_klc_idx)?;

        // 调用新的 end_is_peak 函数，传入 ctx
        if !end_is_peak(ctx, second_last_start_klc, klc)? {
            return Ok(false);
        }

        // Check 4: Ensure the potential new peak doesn't cross the previous bi's start val boundary

        if last_bi.is_down() && last_bi.get_end_val(ctx) < second_last_bi.get_begin_val(ctx) {
            return Ok(false);
        }
        if last_bi.is_up() && last_bi.get_end_val(ctx) > second_last_bi.get_begin_val(ctx) {
            return Ok(false);
        }

        // All checks passed
        Ok(true)
    }

    /// 对应 Python BiList.update_peak
    /// 尝试更新最后一笔的峰值 (通常是虚拟笔)
    /// 已完备
    fn update_peak(
        &mut self,
        ctx: &mut AnalysisContext,
        klc_idx: usize,
        for_virtual: bool,
    ) -> Result<bool> {
        if ctx.bis.is_empty() {
            return Ok(false);
        } // 需要先检查列表是否为空

        if !self.can_update_peak(ctx, klc_idx)? {
            return Ok(false);
        }

        let mut tmp_last_bi = ctx.bis.pop().unwrap();

        if !self.try_update_end(ctx, klc_idx, for_virtual)? {
            ctx.bis.push(tmp_last_bi);
            Ok(false)
        } else {
            tmp_last_bi.freeze_end_state(ctx);
            let detached_next = CBi::build_detached_next_endpoint(ctx, &tmp_last_bi)?;
            let removed_end_klc = tmp_last_bi.end_klc_idx;
            if let Some(last) = ctx.bis.last_mut() {
                last.remember_detached_next_endpoint(detached_next);
            }
            if for_virtual {
                ctx.bis.last_mut().unwrap().append_sure_end(removed_end_klc);
            }
            Ok(true)
        }
    }

    /// 对应 Python BiList.update_bi_sure
    /// 处理确定性笔逻辑
    /// 已完备
    fn update_bi_sure(&mut self, ctx: &mut AnalysisContext, klc_idx: usize) -> Result<bool> {
        let _tmp_end = self.get_last_klu_of_last_bi(ctx)?;
        self.delete_virtual_bi(ctx)?;

        let klc = ctx.get_kline(klc_idx)?;
        if klc.fx_type == FxType::Unknown {
            return Ok(_tmp_end != self.get_last_klu_of_last_bi(ctx)?);
        }

        if self.last_end_klc_idx.is_none() || ctx.bis.is_empty() {
            return self.try_create_first_bi(ctx, klc_idx);
        }

        let last_sure_end_idx = self.last_end_klc_idx.unwrap();
        let last_sure_end_klc = ctx.get_kline(last_sure_end_idx)?;

        if klc.fx_type == last_sure_end_klc.fx_type {
            return self.try_update_end(ctx, klc_idx, false);
        }

        let can_make = self.can_make_bi(ctx, last_sure_end_idx, klc_idx, false)?;
        if can_make {
            self.add_new_bi(ctx, last_sure_end_idx, klc_idx, true)?;
            self.last_end_klc_idx = Some(klc_idx); // 更新确定笔结束点
            return Ok(true);
        }
        let peak_updated = self.update_peak(ctx, klc_idx, false)?; // 正确调用（3个参数）
        if peak_updated {
            return Ok(true);
        }

        Ok(_tmp_end != self.get_last_klu_of_last_bi(ctx)?)
    }

    /// 对应 Python BiList.delete_virtual_bi
    ///已完备
    fn delete_virtual_bi(&mut self, ctx: &mut AnalysisContext) -> Result<()> {
        if !ctx.bis.is_empty() && !ctx.bis.last().unwrap().is_sure {
            // 复制 sure_end 列表
            let sure_end_list = ctx.bis.last().unwrap().sure_end.clone();
            if !sure_end_list.is_empty() {
                // 恢复第一个 sure_end
                let sure_end_idx = sure_end_list[0];
                let dir = ctx.bis.last().map(|bi| bi.direction).unwrap();
                let peak_idx = CBi::end_peak_idx_for(ctx, sure_end_idx, dir)?;
                let endpoint_cache = {
                    let last_bi = ctx.bis.last().expect("virtual bi must exist");
                    last_bi.build_endpoint_cache(ctx, Some(sure_end_idx), Some(peak_idx))?
                };
                ctx.bis.last_mut().unwrap().restore_from_virtual_end(
                    sure_end_idx,
                    peak_idx,
                    endpoint_cache,
                );
                self.last_end_klc_idx = Some(ctx.bis.last().unwrap().end_klc_idx);
                // 处理剩余 sure_end，分裂新笔
                for &sure_end in sure_end_list.iter().skip(1) {
                    let last_end = self.last_end_klc_idx.unwrap();
                    self.add_new_bi(ctx, last_end, sure_end, true)?;
                    self.last_end_klc_idx = Some(ctx.bis.last().unwrap().end_klc_idx);
                }
            } else {
                // 没有 sure_end，直接删除最后一笔
                ctx.bis.pop();
            }
        }
        // 更新 last_end_klc_idx
        self.last_end_klc_idx = ctx.bis.last().map(|bi| bi.end_klc_idx);
        if let Some(last) = ctx.bis.last_mut() {
            last.set_next_idx(None);
        }
        Ok(())
    }

    /// 对应 Python BiList.try_add_virtual_bi
    /// 精确对齐 Python 版本 (使用 last_sure_end_klc_idx 作为起点)
    ///已完备
    pub fn try_add_virtual_bi(
        &mut self,
        ctx: &mut AnalysisContext,
        latest_klc_idx: usize,
        need_del_end: bool,
    ) -> Result<bool> {
        if need_del_end {
            self.delete_virtual_bi(ctx)?;
        }
        if ctx.bis.is_empty() {
            return Ok(false);
        }

        // Python 实现会在循环中随时读取 self[-1]，以便在 update_peak 导致回滚后
        // 立即使用最新的末笔状态。这里保持同样的语义：每一轮都重新获取末笔。
        let latest_klc = ctx.get_kline(latest_klc_idx)?;

        if let Some((dir, last_end_idx)) = ctx.bis.last().map(|bi| (bi.direction, bi.end_klc_idx)) {
            if latest_klc_idx == last_end_idx {
                return Ok(false);
            }
            let last_bi_end_klc = ctx.get_kline(last_end_idx)?;
            let need_extension = match dir {
                Direction::Up => latest_klc.high >= last_bi_end_klc.high,
                Direction::Down => latest_klc.low <= last_bi_end_klc.low,
            };
            if need_extension {
                let peak_idx = CBi::end_peak_idx_for(ctx, latest_klc_idx, dir)?;
                let endpoint_cache = {
                    let last_bi = ctx.bis.last().expect("virtual bi must exist");
                    last_bi.build_endpoint_cache(ctx, Some(latest_klc_idx), Some(peak_idx))?
                };
                ctx.bis.last_mut().unwrap().update_virtual_end(
                    latest_klc_idx,
                    peak_idx,
                    endpoint_cache,
                );
                return Ok(true);
            }
        }

        // Python 里 while _tmp_klc.idx > self[-1].end_klc.idx: 会在循环体内重新读取 self[-1]。
        // 这里复刻该行为，确保 update_peak 成功后不会错过当轮回补。
        let mut tmp_klc_idx = latest_klc_idx;
        while let Some(last_bi) = ctx.bis.last() {
            let last_bi_end_idx = last_bi.end_klc_idx;
            if tmp_klc_idx <= last_bi_end_idx {
                break;
            }

            let last_sure_end_idx = self.last_end_klc_idx;
            debug_assert!(last_sure_end_idx.is_some());

            if self.can_make_bi(ctx, last_bi_end_idx, tmp_klc_idx, true)? {
                self.add_new_bi(ctx, last_sure_end_idx.unwrap(), tmp_klc_idx, false)?;
                return Ok(true);
            }

            if self.update_peak(ctx, tmp_klc_idx, true)? {
                return Ok(true);
            }

            if tmp_klc_idx == 0 {
                break;
            }
            tmp_klc_idx -= 1;
        }
        Ok(false)
    }

    /// 对应 Python BiList.add_new_bi
    /// 已对齐 (除了 pre/next 指针)
    fn add_new_bi(
        &mut self,
        ctx: &mut AnalysisContext,
        start_klc_idx: usize,
        end_klc_idx: usize,
        is_sure: bool,
    ) -> Result<usize> {
        let bi_idx = ctx.bis_len();
        if bi_idx > 0 {
            if let Some(prev) = ctx.bis.last_mut() {
                prev.set_next_idx(Some(bi_idx));
            }
        }

        let start_klc = ctx.get_kline(start_klc_idx)?;
        let end_klc = ctx.get_kline(end_klc_idx)?;
        match CBi::new(bi_idx, start_klc, end_klc, is_sure) {
            Ok(mut new_bi) => {
                if let Ok(peak_idx) = CBi::end_peak_idx_for(ctx, end_klc_idx, new_bi.direction) {
                    new_bi.set_end_peak_idx(peak_idx);
                }
                ctx.add_bi(new_bi);
                Ok(bi_idx)
            }
            Err(e) => Err(e),
        }
    }

    /// 对应 Python BiList.can_make_bi
    /// 已精确对齐
    pub fn can_make_bi_by_config(
        ctx: &AnalysisContext,
        start_klc_idx: usize,
        end_klc_idx: usize,
        config: &BiConfig,
        for_virtual: bool,
    ) -> Result<bool> {
        Self::can_make_bi_inner(ctx, start_klc_idx, end_klc_idx, config, for_virtual)
    }

    /// 对应 Python BiList.can_make_bi
    /// 已精确对齐
    fn can_make_bi(
        &self,
        ctx: &AnalysisContext,
        start_klc_idx: usize,
        end_klc_idx: usize,
        for_virtual: bool,
    ) -> Result<bool> {
        Self::can_make_bi_inner(ctx, start_klc_idx, end_klc_idx, &self.config, for_virtual)
    }

    fn can_make_bi_inner(
        ctx: &AnalysisContext,
        start_klc_idx: usize,
        end_klc_idx: usize,
        config: &BiConfig,
        for_virtual: bool,
    ) -> Result<bool> {
        let start_klc = ctx.get_kline(start_klc_idx)?;
        let end_klc = ctx.get_kline(end_klc_idx)?;

        let span_ok = if config.bi_algo == BiAlgo::Fx {
            true
        } else if end_klc_idx <= start_klc_idx {
            false
        } else {
            satisfy_bi_span(ctx, start_klc_idx, end_klc_idx, config)?
        };
        if !span_ok {
            return Ok(false);
        }

        let fx_valid = start_klc.check_fx_valid(ctx, end_klc, config.bi_fx_check, for_virtual)?;
        if !fx_valid {
            return Ok(false);
        }

        if config.bi_end_is_peak {
            let end_peak_ok = end_is_peak(ctx, start_klc, end_klc)?;
            if !end_peak_ok {
                return Ok(false);
            }
        }

        Ok(true)
    }
    /// 对应 Python BiList.try_update_end
    /// 尝试更新物理最后一笔的末端。先检查条件，成功才更新。
    /// < 已重构：精确对齐 Python 结构 >
    fn try_update_end(
        &mut self,
        ctx: &mut AnalysisContext,
        klc_idx: usize,
        for_virtual: bool,
    ) -> Result<bool> {
        // --- 内部辅助函数 Start ---
        fn check_top(klc: &CKLine, for_virtual: bool) -> bool {
            if for_virtual {
                klc.direction == KLineCombineDir::Up
            } else {
                klc.fx_type == FxType::Top
            }
        }
        fn check_bottom(klc: &CKLine, for_virtual: bool) -> bool {
            if for_virtual {
                klc.direction == KLineCombineDir::Down
            } else {
                klc.fx_type == FxType::Bottom
            }
        }
        // --- 内部辅助函数 End ---

        if ctx.bis.is_empty() {
            return Ok(false);
        }

        let klc = ctx.get_kline(klc_idx)?; // 获取要比较的 KLC
        let last_bi_idx = ctx.bis.len() - 1;

        // --- 步骤 1: 检查条件 (只读借用) ---
        let (should_update, last_bi_dir) = {
            // 在独立作用域内完成只读检查
            let last_bi = &ctx.bis[last_bi_idx];
            let end_val = last_bi.get_end_val(ctx); // 需要 ctx
            let is_up = last_bi.is_up();

            (
                (is_up && check_top(klc, for_virtual) && klc.high >= end_val)
                    || (!is_up && check_bottom(klc, for_virtual) && klc.low <= end_val),
                last_bi.direction,
            )
        };

        // --- 步骤 2: 如果条件不满足，直接返回 false ---
        if !should_update {
            return Ok(false);
        }

        // 更新
        let peak_idx = CBi::end_peak_idx_for(ctx, klc_idx, last_bi_dir)?;
        let endpoint_cache = {
            let last_bi = &ctx.bis[last_bi_idx];
            last_bi.build_endpoint_cache(ctx, Some(klc_idx), Some(peak_idx))?
        };
        {
            let last_bi_mut = ctx.bis.get_mut(last_bi_idx).unwrap();
            if for_virtual {
                last_bi_mut.update_virtual_end(klc_idx, peak_idx, endpoint_cache);
            } else {
                last_bi_mut.update_new_end(klc_idx, peak_idx, endpoint_cache);
            }
        }

        // 检查 (此时已释放可变借用)
        ctx.bis[last_bi_idx].check_with_ctx(ctx)?;

        // --- 步骤 4: 更新 BiFinder 状态 ---
        self.last_end_klc_idx = Some(klc_idx);

        Ok(true) // 更新成功
    }

    fn get_last_klu_of_last_bi(&self, ctx: &AnalysisContext) -> Result<Option<usize>> {
        if ctx.bis.is_empty() {
            return Ok(None);
        }
        let last_bi = ctx.bis.last().unwrap();
        let end_klu = last_bi.get_end_klu(ctx)?;
        Ok(Some(end_klu.idx))
    }

    /// 处理上下文，同时处理非虚笔和虚笔
    pub fn process(&mut self, ctx: &mut AnalysisContext) -> Result<bool> {
        let klc_len = ctx.klcs.len();
        if klc_len < 3 {
            return Ok(false);
        }

        // 先尝试处理普通笔
        let last_klc_idx = klc_len - 1;
        let prev_klc_idx = klc_len.saturating_sub(2);

        let bi_changed = self.update_bi(ctx, prev_klc_idx, last_klc_idx, true)?;

        // 再处理虚笔
        let vir_changed = self.try_add_virtual_bi(ctx, last_klc_idx, true)?;

        Ok(bi_changed || vir_changed)
    }
}

#[cfg(test)]
mod extreme_span_tests {
    use super::*;
    #[test]
    fn extreme_endpoint_shortens_span_without_disabling_other_guards() {
        let mut ctx = AnalysisContext::default();
        for idx in 0..2 {
            let klu = crate::KLineUnit::from_valid_bar(
                idx,
                crate::CFreq::new(60),
                idx as i64,
                15.0,
                20.0,
                10.0,
                15.0,
                0.0,
            );
            ctx.klcs
                .push(CKLine::new(idx, &klu, crate::KLineCombineDir::Up));
            ctx.klus.push(klu);
        }
        let mut config = BiConfig::default();
        assert!(!satisfy_bi_span(&ctx, 0, 1, &config).unwrap());
        ctx.klcs[0].is_extreme = true;
        assert!(satisfy_bi_span(&ctx, 0, 1, &config).unwrap());
        assert!(!BiFinder::can_make_bi_by_config(&ctx, 0, 1, &config, false).unwrap());
        config.bi_extreme_span = 2;
        assert!(!satisfy_bi_span(&ctx, 0, 1, &config).unwrap());
        config.bi_extreme_span = 1;
        config.bi_allow_extreme = false;
        assert!(!satisfy_bi_span(&ctx, 0, 1, &config).unwrap());
    }
}
