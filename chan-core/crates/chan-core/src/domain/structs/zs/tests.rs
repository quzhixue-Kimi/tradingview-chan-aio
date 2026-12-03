// 中枢单元测试：聚焦复制、合并和扩展的正式语义。
use super::CZS;
use crate::{CBi, common::Direction, config::ZSCombineMode};
use std::marker::PhantomData;

/// `make_copy` 应保留核心字段与子中枢，但不复制 element_list。
#[test]
fn make_copy_preserves_core_fields_and_clears_element_list() {
    let child = CZS::<CBi> {
        is_sure: false,
        sub_zs_lst: Vec::new(),
        begin_klu_id: 1,
        begin_element_id: 2,
        low: 10.0,
        high: 12.0,
        mid: 11.0,
        end_klu_id: 3,
        end_element_id: 4,
        peak_high: 13.0,
        peak_low: 9.0,
        bi_in_id: Some(5),
        bi_out_id: Some(6),
        dir: Direction::Down,
        element_list: vec![2, 3, 4],
        _phantom: PhantomData,
    };
    let source = CZS::<CBi> {
        is_sure: true,
        sub_zs_lst: vec![child],
        begin_klu_id: 10,
        begin_element_id: 11,
        low: 20.0,
        high: 28.0,
        mid: 24.0,
        end_klu_id: 12,
        end_element_id: 13,
        peak_high: 30.0,
        peak_low: 19.0,
        bi_in_id: Some(14),
        bi_out_id: Some(15),
        dir: Direction::Up,
        element_list: vec![11, 12, 13],
        _phantom: PhantomData,
    };

    let copied = source.make_copy();

    assert_eq!(copied.is_sure, source.is_sure);
    assert_eq!(copied.begin_klu_id, source.begin_klu_id);
    assert_eq!(copied.begin_element_id, source.begin_element_id);
    assert_eq!(copied.end_klu_id, source.end_klu_id);
    assert_eq!(copied.end_element_id, source.end_element_id);
    assert_eq!(copied.low, source.low);
    assert_eq!(copied.high, source.high);
    assert_eq!(copied.mid, source.mid);
    assert_eq!(copied.peak_low, source.peak_low);
    assert_eq!(copied.peak_high, source.peak_high);
    assert_eq!(copied.bi_in_id, source.bi_in_id);
    assert_eq!(copied.bi_out_id, source.bi_out_id);
    assert_eq!(copied.dir, source.dir);
    assert_eq!(copied.sub_zs_lst.len(), 1, "纯复制应保留已有子中枢");
    assert!(
        copied.element_list.is_empty(),
        "make_copy 不应复制内部元素列表"
    );
}

/// `combine_with_same_seg_index` 应在纯输入允许时直接完成合并。
#[test]
fn combine_with_same_seg_index_merges_without_context_lookup() {
    let mut lhs = CZS::<CBi> {
        is_sure: true,
        sub_zs_lst: Vec::new(),
        begin_klu_id: 1,
        begin_element_id: 2,
        low: 10.0,
        high: 20.0,
        mid: 15.0,
        end_klu_id: 3,
        end_element_id: 4,
        peak_high: 21.0,
        peak_low: 9.0,
        bi_in_id: Some(5),
        bi_out_id: Some(6),
        dir: Direction::Up,
        element_list: vec![2, 3, 4],
        _phantom: PhantomData,
    };
    let rhs = CZS::<CBi> {
        is_sure: false,
        sub_zs_lst: Vec::new(),
        begin_klu_id: 7,
        begin_element_id: 8,
        low: 12.0,
        high: 22.0,
        mid: 17.0,
        end_klu_id: 9,
        end_element_id: 10,
        peak_high: 24.0,
        peak_low: 8.0,
        bi_in_id: Some(11),
        bi_out_id: Some(12),
        dir: Direction::Down,
        element_list: vec![8, 9, 10],
        _phantom: PhantomData,
    };

    let combined = lhs.combine_with_same_seg_index(&rhs, true, ZSCombineMode::ZS);

    assert!(combined, "合并结果必须为 true");
    assert_eq!(lhs.low, 10.0);
    assert_eq!(lhs.high, 22.0);
    assert_eq!(lhs.peak_low, 8.0);
    assert_eq!(lhs.peak_high, 24.0);
    assert_eq!(lhs.end_klu_id, rhs.end_klu_id);
    assert_eq!(lhs.end_element_id, rhs.end_element_id);
    assert_eq!(lhs.bi_out_id, rhs.bi_out_id);
    assert_eq!(lhs.sub_zs_lst.len(), 2, "合并后应保存原中枢与并入中枢副本");
}

