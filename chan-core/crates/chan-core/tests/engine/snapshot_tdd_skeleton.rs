// 快照 TDD 骨架测试，验证关键场景
//! 增量快照 TDD 占位测试。
//! 先提供结构化的测试框架，后续按计划逐一补齐实现。

#[path = "../shared/bi_snapshot_rules.rs"]
mod bi_snapshot_rules;

use ::chan_core as chan_core_public;

#[allow(unused_imports)]
mod chan_core {
    pub use super::chan_core_public::common;
    pub use super::chan_core_public::common::*;
    pub use super::chan_core_public::config;
    pub use super::chan_core_public::config::*;
    pub use super::chan_core_public::domain;
    pub use super::chan_core_public::domain::*;
    pub use super::chan_core_public::engine::ChanEngine;
    pub use super::chan_core_public::internal::engine::*;
    pub use super::chan_core_public::multi_chan::*;
    pub use super::chan_core_public::internal::persist::*;
    pub use super::chan_core_public::prelude;
    pub use super::chan_core_public::internal::pipeline;
    pub use super::chan_core_public::internal::pipeline::*;
    pub use super::chan_core_public::internal::pipeline::bar_generator;
    pub use super::chan_core_public::internal::pipeline::bar_generator::BarData;
}

mod snapshot_tdd {
    #![allow(
        clippy::field_reassign_with_default,
        clippy::needless_range_loop,
        clippy::type_complexity,
        clippy::len_zero,
        clippy::unnecessary_map_or
    )]
    use super::bi_snapshot_rules::{BiSnapshotMinimalFacts, assert_bi_snapshot_minimal_facts};
    /// KLU: 捕获长度并在恢复后重新推进尾部。
    use anyhow::{Context, Result as TestResult, anyhow, ensure};
    use chan_core::bar_generator::BarData;
    use chan_core::{
        AnalysisContext, BSPointType, CBSPointList, CFreq, CMultiChan, CSeg, CSegConfig,
        CSegListChan, ChanConfig, ChanEngine, ChanEngineInternalExt, Direction, Element,
        ElementProvider, EngineSnapshot, FxType, KLineCombineDir, KLineType, KLineUnit,
        LeftSegMethod, MetricModelEnum, SegProvider, SegReason, SegType, ZSAlgo, ZSConfig, ZSList,
        ZSProvider,
    };
    use chrono::{Duration, TimeZone, Utc};
    use std::collections::HashMap;

    /// 构造简化 KLineUnit 用于分支覆盖
    fn build_bar(idx: usize) -> TestResult<KLineUnit> {
        let time = idx as i64;
        let open = 100.0 + idx as f64 * 0.5;
        let close = open + if idx % 2 == 0 { 0.4 } else { -0.2 };
        let high = open.max(close) + 0.6;
        let low = open.min(close) - 0.6;

        Ok(KLineUnit::new(
            idx,
            CFreq::from_kl_type(KLineType::Min1),
            time,
            open,
            high,
            low,
            close,
            None,
            true,
        )?)
    }

    /// split_first_* 分支：首段拆分。
    #[test]
    fn snapshot_segment_split_first_branch_restores() -> TestResult<()> {
        let mut ctx = AnalysisContext::default();
        // 构造 5 根简化的 K 线与交替分型，确保可生成四支笔
        for idx in 0..6 {
            let base = 100.0 + idx as f64 * 2.0;
            ctx.klus.push(KLineUnit::new(
                idx,
                CFreq::from_kl_type(KLineType::Min1),
                idx as i64,
                base,
                base + 1.5,
                base - 1.5,
                base + 0.5,
                None,
                true,
            )?);
        }

        let klc_spec = [
            (FxType::Bottom, KLineCombineDir::Up, 101.0, 98.5),
            (FxType::Top, KLineCombineDir::Down, 110.0, 104.0),
            (FxType::Bottom, KLineCombineDir::Up, 103.0, 95.0),
            (FxType::Top, KLineCombineDir::Down, 115.0, 106.0),
            (FxType::Bottom, KLineCombineDir::Up, 104.0, 96.0),
            (FxType::Top, KLineCombineDir::Down, 118.0, 108.0),
        ];

        for (idx, (fx, dir, high, low)) in klc_spec.into_iter().enumerate() {
            let mut klc = chan_core::CKLine::new(idx, &ctx.klus[idx], dir);
            klc.fx_type = fx;
            klc.high = high;
            klc.low = low;
            klc.klu_start_idx = idx;
            klc.klu_end_idx = idx;
            ctx.klcs.push(klc);
        }

        let bis = vec![
            chan_core::CBi::new(0, &ctx.klcs[0], &ctx.klcs[1], true)?,
            chan_core::CBi::new(1, &ctx.klcs[1], &ctx.klcs[2], true)?,
            chan_core::CBi::new(2, &ctx.klcs[2], &ctx.klcs[3], true)?,
            chan_core::CBi::new(3, &ctx.klcs[3], &ctx.klcs[4], true)?,
            chan_core::CBi::new(4, &ctx.klcs[4], &ctx.klcs[5], true)?,
        ];
        ctx.bis = bis;

        let mut seg_list = CSegListChan::<chan_core::CBi>::new(CSegConfig::default(), SegType::Bi);

        seg_list
            .seg_list_comm
            .add_new_seg(&mut ctx, 4, false, None, true, SegReason::Normal)?;

        assert_eq!(ctx.segs.len(), 2, "split_first_* 应创建 2 条线段");
        assert_eq!(ctx.segs[0].reason, SegReason::SplitFirst1st);
        assert_eq!(ctx.segs[1].reason, SegReason::SplitFirst2nd);

        let snapshot = seg_list.take_snapshot(&ctx);

        // 模拟恢复前的污染：修改 reason 并清除笔上的引用
        ctx.segs[0].reason = SegReason::Normal;
        if let Some(seg) = ctx.segs.get_mut(1) {
            seg.element_list.retain(|idx| *idx != 4);
        }
        for bi in ctx.bis.iter_mut() {
            bi.set_seg_idx(None);
            bi.set_parent_seg_idx(None);
        }

        seg_list.restore_snapshot(&mut ctx, &snapshot);

        assert_eq!(ctx.segs.len(), 2, "恢复后应回到 2 条线段");
        let reasons: Vec<_> = ctx.segs.iter().map(|seg| seg.reason).collect();
        assert_eq!(
            reasons,
            vec![SegReason::SplitFirst1st, SegReason::SplitFirst2nd],
            "恢复后的 split_first_* 线段集合不正确"
        );

        Ok(())
    }

    /// do_init: 触发“最后一支确定线段第三元素包含虚笔”路径。
    #[test]
    fn snapshot_segment_do_init_third_element_pop() -> TestResult<()> {
        let mut ctx = AnalysisContext::default();
        for idx in 0..6 {
            let base = 150.0 + idx as f64 * 1.8;
            ctx.klus.push(KLineUnit::new(
                idx,
                CFreq::from_kl_type(KLineType::Min1),
                idx as i64,
                base,
                base + 1.4,
                base - 1.4,
                base + 0.2,
                None,
                true,
            )?);
        }

        let klc_spec = [
            (FxType::Bottom, KLineCombineDir::Up, 151.0, 148.0),
            (FxType::Top, KLineCombineDir::Down, 160.0, 154.0),
            (FxType::Bottom, KLineCombineDir::Up, 153.0, 147.5),
            (FxType::Top, KLineCombineDir::Down, 163.0, 156.0),
            (FxType::Bottom, KLineCombineDir::Up, 155.0, 149.0),
            (FxType::Top, KLineCombineDir::Down, 165.0, 158.0),
        ];

        for (idx, (fx, dir, high, low)) in klc_spec.into_iter().enumerate() {
            let mut klc = chan_core::CKLine::new(idx, &ctx.klus[idx], dir);
            klc.fx_type = fx;
            klc.high = high;
            klc.low = low;
            klc.klu_start_idx = idx;
            klc.klu_end_idx = idx;
            ctx.klcs.push(klc);
        }

        let mut bis = Vec::new();
        for i in 0..5 {
            bis.push(chan_core::CBi::new(
                i,
                &ctx.klcs[i],
                &ctx.klcs[i + 1],
                true,
            )?);
        }
        ctx.bis = bis;

        ctx.bis[4].is_sure = false;
        // 确保用于 tail 段的起止笔方向一致，符合 sure 段的构造约束
        ctx.bis[3].direction = Direction::Down;
        ctx.bis[4].direction = Direction::Down;

        let mut seg_list = CSegListChan::<chan_core::CBi>::new(CSegConfig::default(), SegType::Bi);

        seg_list.seg_list_comm.add_new_seg(
            &mut ctx,
            2,
            true,
            Some(Direction::Up),
            true,
            SegReason::Normal,
        )?;
        seg_list.seg_list_comm.add_new_seg(
            &mut ctx,
            4,
            true,
            Some(Direction::Down),
            true,
            SegReason::Normal,
        )?;

        let original_len = ctx.segs.len();
        ensure!(original_len >= 2, "样本应创建至少两条线段");

        {
            let last_seg = ctx.segs.last_mut().expect("缺少尾段用于 do_init 测试");
            last_seg.is_sure = true;
            last_seg.last_eigen_third_element_idx = Some(4);
            last_seg.last_eigen_third_was_sure = false;
        }

        let snapshot = seg_list.take_snapshot(&ctx);
        let reasons_before: Vec<_> = ctx.segs.iter().map(|seg| seg.reason).collect();
        let last_seg_before = ctx.segs.last().cloned().expect("捕获前缺少最后一条线段");

        seg_list.do_init(&mut ctx);
        assert_eq!(
            ctx.segs.len(),
            original_len - 1,
            "do_init 应弹出最后确认线段"
        );

        let mut placeholder = last_seg_before.clone();
        placeholder.reason = SegReason::CollectLeft0;
        ctx.segs.push(placeholder);

        seg_list.restore_snapshot(&mut ctx, &snapshot);

        assert_eq!(ctx.segs.len(), original_len, "恢复后线段数量应回到原始值");
        let reasons_after: Vec<_> = ctx.segs.iter().map(|seg| seg.reason).collect();
        assert_eq!(reasons_after, reasons_before, "恢复后 reason 不一致");

        Ok(())
    }

    /// do_init: 当第三特征元素的实时确认状态从“已确认”漂移为“不确认”时，
    /// 已确认尾段也必须被弹出，且恢复后状态要回到捕获时。
    #[test]
    fn snapshot_segment_do_init_current_third_sure_drift_pop() -> TestResult<()> {
        let mut ctx = AnalysisContext::default();
        for idx in 0..6 {
            let base = 180.0 + idx as f64 * 1.6;
            ctx.klus.push(KLineUnit::new(
                idx,
                CFreq::from_kl_type(KLineType::Min1),
                idx as i64,
                base,
                base + 1.3,
                base - 1.3,
                base + 0.1,
                None,
                true,
            )?);
        }

        let klc_spec = [
            (FxType::Bottom, KLineCombineDir::Up, 181.0, 178.0),
            (FxType::Top, KLineCombineDir::Down, 190.0, 184.0),
            (FxType::Bottom, KLineCombineDir::Up, 183.0, 177.5),
            (FxType::Top, KLineCombineDir::Down, 193.0, 186.0),
            (FxType::Bottom, KLineCombineDir::Up, 185.0, 179.0),
            (FxType::Top, KLineCombineDir::Down, 195.0, 188.0),
        ];

        for (idx, (fx, dir, high, low)) in klc_spec.into_iter().enumerate() {
            let mut klc = chan_core::CKLine::new(idx, &ctx.klus[idx], dir);
            klc.fx_type = fx;
            klc.high = high;
            klc.low = low;
            klc.klu_start_idx = idx;
            klc.klu_end_idx = idx;
            ctx.klcs.push(klc);
        }

        let mut bis = Vec::new();
        for i in 0..5 {
            bis.push(chan_core::CBi::new(
                i,
                &ctx.klcs[i],
                &ctx.klcs[i + 1],
                true,
            )?);
        }
        ctx.bis = bis;
        ctx.bis[4].is_sure = false;
        ctx.bis[3].direction = Direction::Down;
        ctx.bis[4].direction = Direction::Down;

        let mut seg_list = CSegListChan::<chan_core::CBi>::new(CSegConfig::default(), SegType::Bi);
        seg_list.seg_list_comm.add_new_seg(
            &mut ctx,
            2,
            true,
            Some(Direction::Up),
            true,
            SegReason::Normal,
        )?;
        seg_list.seg_list_comm.add_new_seg(
            &mut ctx,
            4,
            true,
            Some(Direction::Down),
            true,
            SegReason::Normal,
        )?;

        let original_len = ctx.segs.len();
        ensure!(original_len >= 2, "样本应创建至少两条线段");

        {
            let last_seg = ctx.segs.last_mut().expect("缺少尾段用于漂移测试");
            last_seg.is_sure = true;
            last_seg.last_eigen_third_element_idx = Some(4);
            last_seg.last_eigen_third_was_sure = true;
        }

        let snapshot = seg_list.take_snapshot(&ctx);
        let reasons_before: Vec<_> = ctx.segs.iter().map(|seg| seg.reason).collect();

        seg_list.do_init(&mut ctx);
        assert_eq!(
            ctx.segs.len(),
            original_len - 1,
            "第三特征元素实时确认状态漂移为不确认时，do_init 应弹出尾段"
        );

        seg_list.restore_snapshot(&mut ctx, &snapshot);

        assert_eq!(ctx.segs.len(), original_len, "恢复后线段数量应回到原始值");
        let reasons_after: Vec<_> = ctx.segs.iter().map(|seg| seg.reason).collect();
        assert_eq!(reasons_after, reasons_before, "恢复后 reason 应保持一致");

        Ok(())
    }

    /// left_method = All：collect_left_0 / collect_left_1 分支同时覆盖。
    #[test]
    fn snapshot_segment_collect_left_all_branches() -> TestResult<()> {
        fn build_collect_left_context(
            last_bi_matches: bool,
        ) -> TestResult<(AnalysisContext, CSegListChan<chan_core::CBi>)> {
            let mut ctx = AnalysisContext::default();
            for idx in 0..6 {
                let base = 200.0 + idx as f64 * 1.5;
                ctx.klus.push(KLineUnit::new(
                    idx,
                    CFreq::from_kl_type(KLineType::Min1),
                    idx as i64,
                    base,
                    base + 1.2,
                    base - 1.2,
                    base + 0.3,
                    None,
                    true,
                )?);
            }

            let specs_match = [
                (FxType::Bottom, KLineCombineDir::Up, 201.0, 198.0),
                (FxType::Top, KLineCombineDir::Down, 210.0, 205.0),
                (FxType::Bottom, KLineCombineDir::Up, 203.0, 197.0),
                (FxType::Top, KLineCombineDir::Down, 212.0, 206.0),
                (FxType::Bottom, KLineCombineDir::Up, 204.0, 198.5),
                (FxType::Top, KLineCombineDir::Down, 214.0, 207.0),
            ];
            let specs_diff = [
                (FxType::Bottom, KLineCombineDir::Up, 201.0, 198.0),
                (FxType::Top, KLineCombineDir::Down, 210.0, 205.0),
                (FxType::Bottom, KLineCombineDir::Up, 203.0, 197.0),
                (FxType::Top, KLineCombineDir::Down, 212.0, 206.0),
                (FxType::Top, KLineCombineDir::Down, 213.0, 207.5),
                (FxType::Bottom, KLineCombineDir::Up, 205.0, 198.2),
            ];

            let specs = if last_bi_matches {
                specs_match
            } else {
                specs_diff
            };

            for (idx, (fx, dir, high, low)) in specs.into_iter().enumerate() {
                let mut klc = chan_core::CKLine::new(idx, &ctx.klus[idx], dir);
                klc.fx_type = fx;
                klc.high = high;
                klc.low = low;
                klc.klu_start_idx = idx;
                klc.klu_end_idx = idx;
                ctx.klcs.push(klc);
            }

            let mut bis = Vec::new();
            for i in 0..5 {
                bis.push(chan_core::CBi::new(
                    i,
                    &ctx.klcs[i],
                    &ctx.klcs[i + 1],
                    true,
                )?);
            }
            ctx.bis = bis;

            let mut seg_list = CSegListChan::<chan_core::CBi>::new(
                CSegConfig {
                    left_seg_method: LeftSegMethod::All,
                    ..CSegConfig::default()
                },
                SegType::Bi,
            );

            seg_list.seg_list_comm.add_new_seg(
                &mut ctx,
                2,
                true,
                Some(Direction::Up),
                true,
                SegReason::Normal,
            )?;

            Ok((ctx, seg_list))
        }

        // collect_left_1：末笔方向与当前线段方向一致
        let (mut ctx_same, mut seg_same) = build_collect_left_context(true)?;
        seg_same.seg_list_comm.collect_left_as_seg(&mut ctx_same)?;
        let snapshot_same = seg_same.take_snapshot(&ctx_same);
        ensure!(
            ctx_same
                .segs
                .iter()
                .any(|seg| seg.reason == SegReason::CollectLeft1),
            "collect_left_1 分支未触发"
        );
        ctx_same
            .segs
            .iter_mut()
            .filter(|seg| seg.reason == SegReason::CollectLeft1)
            .for_each(|seg| seg.reason = SegReason::Normal);
        seg_same.restore_snapshot(&mut ctx_same, &snapshot_same);
        ensure!(
            ctx_same
                .segs
                .iter()
                .any(|seg| seg.reason == SegReason::CollectLeft1),
            "collect_left_1 恢复失败"
        );

        // collect_left_0：末笔方向与线段方向相反
        let (mut ctx_diff, mut seg_diff) = build_collect_left_context(false)?;
        seg_diff.seg_list_comm.collect_left_as_seg(&mut ctx_diff)?;
        let snapshot_diff = seg_diff.take_snapshot(&ctx_diff);
        ensure!(
            ctx_diff
                .segs
                .iter()
                .any(|seg| seg.reason == SegReason::CollectLeft0),
            "collect_left_0 分支未触发"
        );
        ctx_diff
            .segs
            .iter_mut()
            .filter(|seg| seg.reason == SegReason::CollectLeft0)
            .for_each(|seg| seg.reason = SegReason::Normal);
        seg_diff.restore_snapshot(&mut ctx_diff, &snapshot_diff);
        ensure!(
            ctx_diff
                .segs
                .iter()
                .any(|seg| seg.reason == SegReason::CollectLeft0),
            "collect_left_0 恢复失败"
        );

        Ok(())
    }

    fn build_bar_with_type(idx: usize, kl_type: KLineType) -> TestResult<KLineUnit> {
        let time = idx as i64 * 300; // 间隔更大，避免时间重叠
        let open = 200.0 + idx as f64 * 1.0;
        let close = if idx % 2 == 0 { open + 2.0 } else { open - 1.5 };
        let high = open.max(close) + 1.0;
        let low = open.min(close) - 1.0;

        Ok(KLineUnit::new(
            idx,
            CFreq::from_kl_type(kl_type),
            time,
            open,
            high,
            low,
            close,
            None,
            true,
        )?)
    }

    fn build_custom_bar(
        idx: usize,
        kl_type: KLineType,
        open: f64,
        high: f64,
        low: f64,
        close: f64,
    ) -> TestResult<KLineUnit> {
        Ok(KLineUnit::new(
            idx,
            CFreq::from_kl_type(kl_type),
            idx as i64 * 600,
            open,
            high,
            low,
            close,
            None,
            true,
        )?)
    }

    #[test]
    fn snapshot_klu_truncate_restores_tail() -> TestResult<()> {
        let config = ChanConfig::default();
        let mut baseline = ChanEngine::new(config.clone());
        let mut rewind = ChanEngine::new(config);

        let bars = [build_bar(0)?, build_bar(1)?, build_bar(2)?];

        // baseline 先完成全量写入，作为对照组
        for bar in &bars {
            baseline.on_bar(bar)?;
        }

        // rewind 仅推进前两根，并捕获快照
        rewind.on_bar(&bars[0])?;
        rewind.on_bar(&bars[1])?;

        let snapshot = capture_snapshot_and_assert(&mut rewind);
        let klu_len_before = rewind.context().klus.len();

        // 推进第三根后立刻回滚
        rewind.on_bar(&bars[2])?;
        assert_eq!(rewind.context().klus.len(), 3, "推进三根后应有 3 条 KLU");

        rewind.restore_snapshot(&snapshot);

        assert_eq!(
            rewind.context().klus.len(),
            klu_len_before,
            "restore_snapshot 应将 KLU 长度恢复到捕获时"
        );

        // 再次推进第三根，并比较与 baseline 的 KLU 序列完全一致
        rewind.on_bar(&bars[2])?;

        let expect = &baseline.context().klus;
        let actual = &rewind.context().klus;

        assert_eq!(expect.len(), actual.len(), "restore 后再推进的长度必须吻合");
        for (lhs, rhs) in expect.iter().zip(actual.iter()) {
            assert_eq!(lhs.idx, rhs.idx, "KLU idx mismatch");
            assert_eq!(lhs.time, rhs.time, "KLU time mismatch");
            assert!((lhs.open - rhs.open).abs() < f64::EPSILON, "open mismatch");
            assert!((lhs.high - rhs.high).abs() < f64::EPSILON, "high mismatch");
            assert!((lhs.low - rhs.low).abs() < f64::EPSILON, "low mismatch");
            assert!(
                (lhs.close - rhs.close).abs() < f64::EPSILON,
                "close mismatch"
            );
        }

        Ok(())
    }

    #[test]
    fn snapshot_single_engine_timing_sequence() -> TestResult<()> {
        let config = ChanConfig::default();
        let mut direct = ChanEngine::new(config.clone());
        let mut rewind = ChanEngine::new(config);

        let seed = [build_bar(0)?, build_bar(1)?, build_bar(2)?];
        for bar in &seed {
            direct.on_bar(bar)?;
            rewind.on_bar(bar)?;
        }

        let unfinished = build_custom_bar(3, KLineType::Min5, 205.0, 206.0, 204.5, 205.2)?;
        let finished = build_custom_bar(3, KLineType::Min5, 205.0, 208.5, 203.8, 207.4)?;

        direct.on_bar(&finished)?;

        let snapshot = capture_snapshot_and_assert(&mut rewind);
        rewind.on_bar(&unfinished)?;
        rewind.restore_snapshot(&snapshot);
        rewind.cal_seg_and_zs()?;
        rewind.on_bar(&finished)?;

        assert_engine_state_eq(&mut direct, &mut rewind)?;
        Ok(())
    }

    /// 多周期：自动快照与基线对齐。
    #[test]
    fn snapshot_multi_engine_timing_sequence() -> TestResult<()> {
        let freqs = vec![CFreq::parse("1m")?, CFreq::parse("5m")?];
        multi_engine_timing_with_freqs(&freqs)
    }

    /// 多周期：扩展至 1m/5m/30m/4h 组合。
    #[test]
    fn snapshot_multi_engine_timing_sequence_extended() -> TestResult<()> {
        let freqs = vec![
            CFreq::parse("1m")?,
            CFreq::parse("5m")?,
            CFreq::parse("30m")?,
            CFreq::parse("4h")?,
        ];
        multi_engine_timing_with_freqs(&freqs)
    }

    fn multi_engine_timing_with_freqs(freqs: &[CFreq]) -> TestResult<()> {
        let base_freq = freqs
            .iter()
            .min_by_key(|freq| freq.to_seconds())
            .copied()
            .ok_or_else(|| anyhow!("freqs 不能为空"))?;

        let mut configs = HashMap::new();
        for freq in freqs {
            configs.insert(*freq, ChanConfig::default());
        }

        let mut baseline = CMultiChan::new(freqs.to_vec(), configs.clone(), Some(base_freq))?;
        baseline.set_auto_snapshot_enabled(false);

        let mut snapshot = CMultiChan::new(freqs.to_vec(), configs, Some(base_freq))?;
        snapshot.set_auto_snapshot_enabled(true);

        let max_freq = freqs
            .iter()
            .max_by_key(|freq| freq.to_seconds())
            .copied()
            .unwrap_or(base_freq);
        let horizon_minutes = (max_freq.to_seconds() / base_freq.to_seconds().max(60))
            .saturating_mul(6)
            .max(600) as usize;

        let start = Utc.with_ymd_and_hms(2024, 1, 1, 0, 0, 0).unwrap();
        let bars: Vec<_> = (0..horizon_minutes)
            .map(|idx| {
                let dt = start + Duration::minutes(idx as i64);
                let base = 100.0 + idx as f64 * 0.05;
                BarData::new(dt, base, base + 0.5, base - 0.5, base + 0.2, 50.0)
            })
            .collect();

        let mut committed_klus: HashMap<CFreq, usize> =
            freqs.iter().map(|freq| (*freq, 0)).collect();

        for bar in &bars {
            baseline.push_bar(bar)?;
            snapshot.push_bar(bar)?;

            compare_engine_for_freq(&baseline, &snapshot, &base_freq)
                .with_context(|| format!("freq={} 对齐至 dt={:?}", base_freq, bar.dt))?;

            for freq in freqs.iter().filter(|freq| **freq != base_freq) {
                let baseline_engine = baseline
                    .get_engine_by_freq(freq)
                    .ok_or_else(|| anyhow!(format!("baseline missing freq {freq}")))?;
                let current_len = baseline_engine.context().klus.len();
                let entry = committed_klus.entry(*freq).or_insert(0);
                if current_len > *entry {
                    compare_engine_for_freq(&baseline, &snapshot, freq)
                        .with_context(|| format!("freq={} 对齐至 dt={:?}", freq, bar.dt))?;
                    *entry = current_len;
                }
            }
        }

        // 数据流结束后，确保快照引擎回到最后一次确认态，避免未完成窗口影响末尾对齐
        snapshot.rollback_uncommitted();

        for freq in freqs {
            compare_engine_for_freq(&baseline, &snapshot, freq)
                .with_context(|| format!("freq={} 末尾对齐", freq))?;
            if *freq != base_freq {
                if let Some(engine) = baseline.get_engine_by_freq(freq) {
                    committed_klus.insert(*freq, engine.context().klus.len());
                }
            }
        }

        Ok(())
    }

    /// KLC: 保证倒数第二根 `fx_type` 与尾部 KLC 恢复一致。
    #[test]
    fn snapshot_klc_preserves_prev_fx_type() -> TestResult<()> {
        let config = ChanConfig::default();
        let mut baseline = ChanEngine::new(config.clone());
        let mut rewind = ChanEngine::new(config);

        // 构造三根 5m KLC：前两根确定，第三根作为尾部重放目标。
        let bar_a = build_bar_with_type(0, KLineType::Min5)?; // Up
        let bar_b = build_bar_with_type(1, KLineType::Min5)?; // Down
        let bar_c = build_bar_with_type(2, KLineType::Min5)?; // 尾部

        for bar in [&bar_a, &bar_b, &bar_c] {
            baseline.on_bar(bar)?;
        }

        rewind.on_bar(&bar_a)?;
        rewind.on_bar(&bar_b)?;

        // 记录倒数第二根 fx_type，稍后比对
        let prev_fx = rewind
            .context()
            .klcs
            .get(rewind.context().klcs.len().saturating_sub(2))
            .map(|klc| klc.fx_type);

        let snapshot = capture_snapshot_and_assert(&mut rewind);

        rewind.on_bar(&bar_c)?;
        assert_eq!(rewind.context().klcs.len(), 3, "尾部推进后应有 3 根 KLC");

        rewind.restore_snapshot(&snapshot);

        assert_eq!(rewind.context().klcs.len(), 2, "恢复后应回到 2 根 KLC");
        let restored_prev_fx = rewind
            .context()
            .klcs
            .get(rewind.context().klcs.len().saturating_sub(1))
            .map(|klc| klc.fx_type);
        assert_eq!(
            restored_prev_fx, prev_fx,
            "倒数第二根 fx_type 必须随快照恢复"
        );

        rewind.on_bar(&bar_c)?;

        let expect = &baseline.context().klcs;
        let actual = &rewind.context().klcs;

        assert_eq!(expect.len(), actual.len(), "KLC 数量不一致");
        for (lhs, rhs) in expect.iter().zip(actual.iter()) {
            assert_eq!(lhs.idx, rhs.idx, "KLC idx mismatch");
            assert_eq!(lhs.klu_start_idx, rhs.klu_start_idx, "start mismatch");
            assert_eq!(lhs.klu_end_idx, rhs.klu_end_idx, "end mismatch");
            assert_eq!(lhs.direction, rhs.direction, "direction mismatch");
            assert_eq!(lhs.fx_type, rhs.fx_type, "fx_type mismatch");
        }

        Ok(())
    }

    /// 笔: 虚笔撤销后的尾部恢复。
    fn sample_pen_bars() -> TestResult<Vec<KLineUnit>> {
        sample_from_csv("../test_data/klu_1m.csv", 40)
    }

    const DEFAULT_SAMPLE_LIMIT: usize = 20_000;

    /// 解析测试数据路径，优先使用仓库内 `test_data/`，兼容历史的 `../test_data/` 写法。
    fn resolve_test_data_path(path: &str) -> std::path::PathBuf {
        chan_core::common::resolve_runtime_path(path)
    }

    fn sample_from_csv(path: &str, limit: usize) -> TestResult<Vec<KLineUnit>> {
        use csv::ReaderBuilder;

        let csv_path = resolve_test_data_path(path);
        let mut reader = ReaderBuilder::new()
            .has_headers(true)
            .from_path(&csv_path)?;
        let mut bars = Vec::new();
        let max_len = if limit == 0 {
            DEFAULT_SAMPLE_LIMIT
        } else {
            limit
        };
        for (idx, record) in reader.records().enumerate() {
            let record = record?;
            if idx >= max_len {
                break;
            }

            let ts = record
                .get(0)
                .ok_or_else(|| anyhow::anyhow!("missing time column"))?;
            let dt = chrono::NaiveDateTime::parse_from_str(ts, "%Y-%m-%d %H:%M:%S")?
                .and_utc()
                .timestamp_millis();
            let open: f64 = record.get(1).unwrap().parse()?;
            let high: f64 = record.get(2).unwrap().parse()?;
            let low: f64 = record.get(3).unwrap().parse()?;
            let close: f64 = record.get(4).unwrap().parse()?;

            bars.push(KLineUnit::new(
                idx,
                CFreq::from_kl_type(KLineType::Min1),
                dt,
                open,
                high,
                low,
                close,
                None,
                true,
            )?);
        }
        Ok(bars)
    }

    fn build_bzs_context(
        specs: &[(FxType, KLineCombineDir, f64, f64)],
    ) -> TestResult<AnalysisContext> {
        use chan_core::{CKLine, KLineCombineDir};

        ensure!(specs.len() >= 3, "构造中枢上下文至少需要 3 个 KLC 节点");

        let mut ctx = AnalysisContext::default();
        for (idx, (fx, dir, high, low)) in specs.iter().enumerate() {
            let open = (high + low) / 2.0;
            let close = if matches!(dir, KLineCombineDir::Up) {
                open + 0.3
            } else {
                open - 0.3
            };
            ctx.klus.push(KLineUnit::new(
                idx,
                CFreq::from_kl_type(KLineType::Min1),
                idx as i64 * 600,
                open,
                *high,
                *low,
                close,
                None,
                true,
            )?);

            let mut klc = CKLine::new(idx, &ctx.klus[idx], *dir);
            klc.fx_type = *fx;
            klc.high = *high;
            klc.low = *low;
            klc.klu_start_idx = idx;
            klc.klu_end_idx = idx;
            ctx.klcs.push(klc);
        }

        let mut bis = Vec::new();
        for i in 0..(specs.len() - 1) {
            let mut bi = chan_core::CBi::new(i, &ctx.klcs[i], &ctx.klcs[i + 1], true)?;
            bi.seg_idx = None;
            bi.parent_seg_idx = None;
            if i + 1 < specs.len() - 1 {
                bi.set_next_idx(Some(i + 1));
            }
            bis.push(bi);
        }
        ctx.bis = bis;

        Ok(ctx)
    }

    fn attach_segments(
        ctx: &mut AnalysisContext,
        segments: &[(usize, usize, Direction, bool, SegReason)],
    ) -> TestResult<()> {
        ctx.segs.clear();
        for (seg_id, &(start, end, dir, is_sure, reason)) in segments.iter().enumerate() {
            let mut seg =
                CSeg::<chan_core::CBi>::new(ctx, seg_id, start, end, is_sure, None, reason)?;
            seg.dir = dir;
            seg.element_list = (start..=end).collect();
            ctx.segs.push(seg);
        }

        // 先提取线段到笔的映射，再批量写回，避免同时持有 `ctx.segs` 的只读借用和 `ctx.bis` 的可变借用。
        let seg_bi_links: Vec<_> = ctx
            .segs
            .iter()
            .flat_map(|seg| {
                seg.element_list
                    .iter()
                    .copied()
                    .map(move |bi_idx| (seg.id, bi_idx))
            })
            .collect();
        for (seg_id, bi_idx) in seg_bi_links {
            if let Some(bi) = ctx.bis.get_mut(bi_idx) {
                bi.set_seg_idx(Some(seg_id));
                bi.set_parent_seg_idx(Some(seg_id));
            }
        }

        Ok(())
    }

    #[test]
    fn snapshot_pen_virtual_tail() -> TestResult<()> {
        let config = ChanConfig::default();
        let mut baseline = ChanEngine::new(config.clone());
        let mut rewind = ChanEngine::new(config);

        let bars = sample_pen_bars()?;

        for bar in &bars {
            baseline.on_bar(bar)?;
        }

        let mut capture_idx = None;
        for (idx, bar) in bars.iter().enumerate() {
            rewind.on_bar(bar)?;
            if rewind.context().bis.len() >= 1 {
                capture_idx = Some(idx);
                break;
            }
        }

        let capture_idx = capture_idx.expect("测试数据不足以形成笔");
        let bis_len_before = rewind.context().bis.len();
        // 当前正式实现统一保留 4 支尾笔；测试骨架需与主实现保持同一口径。
        let tail_len = bis_len_before.min(4);
        let mut tail: Vec<_> = rewind
            .context()
            .bis
            .iter()
            .rev()
            .take(tail_len)
            .cloned()
            .collect();
        tail.reverse();

        let snapshot = capture_snapshot_and_assert(&mut rewind);

        let next_idx = capture_idx + 1;
        assert!(next_idx < bars.len(), "缺少尾部测试数据");
        rewind.on_bar(&bars[next_idx])?;

        rewind.restore_snapshot(&snapshot);

        assert_eq!(
            rewind.context().bis.len(),
            bis_len_before,
            "恢复后笔数量应一致"
        );

        let restored_tail: Vec<_> = rewind
            .context()
            .bis
            .iter()
            .skip(bis_len_before - tail_len)
            .cloned()
            .collect();
        for (lhs, rhs) in tail.iter().zip(restored_tail.iter()) {
            assert_eq!(lhs.idx, rhs.idx, "恢复后笔 idx 不一致");
            assert_eq!(
                lhs.begin_klc_idx, rhs.begin_klc_idx,
                "恢复后笔 begin 不一致"
            );
            assert_eq!(lhs.end_klc_idx, rhs.end_klc_idx, "恢复后笔 end 不一致");
            assert_eq!(lhs.direction, rhs.direction, "恢复后笔方向不一致");
            assert_eq!(lhs.is_sure, rhs.is_sure, "恢复后笔确认状态不一致");
        }

        for idx in next_idx..bars.len() {
            rewind.on_bar(&bars[idx])?;
        }

        let expect = &baseline.context().bis;
        let actual = &rewind.context().bis;

        assert_eq!(expect.len(), actual.len(), "笔数量不一致");
        for (lhs, rhs) in expect.iter().zip(actual.iter()) {
            assert_eq!(lhs.idx, rhs.idx, "笔 idx mismatch");
            assert_eq!(lhs.begin_klc_idx, rhs.begin_klc_idx, "begin mismatch");
            assert_eq!(lhs.end_klc_idx, rhs.end_klc_idx, "end mismatch");
            assert_eq!(lhs.direction, rhs.direction, "direction mismatch");
            assert_eq!(lhs.is_sure, rhs.is_sure, "is_sure mismatch");
        }

        Ok(())
    }

    /// 笔：update_peak 分支（尾笔 end_klc_idx 被重写）。
    #[test]
    fn snapshot_bi_peak_update_restores() -> TestResult<()> {
        let mut config = ChanConfig::default();
        config.bi_config.bi_allow_sub_peak = false;
        config.bi_config.is_strict = false;
        config.bi_config.gap_as_kl = true;
        let bars = sample_from_csv("../test_data/klu_1m.csv", 0)?;

        let event_idx = find_peak_update_index(&bars, &config)?;
        let final_idx = usize::min(event_idx + 5, bars.len() - 1);

        let mut baseline = ChanEngine::new(config.clone());
        for bar in bars.iter().take(final_idx + 1) {
            baseline.on_bar(bar)?;
        }

        let mut rewind = ChanEngine::new(config.clone());
        for bar in bars.iter().take(event_idx) {
            rewind.on_bar(bar)?;
        }

        let snapshot = capture_snapshot_and_assert(&mut rewind);
        let pre_len = rewind.context().bis.len();
        let pre_last = rewind
            .context()
            .bis
            .last()
            .cloned()
            .ok_or_else(|| anyhow!("捕获 update_peak 前缺少尾笔"))?;
        let pre_end = pre_last.end_klc_idx;

        rewind.on_bar(&bars[event_idx])?;

        let post_last = rewind
            .context()
            .bis
            .last()
            .cloned()
            .ok_or_else(|| anyhow!("update_peak 执行后缺少尾笔"))?;
        assert_eq!(
            rewind.context().bis.len(),
            pre_len,
            "update_peak 不应新增笔"
        );
        assert_eq!(post_last.idx, pre_last.idx, "update_peak 不应替换尾笔 idx");
        assert_ne!(
            post_last.end_klc_idx, pre_end,
            "update_peak 应更新尾笔 end_klc_idx"
        );

        rewind.restore_snapshot(&snapshot);
        rewind.cal_seg_and_zs()?;

        let restored_last = rewind
            .context()
            .bis
            .last()
            .cloned()
            .ok_or_else(|| anyhow!("恢复后缺少尾笔"))?;
        assert_eq!(rewind.context().bis.len(), pre_len, "恢复后笔数量不一致");
        assert_eq!(
            restored_last.end_klc_idx, pre_end,
            "恢复后尾笔 end_klc_idx 未回滚"
        );

        rewind.on_bar(&bars[event_idx])?;
        let replay_last = rewind
            .context()
            .bis
            .last()
            .cloned()
            .ok_or_else(|| anyhow!("重放后缺少尾笔"))?;
        assert_eq!(replay_last.idx, post_last.idx, "重放后尾笔 idx 不一致");
        assert_eq!(
            replay_last.end_klc_idx, post_last.end_klc_idx,
            "重放后尾笔 end_klc_idx 不一致"
        );

        if event_idx < final_idx {
            for idx in event_idx + 1..=final_idx {
                rewind.on_bar(&bars[idx])?;
            }
        }

        assert_bi_lists_eq(&baseline.context().bis, &rewind.context().bis);

        Ok(())
    }

    /// 笔：try_create_first_bi 失败后快照回滚仍保持 free_klc_lst。
    #[test]
    fn snapshot_bi_free_list_on_first_bi_failure() -> TestResult<()> {
        let mut config = ChanConfig::default();
        config.bi_config.is_strict = false;
        let bars = sample_from_csv("../test_data/klu_1m.csv", 0)?;

        let mut engine = ChanEngine::new(config.clone());
        let mut anchor_idx = None;
        for (idx, bar) in bars.iter().enumerate() {
            engine.on_bar(bar)?;
            if engine.context().bis.is_empty() {
                let snap = capture_snapshot_and_assert(&mut engine);
                if let Some(bi_snap) = snap.bi_snapshot() {
                    if bi_snap.free_klc_lst().len() >= 2 {
                        anchor_idx = Some(idx);
                        break;
                    }
                }
            }
        }
        let anchor_idx = anchor_idx.ok_or_else(|| anyhow!("未找到满足 free_klc 条件的数据"))?;
        let event_idx = anchor_idx + 1;
        ensure!(event_idx < bars.len(), "样本不足以继续执行一次 on_bar");

        let mut baseline = ChanEngine::new(config.clone());
        for bar in bars.iter().take(event_idx + 1) {
            baseline.on_bar(bar)?;
        }

        let mut rewind = ChanEngine::new(config.clone());
        for bar in bars.iter().take(anchor_idx + 1) {
            rewind.on_bar(bar)?;
        }

        let snapshot = capture_snapshot_and_assert(&mut rewind);
        rewind.on_bar(&bars[event_idx])?;
        let rewind_after_snap = capture_snapshot_and_assert(&mut rewind);

        rewind.restore_snapshot(&snapshot);
        rewind.cal_seg_and_zs()?;
        rewind.on_bar(&bars[event_idx])?;
        let rewind_replay_snap = capture_snapshot_and_assert(&mut rewind);

        let base_snap = capture_snapshot_and_assert(&mut baseline);

        let after_free = rewind_after_snap
            .bi_snapshot()
            .map(|snap| snap.free_klc_lst().to_vec())
            .unwrap_or_default();
        let replay_free = rewind_replay_snap
            .bi_snapshot()
            .map(|snap| snap.free_klc_lst().to_vec())
            .unwrap_or_default();
        let base_free = base_snap
            .bi_snapshot()
            .map(|snap| snap.free_klc_lst().to_vec())
            .unwrap_or_default();

        assert_eq!(after_free, replay_free, "快照重放后 free_klc_lst 不一致");
        assert_eq!(replay_free, base_free, "重放结果与基线 free_klc_lst 不一致");
        assert_bi_lists_eq(&baseline.context().bis, &rewind.context().bis);

        Ok(())
    }

    /// 笔：delete_virtual_bi 处理多 sure_end 虚笔的恢复。
    #[test]
    fn snapshot_bi_delete_virtual_multi_sure_restores() -> TestResult<()> {
        let config = ChanConfig::default();
        let bars = sample_from_csv("../test_data/klu_1m.csv", 0)?;

        let anchor_idx = find_virtual_multi_sure_index(&bars, &config)?;
        ensure!(
            anchor_idx + 1 < bars.len(),
            "样本不足以触发 delete_virtual_bi"
        );
        let final_idx = usize::min(anchor_idx + 6, bars.len() - 1);

        let mut baseline = ChanEngine::new(config.clone());
        for bar in bars.iter().take(final_idx + 1) {
            baseline.on_bar(bar)?;
        }

        let mut rewind = ChanEngine::new(config.clone());
        for bar in bars.iter().take(anchor_idx + 1) {
            rewind.on_bar(bar)?;
        }

        let before_len = rewind.context().bis.len();
        let before_last = rewind
            .context()
            .bis
            .last()
            .cloned()
            .ok_or_else(|| anyhow!("缺少虚笔"))?;
        ensure!(!before_last.is_sure, "捕获状态必须是虚笔");
        ensure!(
            !before_last.sure_end.is_empty(),
            "虚笔应至少包含一个 sure_end"
        );

        let snapshot = capture_snapshot_and_assert(&mut rewind);
        let event_idx = anchor_idx + 1;

        rewind.on_bar(&bars[event_idx])?;
        let after_last = rewind
            .context()
            .bis
            .last()
            .cloned()
            .ok_or_else(|| anyhow!("执行 delete_virtual_bi 后缺少尾笔"))?;
        assert!(
            rewind.context().bis.len() >= before_len,
            "delete_virtual_bi 后笔数量不应减少"
        );
        assert!(after_last.is_sure, "虚笔应被拆分成确定笔");

        rewind.restore_snapshot(&snapshot);
        rewind.cal_seg_and_zs()?;

        let restored_last = rewind
            .context()
            .bis
            .last()
            .cloned()
            .ok_or_else(|| anyhow!("恢复后缺少尾笔"))?;
        assert_eq!(rewind.context().bis.len(), before_len, "恢复后笔数量不一致");
        assert_eq!(restored_last.idx, before_last.idx, "恢复后尾笔 idx 不一致");
        assert_eq!(
            restored_last.sure_end, before_last.sure_end,
            "恢复后 sure_end 未回滚"
        );
        assert_eq!(
            restored_last.end_klc_idx, before_last.end_klc_idx,
            "恢复后 end_klc_idx 未回滚"
        );
        assert!(!restored_last.is_sure, "恢复状态应保持虚笔");

        rewind.on_bar(&bars[event_idx])?;
        if event_idx < final_idx {
            for idx in event_idx + 1..=final_idx {
                rewind.on_bar(&bars[idx])?;
            }
        }

        assert_bi_lists_eq(&baseline.context().bis, &rewind.context().bis);

        Ok(())
    }

    /// 笔：delete_virtual_bi 无 sure_end 分支（纯虚笔被直接丢弃）。
    #[test]
    fn snapshot_bi_delete_virtual_empty_tail_restores() -> TestResult<()> {
        let mut config = ChanConfig::default();
        config.bi_config.bi_allow_sub_peak = false;
        let bars = sample_from_csv("../test_data/klu_1m.csv", 0)?;

        let anchor_idx = find_virtual_pen_without_sure_end_index(&bars, &config)?;
        ensure!(
            anchor_idx + 1 < bars.len(),
            "样本不足以验证 delete_virtual_bi 空分支"
        );
        let final_idx = usize::min(anchor_idx + 6, bars.len() - 1);

        let mut baseline = ChanEngine::new(config.clone());
        for bar in bars.iter().take(final_idx + 1) {
            baseline.on_bar(bar)?;
        }

        let mut rewind = ChanEngine::new(config.clone());
        for bar in bars.iter().take(anchor_idx + 1) {
            rewind.on_bar(bar)?;
        }

        let pre_len = rewind.context().bis.len();
        let pre_last = rewind
            .context()
            .bis
            .last()
            .cloned()
            .ok_or_else(|| anyhow!("捕获状态缺少虚笔"))?;
        ensure!(!pre_last.is_sure, "捕获状态必须是虚笔");
        ensure!(
            pre_last.sure_end.is_empty(),
            "该测试需覆盖 sure_end 为空的虚笔"
        );

        let snapshot = capture_snapshot_and_assert(&mut rewind);
        let event_idx = anchor_idx + 1;

        rewind.on_bar(&bars[event_idx])?;

        rewind.restore_snapshot(&snapshot);
        rewind.cal_seg_and_zs()?;

        let restored_last = rewind
            .context()
            .bis
            .last()
            .cloned()
            .ok_or_else(|| anyhow!("恢复后缺少笔"))?;
        assert_eq!(rewind.context().bis.len(), pre_len, "恢复后笔数量不一致");
        assert_eq!(restored_last.idx, pre_last.idx, "恢复后尾笔 idx 不一致");
        assert_eq!(
            restored_last.end_klc_idx, pre_last.end_klc_idx,
            "恢复后尾笔 end_klc_idx 不一致"
        );
        assert_eq!(
            restored_last.sure_end, pre_last.sure_end,
            "恢复后 sure_end 状态不一致"
        );
        assert!(!restored_last.is_sure, "恢复后应保持虚笔状态");

        rewind.on_bar(&bars[event_idx])?;
        if event_idx < final_idx {
            for idx in event_idx + 1..=final_idx {
                rewind.on_bar(&bars[idx])?;
            }
        }

        assert_bi_lists_eq(&baseline.context().bis, &rewind.context().bis);

        Ok(())
    }

    /// 笔：try_add_virtual_bi 循环追加虚笔的回滚一致性。
    #[test]
    fn snapshot_bi_try_add_virtual_loop_restores() -> TestResult<()> {
        let config = ChanConfig::default();
        let bars = sample_from_csv("../test_data/klu_1m.csv", 0)?;

        let event_idx = find_virtual_append_index(&bars, &config)?;
        ensure!(event_idx > 0, "事件索引异常");
        let final_idx = usize::min(event_idx + 5, bars.len() - 1);

        let mut baseline = ChanEngine::new(config.clone());
        for bar in bars.iter().take(final_idx + 1) {
            baseline.on_bar(bar)?;
        }

        let mut baseline_event = ChanEngine::new(config.clone());
        for bar in bars.iter().take(event_idx + 1) {
            baseline_event.on_bar(bar)?;
        }

        let mut rewind = ChanEngine::new(config.clone());
        for bar in bars.iter().take(event_idx) {
            rewind.on_bar(bar)?;
        }

        let snapshot = capture_snapshot_and_assert(&mut rewind);
        let bis_len_before = rewind.context().bis.len();

        rewind.on_bar(&bars[event_idx])?;
        assert_eq!(
            rewind.context().bis.len(),
            bis_len_before + 1,
            "try_add_virtual_bi 应追加一支虚笔"
        );
        let new_pen = rewind
            .context()
            .bis
            .last()
            .cloned()
            .ok_or_else(|| anyhow!("事件后缺少尾笔"))?;
        assert!(!new_pen.is_sure, "追加的尾笔应该是虚笔");

        rewind.restore_snapshot(&snapshot);
        rewind.cal_seg_and_zs()?;
        rewind.on_bar(&bars[event_idx])?;
        assert_bi_lists_eq(&baseline_event.context().bis, &rewind.context().bis);

        if event_idx < final_idx {
            for idx in event_idx + 1..=final_idx {
                rewind.on_bar(&bars[idx])?;
            }
        }

        assert_bi_lists_eq(&baseline.context().bis, &rewind.context().bis);

        Ok(())
    }

    /// 笔：update_peak(for_virtual=true) 分支（虚笔峰值回写）。
    #[test]
    fn snapshot_bi_virtual_peak_update_restores() -> TestResult<()> {
        let mut config = ChanConfig::default();
        config.bi_config.bi_allow_sub_peak = false;
        config.bi_config.gap_as_kl = true;
        let bars = sample_from_csv("../test_data/klu_1m.csv", 0)?;

        let event_idx = find_virtual_peak_update_index(&bars, &config)?;
        let final_idx = usize::min(event_idx + 5, bars.len() - 1);

        let mut baseline = ChanEngine::new(config.clone());
        for bar in bars.iter().take(final_idx + 1) {
            baseline.on_bar(bar)?;
        }

        let mut rewind = ChanEngine::new(config.clone());
        for bar in bars.iter().take(event_idx) {
            rewind.on_bar(bar)?;
        }

        let snapshot = capture_snapshot_and_assert(&mut rewind);
        let tail_before = rewind
            .context()
            .bis
            .last()
            .cloned()
            .ok_or_else(|| anyhow!("缺少尾笔"))?;
        let before_virtual = !tail_before.is_sure;
        let sure_len_before = tail_before.sure_end.len();

        rewind.on_bar(&bars[event_idx])?;
        let tail_after = rewind
            .context()
            .bis
            .last()
            .cloned()
            .ok_or_else(|| anyhow!("事件后缺少尾笔"))?;
        assert!(!tail_after.is_sure, "虚笔应该保持虚状态");
        assert_eq!(tail_after.idx, tail_before.idx, "虚笔索引不应变化");
        if before_virtual {
            assert_eq!(
                tail_after.sure_end.len(),
                sure_len_before + 1,
                "虚笔应追加 sure_end"
            );
        } else {
            assert!(
                tail_after.sure_end.len() >= 1,
                "虚笔应至少记录一个 sure_end"
            );
        }

        rewind.restore_snapshot(&snapshot);
        rewind.cal_seg_and_zs()?;
        rewind.on_bar(&bars[event_idx])?;

        let restored_tail = rewind
            .context()
            .bis
            .last()
            .cloned()
            .ok_or_else(|| anyhow!("重放后缺少尾笔"))?;
        assert_eq!(
            restored_tail.sure_end.len(),
            tail_after.sure_end.len(),
            "sure_end 恢复不一致"
        );
        assert_eq!(
            restored_tail.end_klc_idx, tail_after.end_klc_idx,
            "虚笔 end_klc_idx 恢复不一致"
        );

        if event_idx < final_idx {
            for idx in event_idx + 1..=final_idx {
                rewind.on_bar(&bars[idx])?;
            }
        }

        assert_bi_lists_eq(&baseline.context().bis, &rewind.context().bis);

        Ok(())
    }

    /// 笔：free_klc_lst / last_end_klc_idx 快照状态恢复。
    #[test]
    fn snapshot_bi_free_klc_restores_state() -> TestResult<()> {
        let config = ChanConfig::default();
        let bars = sample_from_csv("../test_data/klu_1m.csv", 0)?;

        let anchor_idx = find_free_klc_index(&bars, &config)?;
        ensure!(
            anchor_idx + 1 < bars.len(),
            "样本不足以继续验证 free_klc 流程"
        );
        let final_idx = usize::min(anchor_idx + 6, bars.len() - 1);

        let mut baseline = ChanEngine::new(config.clone());
        for bar in bars.iter().take(final_idx + 1) {
            baseline.on_bar(bar)?;
        }

        let mut rewind = ChanEngine::new(config.clone());
        for bar in bars.iter().take(anchor_idx + 1) {
            rewind.on_bar(bar)?;
        }

        let snapshot = capture_snapshot_and_assert(&mut rewind);
        let bi_snapshot = snapshot
            .bi_snapshot()
            .ok_or_else(|| anyhow!("快照缺少笔信息"))?;
        let free_before: Vec<usize> = bi_snapshot.free_klc_lst().to_vec();
        let last_end_before = bi_snapshot.last_end_klc_idx();
        ensure!(free_before.len() >= 2, "free_klc_lst 太短，未覆盖目标分支");

        let event_idx = anchor_idx + 1;
        rewind.on_bar(&bars[event_idx])?;

        rewind.restore_snapshot(&snapshot);
        rewind.cal_seg_and_zs()?;

        let restored_snapshot = capture_snapshot_and_assert(&mut rewind);
        let restored_bi = restored_snapshot
            .bi_snapshot()
            .ok_or_else(|| anyhow!("恢复后快照缺少笔信息"))?;
        assert_eq!(
            restored_bi.free_klc_lst(),
            free_before.as_slice(),
            "free_klc_lst 未恢复"
        );
        assert_eq!(
            restored_bi.last_end_klc_idx(),
            last_end_before,
            "last_end_klc_idx 未恢复"
        );

        rewind.on_bar(&bars[event_idx])?;
        if event_idx < final_idx {
            for idx in event_idx + 1..=final_idx {
                rewind.on_bar(&bars[idx])?;
            }
        }

        assert_bi_lists_eq(&baseline.context().bis, &rewind.context().bis);

        Ok(())
    }

    /// 线段: 确认段 + 未确认尾段。
    #[test]
    fn snapshot_segment_confirmed_tail() -> TestResult<()> {
        let config = ChanConfig::default();
        let mut baseline = ChanEngine::new(config.clone());
        let mut rewind = ChanEngine::new(config);

        let bars = sample_from_csv("../test_data/klu_1m.csv", 120)?;

        for bar in &bars {
            baseline.on_bar(bar)?;
        }

        let mut capture_idx = None;
        for (idx, bar) in bars.iter().enumerate() {
            rewind.on_bar(bar)?;
            if rewind.context().segs.len() >= 2 {
                capture_idx = Some(idx);
                break;
            }
        }

        let capture_idx = capture_idx.expect("数据不足以形成线段");
        let seg_len_before = rewind.context().segs.len();
        let confirmed_tail = rewind
            .context()
            .segs
            .iter()
            .rev()
            .find(|seg| seg.is_sure)
            .cloned();
        let assignments_before: Vec<(usize, Vec<usize>)> = rewind
            .context()
            .segs
            .iter()
            .map(|seg| (seg.id, seg.element_list.clone()))
            .collect();
        let segseg_assignments_before: Vec<(usize, Option<usize>)> = rewind
            .context()
            .segs
            .iter()
            .map(|seg| (seg.id, seg.get_parent_seg_idx()))
            .collect();

        let snapshot = capture_snapshot_and_assert(&mut rewind);

        let next_idx = capture_idx + 1;
        assert!(next_idx < bars.len(), "缺少尾部测试数据");

        // 推进一根 bar 后立即回滚，模拟真实流程
        rewind.on_bar(&bars[next_idx])?;

        rewind.restore_snapshot(&snapshot);

        assert_eq!(rewind.context().segs.len(), seg_len_before);

        let restored_assignments: Vec<(usize, Vec<usize>)> = rewind
            .context()
            .segs
            .iter()
            .map(|seg| (seg.id, seg.element_list.clone()))
            .collect();
        assert_eq!(
            assignments_before, restored_assignments,
            "线段 element_list 恢复不一致"
        );

        let restored_segseg_assignments: Vec<(usize, Option<usize>)> = rewind
            .context()
            .segs
            .iter()
            .map(|seg| (seg.id, seg.get_parent_seg_idx()))
            .collect();
        assert_eq!(
            segseg_assignments_before, restored_segseg_assignments,
            "线段 parent_seg_idx 恢复不一致"
        );

        let restored_confirmed = rewind
            .context()
            .segs
            .iter()
            .rev()
            .find(|seg| seg.is_sure)
            .cloned();
        assert_eq!(confirmed_tail.is_some(), restored_confirmed.is_some());
        if let (Some(exp), Some(act)) = (confirmed_tail.as_ref(), restored_confirmed.as_ref()) {
            assert_eq!(exp.id, act.id, "最后确认段 id mismatch");
            assert_eq!(
                exp.start_element_id, act.start_element_id,
                "最后确认段 start mismatch"
            );
            assert_eq!(
                exp.end_element_id, act.end_element_id,
                "最后确认段 end mismatch"
            );
        }

        for idx in next_idx..bars.len() {
            rewind.on_bar(&bars[idx])?;
        }

        let expect = &baseline.context().segs;
        let actual = &rewind.context().segs;

        assert_eq!(expect.len(), actual.len(), "线段数量不一致");
        for (lhs, rhs) in expect.iter().zip(actual.iter()) {
            assert_eq!(lhs.id, rhs.id, "线段 id mismatch");
            assert_eq!(lhs.start_element_id, rhs.start_element_id, "start mismatch");
            assert_eq!(lhs.end_element_id, rhs.end_element_id, "end mismatch");
            assert_eq!(lhs.dir, rhs.dir, "dir mismatch");
            assert_eq!(lhs.is_sure, rhs.is_sure, "is_sure mismatch");
        }

        Ok(())
    }

    /// update: 当尾段终点无法再映射到正式元素列表时，主路径必须跳过重算，
    /// 且不能在 `collect_left_seg` 阶段破坏现有线段状态。
    #[test]
    fn snapshot_segment_update_skips_when_tail_end_mapping_is_invalid() -> TestResult<()> {
        let mut ctx = AnalysisContext::default();
        for idx in 0..6 {
            let base = 230.0 + idx as f64 * 1.4;
            ctx.klus.push(KLineUnit::new(
                idx,
                CFreq::from_kl_type(KLineType::Min1),
                idx as i64,
                base,
                base + 1.2,
                base - 1.2,
                base + 0.2,
                None,
                true,
            )?);
        }

        let klc_spec = [
            (FxType::Bottom, KLineCombineDir::Up, 231.0, 228.5),
            (FxType::Top, KLineCombineDir::Down, 239.0, 234.0),
            (FxType::Bottom, KLineCombineDir::Up, 233.0, 227.0),
            (FxType::Top, KLineCombineDir::Down, 242.0, 236.0),
            (FxType::Bottom, KLineCombineDir::Up, 235.0, 229.0),
            (FxType::Top, KLineCombineDir::Down, 244.0, 238.0),
        ];

        for (idx, (fx, dir, high, low)) in klc_spec.into_iter().enumerate() {
            let mut klc = chan_core::CKLine::new(idx, &ctx.klus[idx], dir);
            klc.fx_type = fx;
            klc.high = high;
            klc.low = low;
            klc.klu_start_idx = idx;
            klc.klu_end_idx = idx;
            ctx.klcs.push(klc);
        }

        let mut bis = Vec::new();
        for i in 0..5 {
            bis.push(chan_core::CBi::new(
                i,
                &ctx.klcs[i],
                &ctx.klcs[i + 1],
                true,
            )?);
        }
        ctx.bis = bis;

        let mut seg_list = CSegListChan::<chan_core::CBi>::new(CSegConfig::default(), SegType::Bi);
        seg_list.seg_list_comm.add_new_seg(
            &mut ctx,
            2,
            true,
            Some(Direction::Up),
            true,
            SegReason::Normal,
        )?;

        let snapshot = seg_list.take_snapshot(&ctx);
        let valid_before: Vec<_> = ctx
            .segs
            .iter()
            .map(|seg| {
                (
                    seg.id,
                    seg.start_element_id,
                    seg.end_element_id,
                    seg.is_sure,
                    seg.reason,
                    seg.element_list.clone(),
                )
            })
            .collect::<Vec<_>>();

        {
            let invalid_end = ctx.bis.len() + 10;
            let last_seg = ctx.segs.last_mut().expect("缺少尾段用于无效映射测试");
            last_seg.end_element_id = invalid_end;
        }

        let invalid_before: Vec<_> = ctx
            .segs
            .iter()
            .map(|seg| {
                (
                    seg.id,
                    seg.start_element_id,
                    seg.end_element_id,
                    seg.is_sure,
                    seg.reason,
                    seg.element_list.clone(),
                )
            })
            .collect::<Vec<_>>();

        seg_list.update(&mut ctx)?;

        let invalid_after: Vec<_> = ctx
            .segs
            .iter()
            .map(|seg| {
                (
                    seg.id,
                    seg.start_element_id,
                    seg.end_element_id,
                    seg.is_sure,
                    seg.reason,
                    seg.element_list.clone(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            invalid_after, invalid_before,
            "尾段终点无法映射时，update 应保持当前线段状态不变"
        );

        seg_list.restore_snapshot(&mut ctx, &snapshot);

        let restored: Vec<_> = ctx
            .segs
            .iter()
            .map(|seg| {
                (
                    seg.id,
                    seg.start_element_id,
                    seg.end_element_id,
                    seg.is_sure,
                    seg.reason,
                    seg.element_list.clone(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(restored, valid_before, "恢复后线段状态应回到捕获时");

        Ok(())
    }

    /// left_method=Peak 时的 collect_left_as_seg 分支：确保快照可恢复。
    #[test]
    fn snapshot_segment_collect_left_as_seg_restores() -> TestResult<()> {
        let mut config = ChanConfig::default();
        config.seg_config.left_seg_method = LeftSegMethod::Peak;

        let mut baseline = ChanEngine::new(config.clone());
        let mut rewind = ChanEngine::new(config);

        let bars = sample_from_csv("../test_data/klu_1m.csv", 0)?;

        let mut capture_snapshot = None;
        let mut capture_idx = 0usize;
        let mut reasons_at_capture = Vec::new();
        let mut final_idx = bars.len() - 1;

        for (idx, bar) in bars.iter().enumerate() {
            baseline.on_bar(bar)?;
            rewind.on_bar(bar)?;

            if capture_snapshot.is_none()
                && rewind
                    .context()
                    .segs
                    .iter()
                    .any(|seg| seg.reason.is_collect_left())
            {
                capture_snapshot = Some(capture_snapshot_and_assert(&mut rewind));
                capture_idx = idx;
                reasons_at_capture = segment_reasons(rewind.context());
            } else if capture_snapshot.is_some() && idx >= capture_idx + 5 {
                final_idx = idx;
                break;
            }
        }

        let snapshot = capture_snapshot.expect("collect_left_as_seg 未触发");
        assert!(
            reasons_at_capture
                .iter()
                .any(|reason| reason.is_collect_left()),
            "捕获快照时必须包含 collect_left_* 线段"
        );

        rewind.restore_snapshot(&snapshot);
        rewind.cal_seg_and_zs()?;

        assert_eq!(
            segment_reasons(rewind.context()),
            reasons_at_capture,
            "restore_snapshot 后应恢复 collect_left_* 线段"
        );

        if capture_idx < final_idx {
            for idx in capture_idx + 1..=final_idx {
                rewind.on_bar(&bars[idx])?;
            }
        }

        let expected = segment_reasons(baseline.context());
        let actual = segment_reasons(rewind.context());
        assert_eq!(expected, actual, "collect_left_* 回放后线段不一致");

        Ok(())
    }

    /// left_method=Peak 的 collect_left_seg_peak_method 分支。
    #[test]
    fn snapshot_segment_collect_left_peak_method_restores() -> TestResult<()> {
        let mut config = ChanConfig::default();
        config.seg_config.left_seg_method = LeftSegMethod::Peak;

        let mut baseline = ChanEngine::new(config.clone());
        let mut rewind = ChanEngine::new(config);

        let bars = sample_from_csv("../test_data/klu_1m.csv", 0)?;

        let mut capture_snapshot = None;
        let mut capture_idx = 0usize;
        let mut reasons_at_capture = Vec::new();
        let mut final_idx = bars.len() - 1;

        for (idx, bar) in bars.iter().enumerate() {
            baseline.on_bar(bar)?;
            rewind.on_bar(bar)?;

            if capture_snapshot.is_none()
                && rewind
                    .context()
                    .segs
                    .iter()
                    .any(|seg| seg.reason.is_collect_left_find())
            {
                capture_snapshot = Some(capture_snapshot_and_assert(&mut rewind));
                capture_idx = idx;
                reasons_at_capture = segment_reasons(rewind.context());
            } else if capture_snapshot.is_some() && idx >= capture_idx + 5 {
                final_idx = idx;
                break;
            }
        }

        let snapshot = capture_snapshot.expect("collect_left_seg_peak_method 未触发");
        assert!(
            reasons_at_capture
                .iter()
                .any(|reason| reason.is_collect_left_find()),
            "捕获快照时应包含 collectleft_find_* 线段"
        );

        rewind.restore_snapshot(&snapshot);
        rewind.cal_seg_and_zs()?;

        assert_eq!(
            segment_reasons(rewind.context()),
            reasons_at_capture,
            "恢复后 collectleft_find_* 线段与快照不一致"
        );

        if capture_idx < final_idx {
            for idx in capture_idx + 1..=final_idx {
                rewind.on_bar(&bars[idx])?;
            }
        }

        let expected = segment_reasons(baseline.context());
        let actual = segment_reasons(rewind.context());
        assert_eq!(expected, actual, "collectleft_find_* 回放后线段不一致");

        Ok(())
    }

    /// collect_left_find_*_force 分支：强制回收尾段。
    #[test]
    fn snapshot_segment_collect_left_force_restores() -> TestResult<()> {
        exercise_collect_left_force(SegReason::CollectLeftFindHighForce)?;
        exercise_collect_left_force(SegReason::CollectLeftFindLowForce)?;
        Ok(())
    }

    /// 线段的线段。
    #[test]
    fn snapshot_segseg_confirmed_tail() -> TestResult<()> {
        let config = ChanConfig::default();
        let mut baseline = ChanEngine::new(config.clone());
        let mut rewind = ChanEngine::new(config);

        let bars = sample_from_csv("../test_data/klu_1m.csv", 240)?;

        for bar in &bars {
            baseline.on_bar(bar)?;
        }

        let mut capture_idx = None;
        for (idx, bar) in bars.iter().enumerate() {
            rewind.on_bar(bar)?;
            if rewind.context().segs_seg.len() >= 1 {
                capture_idx = Some(idx);
                break;
            }
        }

        let capture_idx = capture_idx.expect("数据不足以形成线段的线段");
        let segseg_len_before = rewind.context().segs_seg.len();
        let confirmed_tail = rewind
            .context()
            .segs_seg
            .iter()
            .rev()
            .find(|seg| seg.is_sure)
            .cloned();
        let tail: Vec<_> = rewind
            .context()
            .segs_seg
            .iter()
            .skip(segseg_len_before.saturating_sub(2))
            .cloned()
            .collect();

        let snapshot = capture_snapshot_and_assert(&mut rewind);

        let next_idx = capture_idx + 1;
        assert!(next_idx < bars.len(), "缺少尾部测试数据");
        rewind.on_bar(&bars[next_idx])?;

        rewind.restore_snapshot(&snapshot);

        assert_eq!(rewind.context().segs_seg.len(), segseg_len_before);

        let restored_tail: Vec<_> = rewind
            .context()
            .segs_seg
            .iter()
            .skip(segseg_len_before.saturating_sub(2))
            .cloned()
            .collect();
        assert_eq!(tail.len(), restored_tail.len());
        for (lhs, rhs) in tail.iter().zip(restored_tail.iter()) {
            assert_eq!(lhs.id, rhs.id, "seg-seg id mismatch");
            assert_eq!(lhs.start_element_id, rhs.start_element_id, "start mismatch");
            assert_eq!(lhs.end_element_id, rhs.end_element_id, "end mismatch");
            assert_eq!(lhs.dir, rhs.dir, "dir mismatch");
            assert_eq!(lhs.is_sure, rhs.is_sure, "is_sure mismatch");
        }

        let restored_confirmed = rewind
            .context()
            .segs_seg
            .iter()
            .rev()
            .find(|seg| seg.is_sure)
            .cloned();
        assert_eq!(confirmed_tail.is_some(), restored_confirmed.is_some());
        if let (Some(exp), Some(act)) = (confirmed_tail.as_ref(), restored_confirmed.as_ref()) {
            assert_eq!(exp.id, act.id, "最后确认 seg-seg id mismatch");
            assert_eq!(
                exp.start_element_id, act.start_element_id,
                "最后确认 seg-seg start mismatch"
            );
            assert_eq!(
                exp.end_element_id, act.end_element_id,
                "最后确认 seg-seg end mismatch"
            );
        }

        for idx in next_idx..bars.len() {
            rewind.on_bar(&bars[idx])?;
        }

        let expect = &baseline.context().segs_seg;
        let actual = &rewind.context().segs_seg;

        assert_eq!(expect.len(), actual.len(), "线段的线段数量不一致");
        for (lhs, rhs) in expect.iter().zip(actual.iter()) {
            assert_eq!(lhs.id, rhs.id, "seg-seg id mismatch");
            assert_eq!(lhs.start_element_id, rhs.start_element_id, "start mismatch");
            assert_eq!(lhs.end_element_id, rhs.end_element_id, "end mismatch");
            assert_eq!(lhs.dir, rhs.dir, "dir mismatch");
            assert_eq!(lhs.is_sure, rhs.is_sure, "is_sure mismatch");
        }

        Ok(())
    }

    /// 笔级中枢。
    #[test]
    fn snapshot_bzs_tail_alignment() -> TestResult<()> {
        let config = ChanConfig::default();
        let mut baseline = ChanEngine::new(config.clone());
        let mut rewind = ChanEngine::new(config);

        let bars = sample_from_csv("../test_data/klu_1m.csv", 0)?;

        for bar in &bars {
            baseline.on_bar(bar)?;
        }

        let mut capture_idx = None;
        for (idx, bar) in bars.iter().enumerate() {
            rewind.on_bar(bar)?;
            if rewind.context().bzs.iter().any(|zs| zs.is_sure) {
                capture_idx = Some(idx);
                break;
            }
        }

        let capture_idx = capture_idx.expect("数据不足以形成确认中枢");
        let zs_len_before = rewind.context().bzs.len();
        let confirmed_tail: Vec<_> = rewind
            .context()
            .bzs
            .iter()
            .rev()
            .filter(|zs| zs.is_sure)
            .take(2)
            .cloned()
            .collect();
        let confirmed_tail: Vec<_> = confirmed_tail.into_iter().rev().collect();
        let tail: Vec<_> = rewind
            .context()
            .bzs
            .iter()
            .skip(zs_len_before.saturating_sub(2))
            .cloned()
            .collect();

        let confirmed_before = collect_confirmed_zs(&rewind.context().bzs);

        let snapshot = capture_snapshot_and_assert(&mut rewind);

        let next_idx = capture_idx + 1;
        assert!(next_idx < bars.len(), "缺少尾部测试数据");
        rewind.on_bar(&bars[next_idx])?;

        rewind.restore_snapshot(&snapshot);

        assert_eq!(
            confirmed_before,
            collect_confirmed_zs(&rewind.context().bzs),
            "恢复后确认中枢与快照时不一致"
        );

        assert_eq!(rewind.context().bzs.len(), zs_len_before);

        let restored_tail: Vec<_> = rewind
            .context()
            .bzs
            .iter()
            .skip(zs_len_before.saturating_sub(2))
            .cloned()
            .collect();
        assert_eq!(tail.len(), restored_tail.len());
        for (lhs, rhs) in tail.iter().zip(restored_tail.iter()) {
            assert_eq!(
                lhs.begin_element_id, rhs.begin_element_id,
                "BZS begin mismatch"
            );
            assert_eq!(lhs.end_element_id, rhs.end_element_id, "BZS end mismatch");
            assert_eq!(lhs.is_sure, rhs.is_sure, "BZS is_sure mismatch");
            assert_eq!(
                lhs.element_list, rhs.element_list,
                "BZS element_list mismatch"
            );
        }

        let restored_confirmed: Vec<_> = rewind
            .context()
            .bzs
            .iter()
            .rev()
            .filter(|zs| zs.is_sure)
            .take(2)
            .cloned()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        assert_eq!(confirmed_tail.len(), restored_confirmed.len());
        for (lhs, rhs) in confirmed_tail.iter().zip(restored_confirmed.iter()) {
            assert_eq!(
                lhs.begin_element_id, rhs.begin_element_id,
                "确认中枢 begin mismatch"
            );
            assert_eq!(
                lhs.end_element_id, rhs.end_element_id,
                "确认中枢 end mismatch"
            );
            assert_eq!(
                lhs.element_list, rhs.element_list,
                "确认中枢 element_list mismatch"
            );
        }

        for idx in next_idx..bars.len() {
            rewind.on_bar(&bars[idx])?;
        }

        let expect = &baseline.context().bzs;
        let actual = &rewind.context().bzs;

        assert_eq!(expect.len(), actual.len(), "BZS 数量不一致");
        for (lhs, rhs) in expect.iter().zip(actual.iter()) {
            assert_eq!(
                lhs.begin_element_id, rhs.begin_element_id,
                "BZS begin mismatch"
            );
            assert_eq!(lhs.end_element_id, rhs.end_element_id, "BZS end mismatch");
            assert_eq!(lhs.is_sure, rhs.is_sure, "BZS is_sure mismatch");
            assert_eq!(
                lhs.element_list, rhs.element_list,
                "BZS element_list mismatch"
            );
        }

        Ok(())
    }

    /// 中枢合并流程：快照恢复后再次合并应得到一致结果。
    #[test]
    fn snapshot_bzs_combine_restores() -> TestResult<()> {
        let specs = [
            (FxType::Bottom, KLineCombineDir::Up, 110.0, 100.0),
            (FxType::Top, KLineCombineDir::Down, 112.0, 101.5),
            (FxType::Bottom, KLineCombineDir::Up, 111.0, 102.0),
            (FxType::Top, KLineCombineDir::Down, 113.0, 103.0),
        ];
        let mut ctx = build_bzs_context(&specs)?;

        let mut zs_a = chan_core::CZS::<chan_core::CBi>::new(&ctx, Some(vec![0, 1]), true)?;
        let mut zs_b = chan_core::CZS::<chan_core::CBi>::new(&ctx, Some(vec![1, 2]), false)?;

        // 强调两个中枢存在重叠，确保 combine 成功。
        zs_a.low = 101.2;
        zs_a.high = 111.5;
        zs_a.peak_low = 100.5;
        zs_a.peak_high = 112.0;
        zs_b.low = 102.5;
        zs_b.high = 111.0;
        zs_b.peak_low = 101.0;
        zs_b.peak_high = 112.5;

        ctx.bzs = vec![zs_a.clone(), zs_b.clone()];

        let mut zs_list = ZSList::<chan_core::CBi>::new(None);
        let snapshot = zs_list.take_snapshot(&ctx);
        let free_before = zs_list.free_item_lst.clone();
        let last_sure_pos_before = zs_list.last_sure_pos;

        zs_list.try_combine(&mut ctx)?;
        assert_eq!(ctx.bzs.len(), 1, "中枢未被合并");
        let combined_expected = ctx.bzs.first().cloned().unwrap();

        zs_list.restore_snapshot(&mut ctx, &snapshot);

        assert_eq!(ctx.bzs.len(), 2, "恢复后中枢数量应回到 2 条");
        assert_eq!(
            zs_list.free_item_lst, free_before,
            "恢复后 free_item_lst 未回到快照状态"
        );
        assert_eq!(
            zs_list.last_sure_pos, last_sure_pos_before,
            "恢复后 last_sure_pos 未回到快照状态"
        );

        zs_list.try_combine(&mut ctx)?;
        assert_eq!(ctx.bzs.len(), 1, "恢复后再次合并失败");
        let combined_after = ctx.bzs.first().cloned().unwrap();

        assert_eq!(
            combined_after.begin_element_id, combined_expected.begin_element_id,
            "合并结果 begin_element 不一致"
        );
        assert_eq!(
            combined_after.end_element_id, combined_expected.end_element_id,
            "合并结果 end_element 不一致"
        );
        assert!(
            (combined_after.low - combined_expected.low).abs() < 1e-9,
            "合并结果 low 不一致"
        );
        assert!(
            (combined_after.high - combined_expected.high).abs() < 1e-9,
            "合并结果 high 不一致"
        );

        Ok(())
    }

    /// auto 算法：确认段路径。
    #[test]
    fn snapshot_bzs_auto_sure_branch() -> TestResult<()> {
        let specs = [
            (FxType::Bottom, KLineCombineDir::Up, 130.0, 120.0),
            (FxType::Top, KLineCombineDir::Down, 133.0, 122.0),
            (FxType::Bottom, KLineCombineDir::Up, 131.5, 123.0),
            (FxType::Top, KLineCombineDir::Down, 132.8, 124.0),
            (FxType::Bottom, KLineCombineDir::Up, 131.8, 125.0),
        ];
        let mut ctx = build_bzs_context(&specs)?;
        attach_segments(&mut ctx, &[(1, 3, Direction::Up, true, SegReason::Normal)])?;
        if let Some(bi) = ctx.bis.get_mut(1) {
            bi.direction = Direction::Down;
        }
        if let Some(bi) = ctx.bis.get_mut(2) {
            bi.direction = Direction::Down;
        }
        if let Some(bi) = ctx.bis.get_mut(3) {
            bi.direction = Direction::Down;
        }
        ctx.bzs.clear();

        let mut zs_config = ZSConfig::default();
        zs_config.zs_algo = ZSAlgo::Auto;
        let mut zs_list = ZSList::<chan_core::CBi>::new(Some(zs_config));

        let snapshot = zs_list.take_snapshot(&ctx);
        let free_before = zs_list.free_item_lst.clone();
        let last_seg_idx_before = zs_list.last_seg_idx;

        zs_list.cal_bi_zs(&mut ctx)?;
        let summary_after = collect_bzs_summary(&ctx);
        ensure!(!summary_after.is_empty(), "auto sure 分支未生成中枢");
        assert!(
            zs_list.free_item_lst.is_empty(),
            "auto sure 分支执行后 free_item_lst 应为空"
        );

        zs_list.restore_snapshot(&mut ctx, &snapshot);

        assert!(
            collect_bzs_summary(&ctx).is_empty(),
            "恢复后应回到空中枢状态"
        );
        assert_eq!(
            zs_list.free_item_lst, free_before,
            "恢复后 free_item_lst 不一致"
        );
        assert_eq!(
            zs_list.last_seg_idx, last_seg_idx_before,
            "恢复后 last_seg_idx 不一致"
        );

        zs_list.cal_bi_zs(&mut ctx)?;
        assert_eq!(
            collect_bzs_summary(&ctx),
            summary_after,
            "恢复后再次执行 auto sure 分支结果不一致"
        );

        Ok(())
    }

    /// auto 算法：进入 over_seg 路径并回滚。
    #[test]
    fn snapshot_bzs_auto_overseg_branch() -> TestResult<()> {
        let specs = [
            (FxType::Bottom, KLineCombineDir::Up, 140.0, 130.0),
            (FxType::Top, KLineCombineDir::Down, 141.0, 131.0),
            (FxType::Bottom, KLineCombineDir::Up, 140.5, 132.0),
            (FxType::Top, KLineCombineDir::Down, 143.0, 133.0),
            (FxType::Bottom, KLineCombineDir::Up, 142.2, 134.5),
        ];
        let mut ctx = build_bzs_context(&specs)?;
        attach_segments(
            &mut ctx,
            &[(1, 3, Direction::Down, false, SegReason::Normal)],
        )?;
        if let Some(bi) = ctx.bis.get_mut(2) {
            bi.direction = Direction::Up;
        }
        if let Some(bi) = ctx.bis.get_mut(3) {
            bi.direction = Direction::Up;
        }

        let mut base_zs = chan_core::CZS::<chan_core::CBi>::new(&ctx, Some(vec![1, 2]), false)?;
        base_zs.low = 131.0;
        base_zs.high = 140.8;
        base_zs.peak_low = 130.5;
        base_zs.peak_high = 141.5;
        base_zs.begin_element_id = 1;
        base_zs.end_element_id = 2;
        base_zs.begin_klu_id = ctx.bis[1].begin_klc_idx;
        base_zs.end_klu_id = ctx.bis[2].end_klc_idx;
        ctx.bzs = vec![base_zs.clone()];

        let mut zs_config = ZSConfig::default();
        zs_config.zs_algo = ZSAlgo::Auto;
        let mut zs_list = ZSList::<chan_core::CBi>::new(Some(zs_config));

        let summary_before = collect_bzs_summary(&ctx);
        assert!(!summary_before.is_empty(), "测试样本应包含基础中枢");
        let snapshot = zs_list.take_snapshot(&ctx);
        let free_before = zs_list.free_item_lst.clone();
        let last_seg_idx_before = zs_list.last_seg_idx;

        zs_list.cal_bi_zs(&mut ctx)?;
        let summary_after = collect_bzs_summary(&ctx);
        let free_after = zs_list.free_item_lst.clone();
        assert!(
            !free_after.is_empty(),
            "auto over_seg 分支应产生临时 free_item_lst"
        );

        zs_list.restore_snapshot(&mut ctx, &snapshot);

        assert_eq!(
            collect_bzs_summary(&ctx),
            summary_before,
            "恢复后中枢数据不一致"
        );
        assert_eq!(
            zs_list.free_item_lst, free_before,
            "恢复后 free_item_lst 不一致"
        );
        assert_eq!(
            zs_list.last_seg_idx, last_seg_idx_before,
            "恢复后 last_seg_idx 不一致"
        );

        zs_list.cal_bi_zs(&mut ctx)?;
        assert_eq!(
            collect_bzs_summary(&ctx),
            summary_after,
            "恢复后再次执行 auto over_seg 分支结果不一致"
        );
        assert_eq!(
            zs_list.free_item_lst, free_after,
            "恢复后再次执行 auto over_seg free_item_lst 不一致"
        );

        Ok(())
    }

    /// 多中枢合并：连续合并确保 sub_zs 保存完备。
    #[test]
    fn snapshot_bzs_multi_combine_restores() -> TestResult<()> {
        let specs = [
            (FxType::Bottom, KLineCombineDir::Up, 210.0, 200.0),
            (FxType::Top, KLineCombineDir::Down, 214.0, 202.0),
            (FxType::Bottom, KLineCombineDir::Up, 213.0, 203.0),
            (FxType::Top, KLineCombineDir::Down, 216.0, 205.0),
            (FxType::Bottom, KLineCombineDir::Up, 215.0, 206.0),
        ];
        let mut ctx = build_bzs_context(&specs)?;

        let mut zs0 = chan_core::CZS::<chan_core::CBi>::new(&ctx, Some(vec![0, 1]), true)?;
        zs0.low = 202.0;
        zs0.high = 214.5;
        zs0.peak_low = 200.0;
        zs0.peak_high = 215.0;

        let mut zs1 = chan_core::CZS::<chan_core::CBi>::new(&ctx, Some(vec![1, 2]), true)?;
        zs1.low = 203.0;
        zs1.high = 213.5;
        zs1.peak_low = 201.5;
        zs1.peak_high = 215.5;

        let mut zs2 = chan_core::CZS::<chan_core::CBi>::new(&ctx, Some(vec![2, 3]), true)?;
        zs2.low = 204.0;
        zs2.high = 214.0;
        zs2.peak_low = 202.5;
        zs2.peak_high = 216.5;

        ctx.bzs = vec![zs0.clone(), zs1.clone(), zs2.clone()];

        let mut zs_list = ZSList::<chan_core::CBi>::new(None);
        let snapshot = zs_list.take_snapshot(&ctx);
        let summary_before = collect_bzs_summary(&ctx);

        zs_list.try_combine(&mut ctx)?;
        let summary_after = collect_bzs_summary(&ctx);
        ensure!(summary_after.len() == 1, "多中枢合并后应只剩 1 条中枢");
        let combined = ctx
            .bzs
            .first()
            .cloned()
            .ok_or_else(|| anyhow!("缺少合并后的中枢"))?;
        ensure!(combined.sub_zs_lst.len() >= 2, "合并后未记录子中枢");

        // 恢复前还原原始中枢集合，避免长度不足导致 restore 失败
        ctx.bzs = vec![zs0.clone(), zs1.clone(), zs2.clone()];

        zs_list.restore_snapshot(&mut ctx, &snapshot);

        assert_eq!(
            collect_bzs_summary(&ctx),
            summary_before,
            "恢复后中枢集合应回到快照状态"
        );

        zs_list.try_combine(&mut ctx)?;
        assert_eq!(
            collect_bzs_summary(&ctx),
            summary_after,
            "第二次合并结果应与首次一致"
        );

        Ok(())
    }

    /// peak 模式合并：确保峰值区间判断通过并可恢复。
    #[test]
    fn snapshot_bzs_peak_mode_combine_restores() -> TestResult<()> {
        let specs = [
            (FxType::Bottom, KLineCombineDir::Up, 120.0, 112.0),
            (FxType::Top, KLineCombineDir::Down, 125.0, 115.0),
            (FxType::Bottom, KLineCombineDir::Up, 123.5, 114.0),
            (FxType::Top, KLineCombineDir::Down, 128.0, 118.0),
        ];
        let mut ctx = build_bzs_context(&specs)?;

        let zs_a = chan_core::CZS::<chan_core::CBi>::new(&ctx, Some(vec![0, 1]), true)?;
        let zs_b = chan_core::CZS::<chan_core::CBi>::new(&ctx, Some(vec![1, 2]), true)?;
        ctx.bzs = vec![zs_a.clone(), zs_b.clone()];

        let mut zs_config = ZSConfig::default();
        zs_config.zs_combine_mode = chan_core::config::types::ZSCombineMode::Peak;
        let mut zs_list = ZSList::<chan_core::CBi>::new(Some(zs_config));

        let snapshot = zs_list.take_snapshot(&ctx);
        let summary_before = collect_bzs_summary(&ctx);

        zs_list.try_combine(&mut ctx)?;

        let summary_after = collect_bzs_summary(&ctx);
        ensure!(summary_after.len() == 1, "峰值合并后应只剩 1 个中枢");
        let combined = ctx
            .bzs
            .first()
            .cloned()
            .ok_or_else(|| anyhow!("峰值合并失败"))?;
        ensure!(combined.sub_zs_lst.len() >= 2, "峰值合并后应保存子中枢列表");

        ctx.bzs = vec![zs_a, zs_b];
        zs_list.restore_snapshot(&mut ctx, &snapshot);
        assert_eq!(collect_bzs_summary(&ctx), summary_before);

        zs_list.try_combine(&mut ctx)?;
        assert_eq!(collect_bzs_summary(&ctx), summary_after);

        Ok(())
    }

    /// 合并判定失败时应保持原样。
    #[test]
    fn snapshot_bzs_combine_reject_preserves_state() -> TestResult<()> {
        let specs = [
            (FxType::Bottom, KLineCombineDir::Up, 180.0, 170.0),
            (FxType::Top, KLineCombineDir::Down, 188.0, 178.0),
            (FxType::Bottom, KLineCombineDir::Up, 195.0, 185.0),
            (FxType::Top, KLineCombineDir::Down, 202.0, 192.0),
        ];
        let mut ctx = build_bzs_context(&specs)?;

        let zs_a = chan_core::CZS::<chan_core::CBi>::new(&ctx, Some(vec![0, 1]), true)?;
        let mut zs_b = chan_core::CZS::<chan_core::CBi>::new(&ctx, Some(vec![1, 2]), true)?;
        // 强制调整区间使得 low/high 不重叠，触发 combine 失败
        zs_b.low = 196.0;
        zs_b.high = 197.0;
        ctx.bzs = vec![zs_a.clone(), zs_b.clone()];

        let mut zs_list = ZSList::<chan_core::CBi>::new(None);
        let snapshot = zs_list.take_snapshot(&ctx);
        let summary_before = collect_bzs_summary(&ctx);

        zs_list.try_combine(&mut ctx)?;
        assert_eq!(collect_bzs_summary(&ctx), summary_before);
        assert_eq!(ctx.bzs.len(), 2, "合并失败时数量不应减少");

        zs_list.restore_snapshot(&mut ctx, &snapshot);
        assert_eq!(collect_bzs_summary(&ctx), summary_before);

        zs_list.try_combine(&mut ctx)?;
        assert_eq!(collect_bzs_summary(&ctx), summary_before);
        assert_eq!(ctx.bzs.len(), 2);

        Ok(())
    }

    /// need_combine=false 时，try_combine 必须保持原样。
    #[test]
    fn snapshot_bzs_combine_disabled_preserves_state() -> TestResult<()> {
        let specs = [
            (FxType::Bottom, KLineCombineDir::Up, 110.0, 100.0),
            (FxType::Top, KLineCombineDir::Down, 112.0, 101.5),
            (FxType::Bottom, KLineCombineDir::Up, 111.0, 102.0),
            (FxType::Top, KLineCombineDir::Down, 113.0, 103.0),
        ];
        let mut ctx = build_bzs_context(&specs)?;

        let mut zs_a = chan_core::CZS::<chan_core::CBi>::new(&ctx, Some(vec![0, 1]), true)?;
        let mut zs_b = chan_core::CZS::<chan_core::CBi>::new(&ctx, Some(vec![1, 2]), true)?;
        zs_a.low = 101.2;
        zs_a.high = 111.5;
        zs_b.low = 102.5;
        zs_b.high = 111.0;
        ctx.bzs = vec![zs_a.clone(), zs_b.clone()];

        let mut zs_config = ZSConfig::default();
        zs_config.need_combine = false;
        let mut zs_list = ZSList::<chan_core::CBi>::new(Some(zs_config));

        let snapshot = zs_list.take_snapshot(&ctx);
        let summary_before = collect_bzs_summary(&ctx);

        zs_list.try_combine(&mut ctx)?;
        assert_eq!(collect_bzs_summary(&ctx), summary_before);
        assert_eq!(ctx.bzs.len(), 2, "关闭合并时不应减少中枢数量");

        zs_list.restore_snapshot(&mut ctx, &snapshot);
        assert_eq!(collect_bzs_summary(&ctx), summary_before);

        zs_list.try_combine(&mut ctx)?;
        assert_eq!(collect_bzs_summary(&ctx), summary_before);
        assert_eq!(ctx.bzs.len(), 2);

        Ok(())
    }

    /// try_construct_zs 在 normal 模式下默认只使用尾部两笔。
    #[test]
    fn snapshot_bzs_try_construct_normal_uses_tail_two() -> TestResult<()> {
        let specs = [
            (FxType::Bottom, KLineCombineDir::Up, 100.0, 90.0),
            (FxType::Top, KLineCombineDir::Down, 112.0, 101.0),
            (FxType::Bottom, KLineCombineDir::Up, 111.0, 102.0),
            (FxType::Top, KLineCombineDir::Down, 113.0, 103.0),
        ];
        let ctx = build_bzs_context(&specs)?;
        let mut zs_list = ZSList::<chan_core::CBi>::new(None);

        let zs = zs_list
            .try_construct_zs(&ctx, &[0, 1, 2], true, ZSAlgo::Normal)?
            .ok_or_else(|| anyhow!("normal 模式应成功构造中枢"))?;

        assert_eq!(zs.begin_element_id, 1, "normal 模式应从尾部两笔开始构造");
        assert_eq!(zs.end_element_id, 2, "normal 模式尾部终点错误");

        Ok(())
    }

    /// try_construct_zs 在 over_seg 模式下首个候选元素与父段同向时必须拒绝。
    #[test]
    fn snapshot_bzs_try_construct_overseg_rejects_same_direction_parent_seg() -> TestResult<()> {
        let specs = [
            (FxType::Bottom, KLineCombineDir::Up, 120.0, 110.0),
            (FxType::Top, KLineCombineDir::Down, 121.0, 111.0),
            (FxType::Bottom, KLineCombineDir::Up, 120.5, 112.0),
            (FxType::Top, KLineCombineDir::Down, 123.0, 113.5),
            (FxType::Bottom, KLineCombineDir::Up, 124.0, 114.5),
        ];
        let mut ctx = build_bzs_context(&specs)?;
        attach_segments(
            &mut ctx,
            &[(0, 0, Direction::Down, true, SegReason::Normal)],
        )?;

        if let Some(bi) = ctx.bis.get_mut(0) {
            bi.direction = Direction::Down;
            bi.set_parent_seg_idx(Some(0));
        }

        let mut zs_config = ZSConfig::default();
        zs_config.zs_algo = ZSAlgo::OverSeg;
        let mut zs_list = ZSList::<chan_core::CBi>::new(Some(zs_config));

        let zs = zs_list.try_construct_zs(&ctx, &[0, 1, 2], true, ZSAlgo::OverSeg)?;
        assert!(zs.is_none(), "over_seg 同向父段样本不应构造中枢");

        Ok(())
    }

    /// one_bi_zs 下 try_add_to_end 扩展路径。
    #[test]
    fn snapshot_bzs_one_bi_extension() -> TestResult<()> {
        let specs = [
            (FxType::Bottom, KLineCombineDir::Up, 150.0, 140.0),
            (FxType::Top, KLineCombineDir::Down, 151.0, 141.0),
            (FxType::Bottom, KLineCombineDir::Up, 150.5, 142.0),
        ];
        let mut ctx = build_bzs_context(&specs)?;

        let mut base_zs = chan_core::CZS::<chan_core::CBi>::new(&ctx, Some(vec![0]), true)?;
        base_zs.begin_element_id = 0;
        base_zs.end_element_id = 0;
        base_zs.begin_klu_id = ctx.klus[0].idx;
        base_zs.end_klu_id = ctx.klus[0].idx;
        base_zs.low = 140.5;
        base_zs.high = 150.5;
        base_zs.peak_low = 140.0;
        base_zs.peak_high = 151.0;
        ctx.bzs = vec![base_zs.clone()];

        let mut zs_config = ZSConfig::default();
        zs_config.one_bi_zs = true;
        let mut zs_list = ZSList::<chan_core::CBi>::new(Some(zs_config));

        let snapshot = zs_list.take_snapshot(&ctx);
        let summary_before = collect_bzs_summary(&ctx);
        let free_before = zs_list.free_item_lst.clone();

        zs_list.update(&mut ctx, 1, true)?;
        let summary_after = collect_bzs_summary(&ctx);
        ensure!(
            summary_after[0].1 >= 1,
            "one_bi_zs try_add_to_end 未扩展中枢"
        );

        zs_list.restore_snapshot(&mut ctx, &snapshot);

        assert_eq!(
            collect_bzs_summary(&ctx),
            summary_before,
            "恢复后中枢未回到快照状态"
        );
        assert_eq!(
            zs_list.free_item_lst, free_before,
            "恢复后 free_item_lst 不一致"
        );

        zs_list.update(&mut ctx, 1, true)?;
        assert_eq!(
            collect_bzs_summary(&ctx),
            summary_after,
            "恢复后再次更新结果不一致"
        );

        Ok(())
    }

    /// remove_unstable_zs 分支：捕获后触发中枢截断并校验快照恢复。
    #[test]
    fn snapshot_bzs_remove_unstable_truncation() -> TestResult<()> {
        let config = ChanConfig::default();
        let bars = sample_from_csv("../test_data/klu_1m.csv", 0)?;

        let mut probe = ChanEngine::new(config.clone());
        let mut prev_len = 0usize;
        let mut removal_idx = None;
        for (idx, bar) in bars.iter().enumerate() {
            probe.on_bar(bar)?;
            let len = probe.context().bzs.len();
            if len < prev_len {
                removal_idx = Some(idx);
                break;
            }
            prev_len = len;
        }

        let removal_idx = removal_idx.expect("未找到触发 remove_unstable_zs 的数据点");
        let final_idx = (removal_idx + 5).min(bars.len() - 1);

        let mut expected_after = ChanEngine::new(config.clone());
        for bar in bars.iter().take(removal_idx + 1) {
            expected_after.on_bar(bar)?;
        }
        let expected_after_summary = collect_bzs_summary(expected_after.context());
        let expected_after_free = expected_after.bzs_list.free_item_lst.clone();

        let mut baseline = ChanEngine::new(config.clone());
        for bar in bars.iter().take(final_idx + 1) {
            baseline.on_bar(bar)?;
        }
        let baseline_summary = collect_bzs_summary(baseline.context());
        let baseline_free = baseline.bzs_list.free_item_lst.clone();

        let mut rewind = ChanEngine::new(config);
        for bar in bars.iter().take(removal_idx) {
            rewind.on_bar(bar)?;
        }
        let snapshot = capture_snapshot_and_assert(&mut rewind);
        let summary_before = collect_bzs_summary(rewind.context());
        let free_before = rewind.bzs_list.free_item_lst.clone();

        let removal_bar = &bars[removal_idx];
        rewind.on_bar(removal_bar)?;
        let summary_after_once = collect_bzs_summary(rewind.context());
        assert!(
            summary_after_once.len() < summary_before.len(),
            "未观察到中枢数量减少，remove_unstable_zs 未生效"
        );
        assert_eq!(
            summary_after_once, expected_after_summary,
            "单步结果与基线不一致"
        );
        assert_eq!(
            rewind.bzs_list.free_item_lst, expected_after_free,
            "单步执行后的 free_item_lst 与基线不一致"
        );

        rewind.restore_snapshot(&snapshot);
        rewind.cal_seg_and_zs()?;

        assert_eq!(
            collect_bzs_summary(rewind.context()),
            summary_before,
            "恢复后中枢列表未回到捕获状态"
        );
        assert_eq!(
            rewind.bzs_list.free_item_lst, free_before,
            "恢复后 free_item_lst 未回到捕获状态"
        );

        for idx in removal_idx..=final_idx {
            rewind.on_bar(&bars[idx])?;
        }

        assert_eq!(
            collect_bzs_summary(rewind.context()),
            baseline_summary,
            "回放后中枢列表与基线不一致"
        );
        assert_eq!(
            rewind.bzs_list.free_item_lst, baseline_free,
            "回放后 free_item_lst 与基线不一致"
        );

        Ok(())
    }

    /// over_seg 算法下 update_overseg_zs 的快照恢复。
    #[test]
    fn snapshot_bzs_overseg_update_restores() -> TestResult<()> {
        let specs = [
            (FxType::Bottom, KLineCombineDir::Up, 120.0, 110.0),
            (FxType::Top, KLineCombineDir::Down, 121.0, 111.0),
            (FxType::Bottom, KLineCombineDir::Up, 120.5, 112.0),
            (FxType::Top, KLineCombineDir::Down, 123.0, 113.5),
            (FxType::Bottom, KLineCombineDir::Up, 124.0, 114.5),
        ];
        let mut ctx = build_bzs_context(&specs)?;

        let mut base_zs = chan_core::CZS::<chan_core::CBi>::new(&ctx, Some(vec![0, 1]), true)?;
        // 调整范围以便 element 2 在中枢内部
        base_zs.low = 112.0;
        base_zs.high = 120.8;
        base_zs.peak_low = 110.5;
        base_zs.peak_high = 121.5;
        base_zs.end_element_id = 1;
        base_zs.end_klu_id = ctx.bis[1].end_klc_idx;

        ctx.bzs = vec![base_zs.clone()];

        let mut zs_config = ZSConfig::default();
        zs_config.zs_algo = ZSAlgo::OverSeg;
        let mut zs_list = ZSList::<chan_core::CBi>::new(Some(zs_config));

        let summary_before = collect_bzs_summary(&ctx);
        let snapshot = zs_list.take_snapshot(&ctx);
        let free_before = zs_list.free_item_lst.clone();
        let last_pos_before = zs_list.last_sure_pos;

        zs_list.update_overseg_zs(&mut ctx, 2)?;

        let extended_summary = collect_bzs_summary(&ctx);
        assert_eq!(ctx.bzs[0].end_element_id, 2, "中枢未扩展至新的尾元素");
        assert!(
            zs_list.free_item_lst.is_empty(),
            "try_add_to_end 路径不应向 free_item_lst 写入数据"
        );

        zs_list.restore_snapshot(&mut ctx, &snapshot);

        assert_eq!(
            collect_bzs_summary(&ctx),
            summary_before,
            "恢复后中枢应回到快照状态"
        );
        assert_eq!(
            zs_list.free_item_lst, free_before,
            "恢复后 free_item_lst 未回到快照值"
        );
        assert_eq!(
            zs_list.last_sure_pos, last_pos_before,
            "恢复后 last_sure_pos 未回到快照值"
        );

        zs_list.update_overseg_zs(&mut ctx, 2)?;
        assert_eq!(
            collect_bzs_summary(&ctx),
            extended_summary,
            "恢复后再次扩展结果与首次不一致"
        );

        Ok(())
    }

    /// 线段级中枢。
    #[test]
    fn snapshot_szs_tail_alignment() -> TestResult<()> {
        let config = ChanConfig::default();
        let mut baseline = ChanEngine::new(config.clone());
        let mut rewind = ChanEngine::new(config);

        let bars = sample_from_csv("../test_data/klu_1m.csv", 0)?;

        for bar in &bars {
            baseline.on_bar(bar)?;
        }

        let mut capture_idx = None;
        for (idx, bar) in bars.iter().enumerate() {
            rewind.on_bar(bar)?;
            if rewind.context().szs.iter().any(|zs| zs.is_sure) {
                capture_idx = Some(idx);
                break;
            }
        }

        let capture_idx = capture_idx.expect("数据不足以形成线段级确认中枢");
        let szs_len_before = rewind.context().szs.len();
        let confirmed_tail: Vec<_> = rewind
            .context()
            .szs
            .iter()
            .rev()
            .filter(|zs| zs.is_sure)
            .take(2)
            .cloned()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let tail: Vec<_> = rewind
            .context()
            .szs
            .iter()
            .skip(szs_len_before.saturating_sub(2))
            .cloned()
            .collect();

        let confirmed_before = collect_confirmed_zs(&rewind.context().szs);

        let snapshot = capture_snapshot_and_assert(&mut rewind);

        let next_idx = capture_idx + 1;
        assert!(next_idx < bars.len(), "缺少尾部测试数据");
        rewind.on_bar(&bars[next_idx])?;

        rewind.restore_snapshot(&snapshot);

        assert_eq!(
            confirmed_before,
            collect_confirmed_zs(&rewind.context().szs),
            "恢复后确认线段中枢与快照时不一致"
        );

        assert_eq!(rewind.context().szs.len(), szs_len_before);

        let restored_tail: Vec<_> = rewind
            .context()
            .szs
            .iter()
            .skip(szs_len_before.saturating_sub(2))
            .cloned()
            .collect();
        assert_eq!(tail.len(), restored_tail.len());
        for (lhs, rhs) in tail.iter().zip(restored_tail.iter()) {
            assert_eq!(
                lhs.begin_element_id, rhs.begin_element_id,
                "SZS begin mismatch"
            );
            assert_eq!(lhs.end_element_id, rhs.end_element_id, "SZS end mismatch");
            assert_eq!(lhs.is_sure, rhs.is_sure, "SZS is_sure mismatch");
            assert_eq!(
                lhs.element_list, rhs.element_list,
                "SZS element_list mismatch"
            );
        }

        let restored_confirmed: Vec<_> = rewind
            .context()
            .szs
            .iter()
            .rev()
            .filter(|zs| zs.is_sure)
            .take(2)
            .cloned()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        assert_eq!(confirmed_tail.len(), restored_confirmed.len());
        for (lhs, rhs) in confirmed_tail.iter().zip(restored_confirmed.iter()) {
            assert_eq!(
                lhs.begin_element_id, rhs.begin_element_id,
                "确认线段中枢 begin mismatch"
            );
            assert_eq!(
                lhs.end_element_id, rhs.end_element_id,
                "确认线段中枢 end mismatch"
            );
            assert_eq!(
                lhs.element_list, rhs.element_list,
                "确认线段中枢 element_list mismatch"
            );
        }

        for idx in next_idx..bars.len() {
            rewind.on_bar(&bars[idx])?;
        }

        let expect = &baseline.context().szs;
        let actual = &rewind.context().szs;

        assert_eq!(expect.len(), actual.len(), "SZS 数量不一致");
        for (lhs, rhs) in expect.iter().zip(actual.iter()) {
            assert_eq!(
                lhs.begin_element_id, rhs.begin_element_id,
                "SZS begin mismatch"
            );
            assert_eq!(lhs.end_element_id, rhs.end_element_id, "SZS end mismatch");
            assert_eq!(lhs.is_sure, rhs.is_sure, "SZS is_sure mismatch");
            assert_eq!(
                lhs.element_list, rhs.element_list,
                "SZS element_list mismatch"
            );
        }

        Ok(())
    }

    /// 买卖点：确认区 + 尾段游标。
    #[test]
    fn snapshot_bsp_tail_with_cursors() -> TestResult<()> {
        let config = ChanConfig::default();
        let mut baseline = ChanEngine::new(config.clone());
        let mut rewind = ChanEngine::new(config);

        let bars = sample_from_csv("../test_data/klu_1m.csv", 0)?;

        let mut snapshot = None;
        let mut capture_idx = 0usize;
        let mut final_idx: Option<usize> = None;
        let mut baseline_confirmed_bbs: Option<Vec<_>> = None;
        let mut baseline_confirmed_sbs: Option<Vec<_>> = None;

        for (idx, bar) in bars.iter().enumerate() {
            baseline.on_bar(bar)?;
            rewind.on_bar(bar)?;

            if snapshot.is_none()
                && rewind.context().bbs_point_list.iter_ordered_infos().count() > 0
            {
                snapshot = Some(capture_snapshot_and_assert(&mut rewind));
                capture_idx = idx;
                baseline_confirmed_bbs = Some(collect_confirmed_entries(
                    &baseline.context().bbs_point_list,
                    baseline.context().bbs_point_list.last_sure_pos,
                ));
                baseline_confirmed_sbs = Some(collect_confirmed_entries(
                    &baseline.context().sbs_point_list,
                    baseline.context().sbs_point_list.last_sure_pos,
                ));
            } else if snapshot.is_some() && idx >= capture_idx + 5 {
                final_idx = Some(idx);
                break;
            }
        }

        let tail_snapshot = Some(collect_tail_entries(&rewind.context().bbs_point_list));

        let snapshot = snapshot.expect("未捕获到买卖点快照");
        let final_idx = final_idx.unwrap_or(capture_idx + 1);

        rewind.restore_snapshot(&snapshot);

        let confirmed_after_restore_bbs = collect_confirmed_entries(
            &rewind.context().bbs_point_list,
            rewind.context().bbs_point_list.last_sure_pos,
        );
        assert_eq!(
            confirmed_after_restore_bbs,
            baseline_confirmed_bbs.expect("缺少基线确认买卖点"),
            "恢复后确认买卖点与快照状态不一致"
        );

        let confirmed_after_restore_sbs = collect_confirmed_entries(
            &rewind.context().sbs_point_list,
            rewind.context().sbs_point_list.last_sure_pos,
        );
        assert_eq!(
            confirmed_after_restore_sbs,
            baseline_confirmed_sbs.expect("缺少基线线段买卖点"),
            "恢复后确认线段买卖点与快照状态不一致"
        );

        rewind.cal_seg_and_zs()?;

        for idx in capture_idx + 1..=final_idx {
            rewind.on_bar(&bars[idx])?;
        }

        assert_eq!(
            baseline.context().bbs_point_list.last_sure_pos,
            rewind.context().bbs_point_list.last_sure_pos,
            "笔级买卖点 last_sure_pos 不一致"
        );
        assert_eq!(
            baseline.context().bbs_point_list.last_sure_seg_idx,
            rewind.context().bbs_point_list.last_sure_seg_idx,
            "笔级买卖点 last_sure_seg_idx 不一致"
        );

        assert_eq!(
            baseline.context().sbs_point_list.last_sure_pos,
            rewind.context().sbs_point_list.last_sure_pos,
            "线段级买卖点 last_sure_pos 不一致"
        );
        assert_eq!(
            baseline.context().sbs_point_list.last_sure_seg_idx,
            rewind.context().sbs_point_list.last_sure_seg_idx,
            "线段级买卖点 last_sure_seg_idx 不一致"
        );

        assert_eq!(
            collect_bsp_entries(&baseline.context().bbs_point_list),
            collect_bsp_entries(&rewind.context().bbs_point_list),
            "笔级买卖点条目不一致"
        );
        if let Some(tail) = tail_snapshot {
            let tail_after = collect_tail_entries(&rewind.context().bbs_point_list);
            assert_eq!(tail, tail_after, "尾段买卖点条目不一致");
        }
        assert_eq!(
            collect_bsp_entries(&baseline.context().sbs_point_list),
            collect_bsp_entries(&rewind.context().sbs_point_list),
            "线段级买卖点条目不一致"
        );

        Ok(())
    }

    /// 买卖点：确认区覆盖（手工模拟同段增量类型追加）。
    #[test]
    fn snapshot_bsp_prefix_override_restores() -> TestResult<()> {
        let config = ChanConfig::default();
        let bars = sample_from_csv("../test_data/klu_1m.csv", 0)?;

        let mut baseline = ChanEngine::new(config.clone());
        let mut rewind = ChanEngine::new(config);

        let mut capture_idx = None;
        for (idx, bar) in bars.iter().enumerate() {
            baseline.on_bar(bar)?;
            rewind.on_bar(bar)?;

            if idx + 1 >= bars.len() {
                break;
            }

            let confirmed = collect_confirmed_entries(
                &baseline.context().bbs_point_list,
                baseline.context().bbs_point_list.last_sure_pos,
            );
            let tail = collect_tail_entries(&baseline.context().bbs_point_list);
            if !confirmed.is_empty() && !tail.is_empty() {
                capture_idx = Some(idx);
                break;
            }
        }

        let capture_idx =
            capture_idx.ok_or_else(|| anyhow!("未找到同时具备确认区和尾段买卖点的测试场景"))?;
        ensure!(
            capture_idx + 1 < bars.len(),
            "样本不足以验证 prefix override"
        );

        let snapshot = capture_snapshot_and_assert(&mut rewind);

        let confirmed_before = collect_confirmed_entries(
            &rewind.context().bbs_point_list,
            rewind.context().bbs_point_list.last_sure_pos,
        );
        let tail_before = collect_tail_entries(&rewind.context().bbs_point_list);
        ensure!(
            !confirmed_before.is_empty(),
            "确认区为空，无法选择目标买卖点"
        );
        let target_element = confirmed_before.last().unwrap().0;
        let types_before = confirmed_before.last().unwrap().3.clone();
        let new_type = pick_additional_type(&types_before)?;

        let event_idx = capture_idx + 1;
        baseline.on_bar(&bars[event_idx])?;
        rewind.on_bar(&bars[event_idx])?;

        append_type(
            &mut baseline.context_mut().bbs_point_list,
            target_element,
            new_type,
        )?;
        append_type(
            &mut rewind.context_mut().bbs_point_list,
            target_element,
            new_type,
        )?;

        let entry_after = collect_bsp_entries(&baseline.context().bbs_point_list)
            .into_iter()
            .find(|entry| entry.0 == target_element)
            .expect("事件后目标买卖点缺失");
        ensure!(
            entry_after.3.contains(&new_type),
            "事件后未为目标买卖点追加类型"
        );
        let tail_after = collect_tail_entries(&baseline.context().bbs_point_list);

        rewind.restore_snapshot(&snapshot);

        let entry_after_restore = collect_bsp_entries(&rewind.context().bbs_point_list)
            .into_iter()
            .find(|entry| entry.0 == target_element)
            .expect("恢复后目标买卖点缺失");
        assert!(
            !entry_after_restore.3.contains(&new_type),
            "恢复后（重算前）不应保留事件后的新增类型"
        );
        assert_eq!(
            collect_tail_entries(&rewind.context().bbs_point_list),
            tail_before,
            "恢复后（重算前）尾段应回到快照状态"
        );

        rewind.cal_seg_and_zs()?;

        let entry_after_recompute = collect_bsp_entries(&rewind.context().bbs_point_list)
            .into_iter()
            .find(|entry| entry.0 == target_element)
            .expect("重算后目标买卖点缺失");
        assert!(
            !entry_after_recompute.3.contains(&new_type),
            "重算后目标买卖点不应保留新增类型"
        );
        assert_eq!(
            collect_tail_entries(&rewind.context().bbs_point_list),
            tail_before,
            "重算后尾段应回到快照状态"
        );
        assert!(
            collect_confirmed_entries(
                &rewind.context().bbs_point_list,
                rewind.context().bbs_point_list.last_sure_pos,
            )
            .iter()
            .all(|entry| !(entry.0 == target_element && entry.3.contains(&new_type))),
            "重算后确认区不应包含新增类型"
        );

        rewind.on_bar(&bars[event_idx])?;
        append_type(
            &mut rewind.context_mut().bbs_point_list,
            target_element,
            new_type,
        )?;

        assert_eq!(
            collect_tail_entries(&rewind.context().bbs_point_list),
            tail_after,
            "重放后尾段应与事件后一致"
        );
        assert_eq!(
            collect_bsp_entries(&rewind.context().bbs_point_list),
            collect_bsp_entries(&baseline.context().bbs_point_list),
            "重放后买卖点集合与基线不一致"
        );

        let final_idx = (event_idx + 5).min(bars.len() - 1);
        for idx in event_idx + 1..=final_idx {
            baseline.on_bar(&bars[idx])?;
            rewind.on_bar(&bars[idx])?;
        }

        assert_eq!(
            baseline.context().bbs_point_list.last_sure_pos,
            rewind.context().bbs_point_list.last_sure_pos,
            "尾部推进后 last_sure_pos 不一致"
        );
        assert_eq!(
            baseline.context().bbs_point_list.last_sure_seg_idx,
            rewind.context().bbs_point_list.last_sure_seg_idx,
            "尾部推进后 last_sure_seg_idx 不一致"
        );
        assert_eq!(
            collect_bsp_entries(&baseline.context().bbs_point_list),
            collect_bsp_entries(&rewind.context().bbs_point_list),
            "尾部推进后买卖点集合不一致"
        );

        Ok(())
    }

    /// 买卖点：treat_bs?/relate_bsp1 生成的条目保持一致。
    #[test]
    fn snapshot_bsp_treat_branches_restore() -> TestResult<()> {
        let config = ChanConfig::default();
        let bars = sample_from_csv("../test_data/klu_1m.csv", 0)?;

        let (capture_idx, target_element) = find_bsp_treat_capture_idx(&bars, &config)?;
        let final_idx = (capture_idx + 6).min(bars.len().saturating_sub(1));

        let mut baseline = ChanEngine::new(config.clone());
        let mut rewind = ChanEngine::new(config);

        for idx in 0..=capture_idx {
            baseline.on_bar(&bars[idx])?;
            rewind.on_bar(&bars[idx])?;
        }

        let snapshot = capture_snapshot_and_assert(&mut rewind);

        let entry_before = fetch_bsp_entry(&rewind.context().bbs_point_list, target_element)
            .ok_or_else(|| anyhow!("捕获时目标买卖点不存在"))?;
        ensure!(entry_before.4.is_some(), "目标买卖点应包含 relate_bsp1");
        let target_info = rewind
            .get_bsp_list()
            .into_iter()
            .find(|info| info.bi_idx() == target_element)
            .ok_or_else(|| anyhow!("公开 API 未能读取目标买卖点"))?;
        let related = rewind
            .bi_bsp_related_bsp1_info(&target_info)
            .ok_or_else(|| anyhow!("公开 API 未能按 BspInfo 读取关联一类买卖点"))?;
        assert_eq!(
            Some(related.element),
            entry_before.4,
            "按 BspInfo 读取的关联一类买卖点索引不匹配"
        );
        ensure!(
            entry_before.3.iter().any(|ty| matches!(
                ty,
                BSPointType::T2 | BSPointType::T2S | BSPointType::T3A | BSPointType::T3B
            )),
            "目标买卖点应为 treat_bs? 生成的类型"
        );
        let confirmed_before = collect_confirmed_entries(
            &rewind.context().bbs_point_list,
            rewind.context().bbs_point_list.last_sure_pos,
        );
        let tail_before = collect_tail_entries(&rewind.context().bbs_point_list);

        ensure!(!tail_before.is_empty(), "捕获时应存在尾段买卖点");

        for idx in capture_idx + 1..=final_idx {
            baseline.on_bar(&bars[idx])?;
            rewind.on_bar(&bars[idx])?;
        }

        let baseline_entries_final = collect_bsp_entries(&baseline.context().bbs_point_list);

        rewind.restore_snapshot(&snapshot);

        let entry_after_restore = fetch_bsp_entry(&rewind.context().bbs_point_list, target_element)
            .ok_or_else(|| anyhow!("恢复后目标买卖点缺失"))?;
        assert_eq!(
            entry_after_restore.3, entry_before.3,
            "恢复后目标买卖点类型不匹配"
        );
        assert_eq!(
            entry_after_restore.4, entry_before.4,
            "恢复后目标买卖点 relate_bsp1 不匹配"
        );
        assert_eq!(
            collect_tail_entries(&rewind.context().bbs_point_list),
            tail_before,
            "恢复后尾段买卖点与快照不一致"
        );
        assert_eq!(
            collect_confirmed_entries(
                &rewind.context().bbs_point_list,
                rewind.context().bbs_point_list.last_sure_pos,
            ),
            confirmed_before,
            "恢复后确认区买卖点与快照不一致"
        );

        rewind.cal_seg_and_zs()?;

        for idx in capture_idx + 1..=final_idx {
            rewind.on_bar(&bars[idx])?;
        }

        assert_eq!(
            collect_bsp_entries(&rewind.context().bbs_point_list),
            baseline_entries_final,
            "重放后买卖点集合与基线不一致"
        );

        Ok(())
    }

    /// 线段级买卖点。
    #[test]
    fn snapshot_seg_bsp_tail_with_cursors() -> TestResult<()> {
        // 复用笔级买卖点测试即可：笔/线段买卖点都在 `collect_bsp_entries` 中对比。
        snapshot_bsp_tail_with_cursors()
    }

    /// 指标模型尾部状态。
    #[test]
    fn snapshot_metric_models_tail() -> TestResult<()> {
        let mut config = ChanConfig::default();
        config.global_config.mean_metrics = vec![3];
        config.global_config.trend_metrics = vec![3];
        config.indicators.macd.fast = 3;
        config.indicators.macd.slow = 6;
        config.indicators.macd.signal = 4;
        config.indicators.boll.period = 5;
        config.indicators.rsi.period = 6;
        config.indicators.kdj.period = 4;

        let mut baseline = ChanEngine::new(config.clone());
        let mut rewind = ChanEngine::new(config);

        let bars = sample_from_csv("../test_data/klu_1m.csv", 0)?;

        let mut snapshot = None;
        let mut capture_idx = 0usize;
        let mut final_idx: Option<usize> = None;

        for (idx, bar) in bars.iter().enumerate() {
            baseline.on_bar(bar)?;
            rewind.on_bar(bar)?;

            if snapshot.is_none() && metrics_ready(rewind.context()) {
                snapshot = Some(capture_snapshot_and_assert(&mut rewind));
                capture_idx = idx;
            } else if snapshot.is_some() {
                final_idx = Some(idx);
                break;
            }
        }

        let snapshot = snapshot.expect("未捕获到指标快照");
        let final_idx = final_idx.ok_or_else(|| anyhow!("缺少用于回放的后续样本"))?;
        ensure!(
            final_idx == capture_idx + 1,
            "指标快照仅验证单根回放，请检查测试设定"
        );

        rewind.restore_snapshot(&snapshot);
        rewind.cal_seg_and_zs()?;

        rewind.on_bar(&bars[final_idx])?;

        assert_eq!(
            metric_signature(baseline.context()),
            metric_signature(rewind.context()),
            "指标模型数据不一致"
        );

        Ok(())
    }

    /// 指标模型：窗口溢出后回滚恢复。
    #[test]
    fn snapshot_metric_models_window_rotation() -> TestResult<()> {
        let mut config = ChanConfig::default();
        config.global_config.mean_metrics = vec![3];
        config.global_config.trend_metrics = vec![3];
        config.indicators.boll.period = 3;

        let mut baseline = ChanEngine::new(config.clone());
        let mut rewind = ChanEngine::new(config);

        let bars = sample_from_csv("../test_data/klu_1m.csv", 0)?;

        let mut capture_idx = None;

        for (idx, bar) in bars.iter().enumerate() {
            baseline.on_bar(bar)?;
            rewind.on_bar(bar)?;

            if boll_window(rewind.context()).map_or(false, |arr| arr.len() == 3)
                && trend_window(rewind.context()).map_or(false, |arr| arr.len() == 3)
            {
                capture_idx = Some(idx);
                break;
            }
        }

        let capture_idx = capture_idx.ok_or_else(|| anyhow!("指标窗口未达到目标长度"))?;
        ensure!(capture_idx + 1 < bars.len(), "样本不足以测试窗口轮换");

        let snapshot = capture_snapshot_and_assert(&mut rewind);

        let boll_before = boll_window(rewind.context()).expect("捕获时应存在 BOLL 窗口");
        let trend_before = trend_window(rewind.context()).expect("捕获时应存在 Trend 窗口");

        let replay_idx = capture_idx + 1;
        baseline.on_bar(&bars[replay_idx])?;
        rewind.on_bar(&bars[replay_idx])?;

        rewind.restore_snapshot(&snapshot);

        assert_eq!(
            boll_window(rewind.context()).unwrap(),
            boll_before,
            "恢复后 BOLL 窗口未还原"
        );
        assert_eq!(
            trend_window(rewind.context()).unwrap(),
            trend_before,
            "恢复后 Trend 窗口未还原"
        );

        rewind.cal_seg_and_zs()?;

        rewind.on_bar(&bars[replay_idx])?;

        assert_eq!(
            boll_window(rewind.context()),
            boll_window(baseline.context()),
            "重放后 BOLL 窗口不一致"
        );
        assert_eq!(
            trend_window(rewind.context()),
            trend_window(baseline.context()),
            "重放后 Trend 窗口不一致"
        );

        Ok(())
    }

    fn find_peak_update_index(bars: &[KLineUnit], config: &ChanConfig) -> TestResult<usize> {
        let mut engine = ChanEngine::new(config.clone());

        for (idx, bar) in bars.iter().enumerate() {
            let before_len = engine.context().bis.len();
            let before_last = engine.context().bis.last().cloned();
            engine.on_bar(bar)?;

            if before_len > 0 && engine.context().bis.len() == before_len {
                if let (Some(prev_last), Some(curr_last)) =
                    (before_last, engine.context().bis.last())
                {
                    if prev_last.idx == curr_last.idx
                        && prev_last.end_klc_idx != curr_last.end_klc_idx
                    {
                        return Ok(idx);
                    }
                }
            }
        }

        Err(anyhow!("未找到触发 update_peak 的样本"))
    }

    fn find_virtual_multi_sure_index(bars: &[KLineUnit], config: &ChanConfig) -> TestResult<usize> {
        let mut engine = ChanEngine::new(config.clone());

        for (idx, bar) in bars.iter().enumerate() {
            engine.on_bar(bar)?;
            if let Some(last_bi) = engine.context().bis.last() {
                if !last_bi.is_sure && last_bi.sure_end.len() >= 1 {
                    return Ok(idx);
                }
            }
        }

        Err(anyhow!("未找到包含 sure_end 的虚笔"))
    }

    fn find_virtual_pen_without_sure_end_index(
        bars: &[KLineUnit],
        config: &ChanConfig,
    ) -> TestResult<usize> {
        let mut engine = ChanEngine::new(config.clone());

        for (idx, bar) in bars.iter().enumerate() {
            engine.on_bar(bar)?;
            if let Some(last_bi) = engine.context().bis.last() {
                if !last_bi.is_sure && last_bi.sure_end.is_empty() {
                    return Ok(idx);
                }
            }
        }

        Err(anyhow!("未找到不带 sure_end 的虚笔"))
    }

    fn find_virtual_append_index(bars: &[KLineUnit], config: &ChanConfig) -> TestResult<usize> {
        let mut engine = ChanEngine::new(config.clone());

        for (idx, bar) in bars.iter().enumerate() {
            let prev_len = engine.context().bis.len();
            engine.on_bar(bar)?;
            if engine.context().bis.len() > prev_len {
                if let Some(last) = engine.context().bis.last() {
                    if !last.is_sure {
                        return Ok(idx);
                    }
                }
            }
        }

        Err(anyhow!("未找到 try_add_virtual_bi 追加虚笔的场景"))
    }

    fn find_virtual_peak_update_index(
        bars: &[KLineUnit],
        config: &ChanConfig,
    ) -> TestResult<usize> {
        let mut engine = ChanEngine::new(config.clone());

        for (idx, bar) in bars.iter().enumerate() {
            engine.on_bar(bar)?;
            if let Some(last) = engine.context().bis.last() {
                if !last.is_sure && last.sure_end.len() >= 1 {
                    return Ok(idx);
                }
            }
        }

        Err(anyhow!("未找到虚笔峰值回写场景"))
    }

    fn find_free_klc_index(bars: &[KLineUnit], config: &ChanConfig) -> TestResult<usize> {
        let mut engine = ChanEngine::new(config.clone());

        for (idx, bar) in bars.iter().enumerate() {
            engine.on_bar(bar)?;
            let snapshot = capture_snapshot_and_assert(&mut engine);
            if let Some(bi_snapshot) = snapshot.bi_snapshot() {
                if bi_snapshot.free_klc_lst().len() >= 2 {
                    return Ok(idx);
                }
            }
        }

        Err(anyhow!("未找到满足 free_klc_lst 条件的样本"))
    }

    fn assert_bi_lists_eq(expect: &[chan_core::CBi], actual: &[chan_core::CBi]) {
        assert_eq!(expect.len(), actual.len(), "笔数量不一致");
        for (lhs, rhs) in expect.iter().zip(actual.iter()) {
            assert_eq!(lhs.idx, rhs.idx, "笔 idx mismatch");
            assert_eq!(lhs.begin_klc_idx, rhs.begin_klc_idx, "begin mismatch");
            assert_eq!(lhs.end_klc_idx, rhs.end_klc_idx, "end mismatch");
            assert_eq!(lhs.direction, rhs.direction, "direction mismatch");
            assert_eq!(lhs.is_sure, rhs.is_sure, "is_sure mismatch");
            assert_eq!(lhs.sure_end, rhs.sure_end, "sure_end mismatch");
        }
    }

    fn segment_reasons(ctx: &chan_core::AnalysisContext) -> Vec<SegReason> {
        ctx.segs.iter().map(|seg| seg.reason).collect()
    }

    fn collect_bzs_summary(ctx: &chan_core::AnalysisContext) -> Vec<(usize, usize, bool)> {
        ctx.bzs
            .iter()
            .map(|zs| (zs.begin_element_id, zs.end_element_id, zs.is_sure))
            .collect()
    }

    fn exercise_collect_left_force(target: SegReason) -> TestResult<()> {
        let config = ChanConfig::default();
        let bars = sample_from_csv("../test_data/klu_1m.csv", 0)?;

        let mut baseline = ChanEngine::new(config.clone());
        let mut rewind = ChanEngine::new(config);

        let mut capture_snapshot = None;
        let mut capture_idx = 0usize;
        let mut reasons_at_capture = Vec::new();
        let mut final_idx = bars.len().saturating_sub(1);

        for (idx, bar) in bars.iter().enumerate() {
            baseline.on_bar(bar)?;
            rewind.on_bar(bar)?;

            let reasons = segment_reasons(rewind.context());
            if capture_snapshot.is_none() && reasons.iter().any(|&r| r == target) {
                capture_snapshot = Some(capture_snapshot_and_assert(&mut rewind));
                capture_idx = idx;
                reasons_at_capture = reasons;
            } else if capture_snapshot.is_some() && idx >= capture_idx + 5 {
                final_idx = idx;
                break;
            }
        }

        let snapshot =
            capture_snapshot.ok_or_else(|| anyhow!("未触发 {} 分支用于测试", target.as_str()))?;

        ensure!(
            reasons_at_capture.iter().any(|&r| r == target),
            "{} 捕获状态缺少目标 reason",
            target.as_str()
        );

        rewind.restore_snapshot(&snapshot);
        rewind.cal_seg_and_zs()?;

        assert_eq!(
            segment_reasons(rewind.context()),
            reasons_at_capture,
            "{} 恢复后 reason 不一致",
            target.as_str()
        );

        if capture_idx < final_idx {
            for idx in capture_idx + 1..=final_idx {
                rewind.on_bar(&bars[idx])?;
            }
        }

        let expected = segment_reasons(baseline.context());
        let actual = segment_reasons(rewind.context());
        assert_eq!(expected, actual, "{} 回放后线段不一致", target.as_str());

        Ok(())
    }

    fn capture_snapshot_and_assert(engine: &mut ChanEngine) -> EngineSnapshot {
        let snapshot = engine.capture_snapshot();
        assert_engine_snapshot_minimal(engine, &snapshot);
        snapshot
    }

    fn assert_engine_snapshot_minimal(engine: &ChanEngine, snapshot: &EngineSnapshot) {
        let ctx = engine.context();

        if let Some(bi_snapshot) = snapshot.bi_snapshot() {
            let expected_max_tail_len = if engine.config.bi_config.bi_allow_sub_peak {
                2
            } else {
                4
            };
            let mut expected_tail: Vec<_> = ctx
                .bis
                .iter()
                .rev()
                .take(bi_snapshot.tail().len())
                .cloned()
                .collect();
            expected_tail.reverse();

            let facts = BiSnapshotMinimalFacts {
                expected_max_tail_len,
                snapshot_tail_len: bi_snapshot.tail().len(),
                snapshot_bis_len: bi_snapshot.bis_len(),
                actual_bis_len: ctx.bis.len(),
                snapshot_tail_indices: bi_slice_indices(bi_snapshot.tail()),
                expected_tail_indices: bi_slice_indices(&expected_tail),
            };
            assert_bi_snapshot_minimal_facts(&facts);
        }

        if let Some(seg_snapshot) = snapshot.seg_snapshot() {
            let segs = &ctx.segs;
            let confirmed_len_expected = segs
                .iter()
                .rposition(|seg| seg.is_sure)
                .map_or(0, |idx| idx + 1);
            let first_unstable = segs
                .iter()
                .position(|seg| !seg.ele_inside_is_sure)
                .unwrap_or(segs.len());
            let confirmed_guard = confirmed_len_expected.saturating_sub(1);
            let immutable_len_expected = confirmed_guard.min(first_unstable);
            assert_eq!(
                seg_snapshot.confirmed_len(),
                confirmed_len_expected,
                "SegSnapshot confirmed_len 不一致"
            );
            let expected_tail_summary = seg_slice_summary(&segs[immutable_len_expected..]);
            let snapshot_tail_summary = seg_slice_summary(seg_snapshot.tail());
            assert_eq!(
                snapshot_tail_summary, expected_tail_summary,
                "SegSnapshot tail 不匹配"
            );
            match (confirmed_len_expected, seg_snapshot.last_confirmed()) {
                (0, None) => {}
                (0, Some(_)) => panic!("SegSnapshot 不应包含 last_confirmed"),
                (_, Some(last)) => {
                    let expected = seg_summary(&segs[immutable_len_expected]);
                    assert_eq!(
                        seg_summary(last),
                        expected,
                        "SegSnapshot last_confirmed 不匹配"
                    );
                }
                (_, None) => panic!("SegSnapshot 缺少 last_confirmed"),
            }
        }

        if let Some(segseg_snapshot) = snapshot.segseg_snapshot() {
            let segs = &ctx.segs_seg;
            let confirmed_len_expected = segs
                .iter()
                .rposition(|seg| seg.is_sure)
                .map_or(0, |idx| idx + 1);
            let first_unstable = segs
                .iter()
                .position(|seg| !seg.ele_inside_is_sure)
                .unwrap_or(segs.len());
            let confirmed_guard = confirmed_len_expected.saturating_sub(1);
            let immutable_len_expected = confirmed_guard.min(first_unstable);
            assert_eq!(
                segseg_snapshot.confirmed_len(),
                confirmed_len_expected,
                "SegSegSnapshot confirmed_len 不一致"
            );
            let expected_tail_summary = seg_slice_summary(&segs[immutable_len_expected..]);
            let snapshot_tail_summary = seg_slice_summary(segseg_snapshot.tail());
            assert_eq!(
                snapshot_tail_summary, expected_tail_summary,
                "SegSegSnapshot tail 不匹配"
            );
            match (confirmed_len_expected, segseg_snapshot.last_confirmed()) {
                (0, None) => {}
                (0, Some(_)) => panic!("SegSegSnapshot 不应包含 last_confirmed"),
                (_, Some(last)) => {
                    let expected = seg_summary(&segs[immutable_len_expected]);
                    assert_eq!(
                        seg_summary(last),
                        expected,
                        "SegSegSnapshot last_confirmed 不匹配"
                    );
                }
                (_, None) => panic!("SegSegSnapshot 缺少 last_confirmed"),
            }
        }

        if let Some(bzs_snapshot) = snapshot.bzs_snapshot() {
            let bzs = &ctx.bzs;
            let begin_cutoff = if engine.bzs_list.last_sure_pos < 0 {
                0
            } else {
                let mut idx = bzs.len();
                while idx > 0 {
                    let begin = bzs[idx - 1].begin_element_id as isize;
                    if begin >= engine.bzs_list.last_sure_pos {
                        idx -= 1;
                    } else {
                        break;
                    }
                }
                idx
            };
            let immutable_len_expected = begin_cutoff;
            assert_eq!(
                bzs_snapshot.immutable_len(),
                immutable_len_expected,
                "BzsSnapshot immutable_len 不一致"
            );
            assert_eq!(
                bzs_snapshot.confirmed_len(),
                immutable_len_expected,
                "BzsSnapshot confirmed_len 不一致"
            );
            let expected_tail_summary = zs_slice_summary(&bzs[immutable_len_expected..]);
            let snapshot_tail_summary = zs_slice_summary(bzs_snapshot.tail());
            assert_eq!(
                snapshot_tail_summary, expected_tail_summary,
                "BzsSnapshot tail 不匹配"
            );
            assert_eq!(
                bzs_snapshot.free_item_lst(),
                engine.bzs_list.free_item_lst.as_slice(),
                "BzsSnapshot free_item_lst 不一致"
            );
            assert_eq!(
                bzs_snapshot.last_sure_pos(),
                engine.bzs_list.last_sure_pos,
                "BzsSnapshot last_sure_pos 不一致"
            );
            assert_eq!(
                bzs_snapshot.last_seg_idx(),
                engine.bzs_list.last_seg_idx,
                "BzsSnapshot last_seg_idx 不一致"
            );
            assert!(
                bzs_snapshot.last_confirmed().is_none(),
                "BzsSnapshot last_confirmed 应为空"
            );
        }

        if let Some(szs_snapshot) = snapshot.szs_snapshot() {
            let szs = &ctx.szs;
            let begin_cutoff = if engine.szs_list.last_sure_pos < 0 {
                0
            } else {
                let mut idx = szs.len();
                while idx > 0 {
                    let begin = szs[idx - 1].begin_element_id as isize;
                    if begin >= engine.szs_list.last_sure_pos {
                        idx -= 1;
                    } else {
                        break;
                    }
                }
                idx
            };
            let immutable_len_expected = begin_cutoff;
            assert_eq!(
                szs_snapshot.confirmed_len(),
                immutable_len_expected,
                "SzsSnapshot confirmed_len 不一致"
            );
            assert_eq!(
                szs_snapshot.immutable_len(),
                immutable_len_expected,
                "SzsSnapshot immutable_len 不一致"
            );
            let expected_tail_summary = zs_slice_summary(&szs[immutable_len_expected..]);
            let snapshot_tail_summary = zs_slice_summary(szs_snapshot.tail());
            assert_eq!(
                snapshot_tail_summary, expected_tail_summary,
                "SzsSnapshot tail 不匹配"
            );
            assert_eq!(
                szs_snapshot.free_item_lst(),
                engine.szs_list.free_item_lst.as_slice(),
                "SzsSnapshot free_item_lst 不一致"
            );
            assert_eq!(
                szs_snapshot.last_sure_pos(),
                engine.szs_list.last_sure_pos,
                "SzsSnapshot last_sure_pos 不一致"
            );
            assert_eq!(
                szs_snapshot.last_seg_idx(),
                engine.szs_list.last_seg_idx,
                "SzsSnapshot last_seg_idx 不一致"
            );
            assert!(
                szs_snapshot.last_confirmed().is_none(),
                "SzsSnapshot last_confirmed 应为空"
            );
        }
    }

    fn seg_slice_summary<T>(slice: &[chan_core::CSeg<T>]) -> Vec<(usize, usize, usize, bool)>
    where
        T: Element + ElementProvider,
    {
        slice.iter().map(seg_summary).collect()
    }

    fn seg_summary<T>(seg: &chan_core::CSeg<T>) -> (usize, usize, usize, bool)
    where
        T: Element + ElementProvider,
    {
        (
            seg.id,
            seg.start_element_id,
            seg.end_element_id,
            seg.is_sure,
        )
    }

    fn zs_slice_summary<T>(slice: &[chan_core::CZS<T>]) -> Vec<(usize, usize, bool)>
    where
        T: Element + ElementProvider,
    {
        slice.iter().map(zs_summary).collect()
    }

    fn zs_summary<T>(zs: &chan_core::CZS<T>) -> (usize, usize, bool)
    where
        T: Element + ElementProvider,
    {
        (zs.begin_element_id, zs.end_element_id, zs.is_sure)
    }

    /// 提取笔切片的业务索引，便于快照断言屏蔽非关键字段。
    fn bi_slice_indices(slice: &[chan_core::CBi]) -> Vec<usize> {
        slice.iter().map(|bi| bi.idx).collect()
    }

    fn collect_bsp_entries<T>(
        list: &CBSPointList<T>,
    ) -> Vec<(usize, usize, bool, Vec<BSPointType>, Option<usize>)>
    where
        T: Element + ElementProvider + SegProvider + ZSProvider + std::fmt::Debug,
    {
        let mut entries: Vec<_> = list
            .iter_ordered_infos()
            .map(|info| {
                (
                    info.element,
                    info.klu_idx,
                    info.is_buy,
                    info.types.to_vec(),
                    info.relate_bsp1_element,
                )
            })
            .collect();
        entries.sort_by_key(|entry| entry.0);
        entries
    }

    fn fetch_bsp_entry<T>(
        list: &CBSPointList<T>,
        element_idx: usize,
    ) -> Option<(usize, usize, bool, Vec<BSPointType>, Option<usize>)>
    where
        T: Element + ElementProvider + SegProvider + ZSProvider + std::fmt::Debug,
    {
        collect_bsp_entries(list)
            .into_iter()
            .find(|entry| entry.0 == element_idx)
    }

    fn find_bsp_treat_capture_idx(
        bars: &[KLineUnit],
        config: &ChanConfig,
    ) -> TestResult<(usize, usize)> {
        let mut engine = ChanEngine::new(config.clone());

        for (idx, bar) in bars.iter().enumerate() {
            engine.on_bar(bar)?;

            if engine.context().bbs_point_list.last_sure_pos < 0 {
                continue;
            }

            let tail_exists = engine
                .context()
                .bbs_point_list
                .iter_ordered_infos()
                .any(|info| info.klu_idx as i32 > engine.context().bbs_point_list.last_sure_pos);

            if !tail_exists {
                continue;
            }

            for info in engine.context().bbs_point_list.iter_ordered_infos() {
                if info.relate_bsp1_element.is_some()
                    && info.types.iter().any(|ty| {
                        matches!(
                            ty,
                            BSPointType::T2
                                | BSPointType::T2S
                                | BSPointType::T3A
                                | BSPointType::T3B
                        )
                    })
                    && info.klu_idx as i32 <= engine.context().bbs_point_list.last_sure_pos
                {
                    return Ok((idx, info.element));
                }
            }
        }

        Err(anyhow!("未找到包含 relate_bsp1 的 treat 买卖点场景"))
    }

    fn collect_confirmed_entries<T>(
        list: &CBSPointList<T>,
        last_sure_pos: i32,
    ) -> Vec<(usize, usize, bool, Vec<BSPointType>, Option<usize>)>
    where
        T: Element + ElementProvider + SegProvider + ZSProvider + std::fmt::Debug,
    {
        if last_sure_pos < 0 {
            return Vec::new();
        }
        let limit = last_sure_pos as usize;
        collect_bsp_entries(list)
            .into_iter()
            .filter(|entry| entry.1 <= limit)
            .collect()
    }

    fn collect_tail_entries<T>(list: &CBSPointList<T>) -> Vec<(usize, bool, Vec<BSPointType>)>
    where
        T: Element + ElementProvider + SegProvider + ZSProvider + std::fmt::Debug,
    {
        let mut entries: Vec<_> = list
            .iter_ordered_infos()
            .filter(|info| info.klu_idx as i32 > list.last_sure_pos)
            .map(|info| (info.element, info.is_buy, info.types.to_vec()))
            .collect();
        entries.sort_by_key(|entry| entry.0);
        entries
    }

    fn pick_additional_type(existing: &[BSPointType]) -> TestResult<BSPointType> {
        for candidate in [
            BSPointType::T2,
            BSPointType::T2S,
            BSPointType::T3A,
            BSPointType::T3B,
            BSPointType::T1P,
        ] {
            if !existing.contains(&candidate) {
                return Ok(candidate);
            }
        }
        Err(anyhow!("目标买卖点已包含所有候选类型，无法追加新类型"))
    }

    fn append_type<T>(
        list: &mut CBSPointList<T>,
        element: usize,
        bs_type: BSPointType,
    ) -> TestResult<()>
    where
        T: Element + ElementProvider + SegProvider + ZSProvider + std::fmt::Debug,
    {
        let exists = list.with_point_mut(element, |point| {
            if !point.types.contains(&bs_type) {
                point.add_type(bs_type);
            }
        });
        if exists {
            Ok(())
        } else {
            Err(anyhow!(format!("element {element} 不存在于买卖点列表中")))
        }
    }

    fn compare_engine_for_freq(
        baseline: &CMultiChan,
        snapshot: &CMultiChan,
        freq: &CFreq,
    ) -> TestResult<()> {
        let left = baseline
            .get_engine_by_freq(freq)
            .ok_or_else(|| anyhow!(format!("基线缺少频率 {freq}")))?;
        let right = snapshot
            .get_engine_by_freq(freq)
            .ok_or_else(|| anyhow!(format!("快照缺少频率 {freq}")))?;

        compare_contexts(left.context(), right.context())?;

        ensure!(
            collect_bsp_entries(&left.context().bbs_point_list)
                == collect_bsp_entries(&right.context().bbs_point_list),
            "频率 {freq} 的笔级买卖点不一致"
        );
        ensure!(
            collect_bsp_entries(&left.context().sbs_point_list)
                == collect_bsp_entries(&right.context().sbs_point_list),
            "频率 {freq} 的线段级买卖点不一致"
        );
        let baseline_metrics = metric_signature(left.context());
        let snapshot_metrics = metric_signature(right.context());
        ensure!(
            baseline_metrics == snapshot_metrics,
            "频率 {freq} 的指标模型不一致: baseline={baseline_metrics:?}, snapshot={snapshot_metrics:?}, baseline_kdj={}, snapshot_kdj={}",
            describe_kdj(left.context()).unwrap_or_else(|| "None".to_string()),
            describe_kdj(right.context()).unwrap_or_else(|| "None".to_string())
        );

        Ok(())
    }

    fn compare_contexts(
        expected: &chan_core::AnalysisContext,
        actual: &chan_core::AnalysisContext,
    ) -> TestResult<()> {
        ensure!(
            expected.klus.len() == actual.klus.len(),
            "KLU 数量不一致: baseline={}, snapshot={}",
            expected.klus.len(),
            actual.klus.len()
        );
        for (lhs, rhs) in expected.klus.iter().zip(actual.klus.iter()) {
            ensure!(lhs.idx == rhs.idx, "KLU idx mismatch");
            ensure!(lhs.time == rhs.time, "KLU time mismatch");
            ensure!((lhs.open - rhs.open).abs() < 1e-9, "KLU open mismatch");
            ensure!((lhs.high - rhs.high).abs() < 1e-9, "KLU high mismatch");
            ensure!((lhs.low - rhs.low).abs() < 1e-9, "KLU low mismatch");
            ensure!((lhs.close - rhs.close).abs() < 1e-9, "KLU close mismatch");
        }

        ensure!(expected.klcs.len() == actual.klcs.len(), "KLC 数量不一致");
        for (lhs, rhs) in expected.klcs.iter().zip(actual.klcs.iter()) {
            ensure!(lhs.idx == rhs.idx, "KLC idx mismatch");
            ensure!(lhs.klu_start_idx == rhs.klu_start_idx, "KLC start mismatch");
            ensure!(lhs.klu_end_idx == rhs.klu_end_idx, "KLC end mismatch");
            ensure!(lhs.direction == rhs.direction, "KLC direction mismatch");
            ensure!(lhs.fx_type == rhs.fx_type, "KLC fx mismatch");
        }

        ensure!(expected.bis.len() == actual.bis.len(), "笔数量不一致");
        for (lhs, rhs) in expected.bis.iter().zip(actual.bis.iter()) {
            ensure!(lhs.idx == rhs.idx, "笔 idx mismatch");
            ensure!(lhs.begin_klc_idx == rhs.begin_klc_idx, "笔 begin mismatch");
            ensure!(lhs.end_klc_idx == rhs.end_klc_idx, "笔 end mismatch");
            ensure!(lhs.direction == rhs.direction, "笔方向 mismatch");
            ensure!(lhs.is_sure == rhs.is_sure, "笔确认状态 mismatch");
        }

        ensure!(expected.segs.len() == actual.segs.len(), "线段数量不一致");
        for (lhs, rhs) in expected.segs.iter().zip(actual.segs.iter()) {
            ensure!(lhs.id == rhs.id, "线段 id mismatch");
            ensure!(
                lhs.start_element_id == rhs.start_element_id,
                "线段 start mismatch"
            );
            ensure!(
                lhs.end_element_id == rhs.end_element_id,
                "线段 end mismatch"
            );
            ensure!(lhs.is_sure == rhs.is_sure, "线段确认状态 mismatch");
            ensure!(lhs.element_list == rhs.element_list, "线段元素 mismatch");
            ensure!(lhs.zs_lst == rhs.zs_lst, "线段中枢索引 mismatch");
        }

        ensure!(
            expected.segs_seg.len() == actual.segs_seg.len(),
            "线段的线段数量不一致"
        );
        for (lhs, rhs) in expected.segs_seg.iter().zip(actual.segs_seg.iter()) {
            ensure!(lhs.id == rhs.id, "seg-seg id mismatch");
            ensure!(
                lhs.element_list == rhs.element_list,
                "seg-seg element mismatch"
            );
            ensure!(lhs.zs_lst == rhs.zs_lst, "seg-seg 中枢列表 mismatch");
            ensure!(lhs.is_sure == rhs.is_sure, "seg-seg 确认状态 mismatch");
        }

        ensure!(expected.bzs.len() == actual.bzs.len(), "BZS 数量不一致");
        for (lhs, rhs) in expected.bzs.iter().zip(actual.bzs.iter()) {
            ensure!(lhs.is_sure == rhs.is_sure, "BZS 确认状态 mismatch");
            ensure!(
                lhs.begin_element_id == rhs.begin_element_id,
                "BZS begin mismatch"
            );
            ensure!(lhs.end_element_id == rhs.end_element_id, "BZS end mismatch");
            ensure!(lhs.element_list == rhs.element_list, "BZS 元素 mismatch");
        }

        ensure!(expected.szs.len() == actual.szs.len(), "SZS 数量不一致");
        for (lhs, rhs) in expected.szs.iter().zip(actual.szs.iter()) {
            ensure!(lhs.is_sure == rhs.is_sure, "SZS 确认状态 mismatch");
            ensure!(
                lhs.begin_element_id == rhs.begin_element_id,
                "SZS begin mismatch"
            );
            ensure!(lhs.end_element_id == rhs.end_element_id, "SZS end mismatch");
            ensure!(lhs.element_list == rhs.element_list, "SZS 元素 mismatch");
        }

        Ok(())
    }

    fn boll_window(ctx: &chan_core::AnalysisContext) -> Option<Vec<f64>> {
        ctx.metric_models.as_ref().and_then(|models| {
            models.models.iter().find_map(|model| match model {
                MetricModelEnum::Boll(boll) => Some(boll.values().to_vec()),
                _ => None,
            })
        })
    }

    fn trend_window(ctx: &chan_core::AnalysisContext) -> Option<Vec<f64>> {
        ctx.metric_models.as_ref().and_then(|models| {
            models.models.iter().find_map(|model| match model {
                MetricModelEnum::TrendModel(trend) => Some(trend.arr.clone()),
                _ => None,
            })
        })
    }

    fn collect_confirmed_zs<T>(list: &[chan_core::CZS<T>]) -> Vec<(usize, usize, Vec<usize>)>
    where
        T: Element + ElementProvider,
    {
        list.iter()
            .filter(|zs| zs.is_sure)
            .map(|zs| {
                (
                    zs.begin_element_id,
                    zs.end_element_id,
                    zs.element_list.clone(),
                )
            })
            .collect()
    }

    fn assert_engine_state_eq(
        expected: &mut ChanEngine,
        actual: &mut ChanEngine,
    ) -> TestResult<()> {
        let exp_ctx = expected.context();
        let act_ctx = actual.context();

        ensure!(
            exp_ctx.klus.len() == act_ctx.klus.len(),
            "KLU length mismatch"
        );
        for (lhs, rhs) in exp_ctx.klus.iter().zip(act_ctx.klus.iter()) {
            ensure!(lhs.idx == rhs.idx, "KLU idx mismatch");
            ensure!((lhs.open - rhs.open).abs() < 1e-9, "KLU open mismatch");
            ensure!((lhs.high - rhs.high).abs() < 1e-9, "KLU high mismatch");
            ensure!((lhs.low - rhs.low).abs() < 1e-9, "KLU low mismatch");
            ensure!((lhs.close - rhs.close).abs() < 1e-9, "KLU close mismatch");
        }

        ensure!(
            exp_ctx.klcs.len() == act_ctx.klcs.len(),
            "KLC length mismatch"
        );
        for (lhs, rhs) in exp_ctx.klcs.iter().zip(act_ctx.klcs.iter()) {
            ensure!(lhs.idx == rhs.idx, "KLC idx mismatch");
            ensure!(lhs.klu_start_idx == rhs.klu_start_idx, "KLC start mismatch");
            ensure!(lhs.klu_end_idx == rhs.klu_end_idx, "KLC end mismatch");
            ensure!(lhs.direction == rhs.direction, "KLC direction mismatch");
            ensure!(lhs.fx_type == rhs.fx_type, "KLC fx_type mismatch");
        }

        ensure!(exp_ctx.bis.len() == act_ctx.bis.len(), "Bi length mismatch");
        for (lhs, rhs) in exp_ctx.bis.iter().zip(act_ctx.bis.iter()) {
            ensure!(lhs.idx == rhs.idx, "Bi idx mismatch");
            ensure!(lhs.begin_klc_idx == rhs.begin_klc_idx, "Bi begin mismatch");
            ensure!(lhs.end_klc_idx == rhs.end_klc_idx, "Bi end mismatch");
            ensure!(lhs.direction == rhs.direction, "Bi direction mismatch");
            ensure!(lhs.is_sure == rhs.is_sure, "Bi is_sure mismatch");
        }

        ensure!(
            exp_ctx.segs.len() == act_ctx.segs.len(),
            "Seg length mismatch"
        );
        for (lhs, rhs) in exp_ctx.segs.iter().zip(act_ctx.segs.iter()) {
            ensure!(lhs.id == rhs.id, "Seg id mismatch");
            ensure!(
                lhs.start_element_id == rhs.start_element_id,
                "Seg start mismatch"
            );
            ensure!(lhs.end_element_id == rhs.end_element_id, "Seg end mismatch");
            ensure!(lhs.is_sure == rhs.is_sure, "Seg is_sure mismatch");
            ensure!(
                lhs.element_list == rhs.element_list,
                "Seg element_list mismatch"
            );
        }

        ensure!(
            exp_ctx.segs_seg.len() == act_ctx.segs_seg.len(),
            "SegSeg length mismatch"
        );
        for (lhs, rhs) in exp_ctx.segs_seg.iter().zip(act_ctx.segs_seg.iter()) {
            ensure!(lhs.id == rhs.id, "SegSeg id mismatch");
            ensure!(
                lhs.start_element_id == rhs.start_element_id,
                "SegSeg start mismatch"
            );
            ensure!(
                lhs.end_element_id == rhs.end_element_id,
                "SegSeg end mismatch"
            );
            ensure!(lhs.is_sure == rhs.is_sure, "SegSeg is_sure mismatch");
        }

        ensure!(
            exp_ctx.bzs.len() == act_ctx.bzs.len(),
            "BZS length mismatch"
        );
        for (lhs, rhs) in exp_ctx.bzs.iter().zip(act_ctx.bzs.iter()) {
            ensure!(
                lhs.begin_element_id == rhs.begin_element_id,
                "BZS begin mismatch"
            );
            ensure!(lhs.end_element_id == rhs.end_element_id, "BZS end mismatch");
            ensure!(lhs.is_sure == rhs.is_sure, "BZS is_sure mismatch");
            ensure!(
                lhs.element_list == rhs.element_list,
                "BZS element_list mismatch"
            );
        }

        ensure!(
            exp_ctx.szs.len() == act_ctx.szs.len(),
            "SZS length mismatch"
        );
        for (lhs, rhs) in exp_ctx.szs.iter().zip(act_ctx.szs.iter()) {
            ensure!(
                lhs.begin_element_id == rhs.begin_element_id,
                "SZS begin mismatch"
            );
            ensure!(lhs.end_element_id == rhs.end_element_id, "SZS end mismatch");
            ensure!(lhs.is_sure == rhs.is_sure, "SZS is_sure mismatch");
            ensure!(
                lhs.element_list == rhs.element_list,
                "SZS element_list mismatch"
            );
        }

        ensure!(
            collect_bsp_entries(&expected.context().bbs_point_list)
                == collect_bsp_entries(&actual.context().bbs_point_list),
            "BBS entries mismatch"
        );
        ensure!(
            collect_bsp_entries(&expected.context().sbs_point_list)
                == collect_bsp_entries(&actual.context().sbs_point_list),
            "SBS entries mismatch"
        );

        ensure!(
            metric_signature(exp_ctx) == metric_signature(act_ctx),
            "Metric models mismatch"
        );

        let exp_snap = capture_snapshot_and_assert(expected);
        let act_snap = capture_snapshot_and_assert(actual);

        ensure!(
            exp_snap.last_sure_seg_start_bi_idx() == act_snap.last_sure_seg_start_bi_idx(),
            "last_sure_seg_start_bi_idx mismatch"
        );
        ensure!(
            exp_snap.last_sure_segseg_start_bi_idx() == act_snap.last_sure_segseg_start_bi_idx(),
            "last_sure_segseg_start_bi_idx mismatch"
        );
        ensure!(
            exp_snap.bbs_last_sure_pos() == act_snap.bbs_last_sure_pos(),
            "BBS last_sure_pos mismatch"
        );
        ensure!(
            exp_snap.sbs_last_sure_pos() == act_snap.sbs_last_sure_pos(),
            "SBS last_sure_pos mismatch"
        );
        ensure!(
            exp_snap.bbs_last_sure_seg_idx() == act_snap.bbs_last_sure_seg_idx(),
            "BBS last_sure_seg_idx mismatch"
        );
        ensure!(
            exp_snap.sbs_last_sure_seg_idx() == act_snap.sbs_last_sure_seg_idx(),
            "SBS last_sure_seg_idx mismatch"
        );

        match (exp_snap.bi_snapshot(), act_snap.bi_snapshot()) {
            (Some(exp_bi), Some(act_bi)) => {
                ensure!(
                    exp_bi.last_end_klc_idx() == act_bi.last_end_klc_idx(),
                    "BiFinder last_end_klc_idx mismatch"
                );
                ensure!(
                    exp_bi.free_klc_lst() == act_bi.free_klc_lst(),
                    "BiFinder free_klc_lst mismatch"
                );
            }
            (None, None) => {}
            _ => ensure!(false, "Bi snapshot presence mismatch"),
        }

        Ok(())
    }

    fn metrics_ready(ctx: &chan_core::AnalysisContext) -> bool {
        if let Some(models) = &ctx.metric_models {
            if models.models.is_empty() {
                return false;
            }
            models.models.iter().all(|model| match model {
                MetricModelEnum::Macd(macd) => macd.len() >= 6,
                MetricModelEnum::Boll(boll) => boll.values().len() >= 3,
                MetricModelEnum::TrendModel(trend) => trend.arr.len() >= 3,
                MetricModelEnum::Rsi(rsi) => rsi.snapshot_tail().len >= 6,
                MetricModelEnum::Kdj(_kdj) => true,
            })
        } else {
            false
        }
    }

    fn metric_signature(ctx: &chan_core::AnalysisContext) -> Option<Vec<String>> {
        ctx.metric_models.as_ref().map(|models| {
            models
                .models
                .iter()
                .map(|model| match model {
                    MetricModelEnum::Macd(macd) => {
                        let tail = macd.snapshot_tail();
                        let (fastperiod, slowperiod, signalperiod) = macd.periods();
                        let summary = macd
                            .last_item()
                            .map(|item| {
                                format!(
                                    "{:.6}:{:.6}:{:.6}:{:.6}",
                                    item.fast_ema, item.slow_ema, item.dif, item.macd
                                )
                            })
                            .unwrap_or_else(|| "none".to_string());
                        format!(
                            "MACD:{}:{}:{}:{}:{}",
                            tail.len, fastperiod, slowperiod, signalperiod, summary
                        )
                    }
                    MetricModelEnum::Boll(boll) => {
                        let values = boll.values();
                        let last = values.last().copied().unwrap_or(0.0);
                        format!("BOLL:{}:{}:{:.6}", boll.window(), values.len(), last)
                    }
                    MetricModelEnum::TrendModel(trend) => {
                        let last = trend.arr.last().copied().unwrap_or(0.0);
                        format!(
                            "Trend:{:?}:{}:{}:{:.6}",
                            trend.trend_type,
                            trend.t,
                            trend.arr.len(),
                            last
                        )
                    }
                    MetricModelEnum::Rsi(rsi) => {
                        let tail = rsi.snapshot_tail();
                        let last_close = rsi.close_arr.last().copied().unwrap_or(0.0);
                        let last_up = rsi.up.last().copied().unwrap_or(0.0);
                        let last_down = rsi.down.last().copied().unwrap_or(0.0);
                        format!(
                            "RSI:{}:{}:{:.6}:{:.6}:{:.6}",
                            rsi.period, tail.len, last_close, last_up, last_down
                        )
                    }
                    MetricModelEnum::Kdj(kdj) => {
                        let pre = &kdj.pre_kdj;
                        format!(
                            "KDJ:{}:{}:{:.6}:{:.6}:{:.6}",
                            kdj.period(),
                            kdj.len(),
                            pre.k,
                            pre.d,
                            pre.j
                        )
                    }
                })
                .collect()
        })
    }

    fn describe_kdj(ctx: &chan_core::AnalysisContext) -> Option<String> {
        let models = ctx.metric_models.as_ref()?;
        for model in &models.models {
            if let MetricModelEnum::Kdj(kdj) = model {
                let points = kdj.points();
                let head = points.first().copied();
                let tail = points.last().copied();
                return Some(format!(
                    "len={len} head={head:?} tail={tail:?} points={points:?} pre=({k:.6},{d:.6},{j:.6})",
                    len = kdj.len(),
                    head = head,
                    tail = tail,
                    points = points,
                    k = kdj.pre_kdj.k,
                    d = kdj.pre_kdj.d,
                    j = kdj.pre_kdj.j
                ));
            }
        }
        None
    }
}