/// `should_combine_with_same_seg_index` 应只做纯判断，不修改当前中枢。
#[test]
fn should_combine_with_same_seg_index_stays_pure_on_reject() {
    let lhs = CZS::<CBi> {
        is_sure: true,
        sub_zs_lst: Vec::new(),
        begin_klu_id: 1,
        begin_element_id: 2,
        low: 10.0,
        high: 20.0,
        mid: 15.0,
        end_klu_id: 3,
        end_element_id: 4,
        peak_high: 21.0,
        peak_low: 9.0,
        bi_in_id: Some(5),
        bi_out_id: Some(6),
        dir: Direction::Up,
        element_list: vec![2, 3, 4],
        _phantom: PhantomData,
    };
    let rhs = CZS::<CBi> {
        is_sure: false,
        sub_zs_lst: Vec::new(),
        begin_klu_id: 7,
        begin_element_id: 8,
        low: 12.0,
        high: 22.0,
        mid: 17.0,
        end_klu_id: 9,
        end_element_id: 10,
        peak_high: 24.0,
        peak_low: 8.0,
        bi_in_id: Some(11),
        bi_out_id: Some(12),
        dir: Direction::Down,
        element_list: vec![8, 9, 10],
        _phantom: PhantomData,
    };
    let baseline = lhs.make_copy();

    let should_combine = lhs.should_combine_with_same_seg_index(&rhs, false, ZSCombineMode::ZS);

    assert!(!should_combine, "跨段时纯判断必须返回 false");
    assert_eq!(lhs.low, baseline.low);
    assert_eq!(lhs.high, baseline.high);
    assert_eq!(lhs.end_element_id, baseline.end_element_id);
    assert_eq!(lhs.bi_out_id, baseline.bi_out_id);
    assert_eq!(lhs.sub_zs_lst.len(), baseline.sub_zs_lst.len());
}

/// `try_add_to_end_with_data` 在区间不重叠时必须拒绝扩展且保持纯净。
#[test]
fn try_add_to_end_with_data_rejects_without_overlap() {
    let mut zs = CZS::<CBi> {
        is_sure: true,
        sub_zs_lst: Vec::new(),
        begin_klu_id: 1,
        begin_element_id: 2,
        low: 10.0,
        high: 20.0,
        mid: 15.0,
        end_klu_id: 3,
        end_element_id: 4,
        peak_high: 21.0,
        peak_low: 9.0,
        bi_in_id: Some(5),
        bi_out_id: Some(6),
        dir: Direction::Up,
        element_list: vec![2, 3, 4],
        _phantom: PhantomData,
    };
    let baseline = zs.make_copy();

    let added = zs.try_add_to_end_with_data(21.0, 25.0, 8, 9, None, None);

    assert!(!added, "区间不重叠时必须拒绝扩展");
    assert_eq!(zs.low, baseline.low);
    assert_eq!(zs.high, baseline.high);
    assert_eq!(zs.mid, baseline.mid);
    assert_eq!(zs.end_klu_id, baseline.end_klu_id);
    assert_eq!(zs.end_element_id, baseline.end_element_id);
    assert_eq!(zs.peak_low, baseline.peak_low);
    assert_eq!(zs.peak_high, baseline.peak_high);
}

/// 单笔中枢扩展时，必须同步更新区间、中点、峰值和结束信息。
#[test]
fn try_add_to_end_with_data_updates_one_bi_zs_projection() {
    let mut zs = CZS::<CBi> {
        is_sure: true,
        sub_zs_lst: Vec::new(),
        begin_klu_id: 1,
        begin_element_id: 2,
        low: 10.0,
        high: 14.0,
        mid: 12.0,
        end_klu_id: 1,
        end_element_id: 2,
        peak_high: 14.0,
        peak_low: 10.0,
        bi_in_id: Some(5),
        bi_out_id: Some(6),
        dir: Direction::Up,
        element_list: vec![2],
        _phantom: PhantomData,
    };

    let added = zs.try_add_to_end_with_data(11.0, 13.0, 8, 9, Some(10.0), Some(14.0));

    assert!(added, "单笔中枢重叠时必须允许扩展");
    assert_eq!(zs.low, 11.0);
    assert_eq!(zs.high, 13.0);
    assert_eq!(zs.mid, 12.0);
    assert_eq!(zs.end_klu_id, 8);
    assert_eq!(zs.end_element_id, 9);
    assert_eq!(zs.peak_low, 10.0);
    assert_eq!(zs.peak_high, 14.0);
}
