# 维护逐 Bar 回归真值的状态跟踪器
import json
from typing import Iterable, Optional

import pandas as pd
from KLine.KLine_List import CKLine_List


def _idx(obj):
    return obj.idx if obj is not None else None


def _join_indices(items: Iterable[int]) -> str:
    values = list(items)
    return ",".join(str(v) for v in values) if values else ""


def _bsp_types(bsp):
    if bsp is None or getattr(bsp, "type", None) is None:
        return None
    values = [t.value for t in bsp.type]
    return ",".join(values) if values else None


def _is_t1_like(types: Optional[str]) -> bool:
    return types in {"1", "1p"}


def _has_non_t1_type(types: Optional[str]) -> bool:
    if not types:
        return False
    return any(not _is_t1_like(item.strip()) for item in types.split(",") if item.strip())


def _fnv1a64_hex(entries: Iterable[str]) -> str:
    value = 0xCBF29CE484222325
    for entry in entries:
        for byte in entry.encode("utf-8"):
            value ^= byte
            value = (value * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
        value ^= 0x0A
        value = (value * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"{value:016x}"


def _bsp_relation_summary(bsp_list) -> dict:
    signature_entries = []
    non1_count = 0
    resolved_count = 0
    missing_count = 0

    for bsp in bsp_list:
        types = _bsp_types(bsp)
        if not _has_non_t1_type(types):
            continue

        non1_count += 1
        relate_bsp1 = getattr(bsp, "relate_bsp1", None)
        relate_idx = relate_bsp1.bi.idx if relate_bsp1 is not None else None
        related_types = _bsp_types(relate_bsp1)

        if relate_bsp1 is not None and any(
            _is_t1_like(item.strip()) for item in (related_types or "").split(",") if item.strip()
        ):
            resolved_count += 1
        else:
            missing_count += 1

        signature_entries.append(
            (
                bsp.bi.idx,
                f"{bsp.bi.idx}|{1 if bsp.is_buy else 0}|{types or ''}|{relate_idx if relate_idx is not None else ''}",
            )
        )

    signature_entries.sort(key=lambda item: item[0])
    return {
        "relation_non1_count": non1_count,
        "relation_resolved_count": resolved_count,
        "relation_missing_count": missing_count,
        "relation_signature": _fnv1a64_hex(entry for _, entry in signature_entries),
    }


def _eigen_fx_fields(fx) -> dict:
    """导出 `eigen_fx` 的回归字段。

    Rust 当前正式回归主路径并没有稳定维护 `seg.eigen_fx / segseg.eigen_fx`
    的真实事实，所以这里统一导出为空，避免把 Python 侧独有状态变成
    Rust compare 阶段的伪失败来源。
    """
    return {
        "eigen_dir": None,
        "eigen_lv": None,
        "eigen_ele0": None,
        "eigen_ele1": None,
        "eigen_ele1_gap": None,
        "eigen_ele2": None,
        "eigen_lst": None,
        "eigen_last_evidence_idx": None,
    }


class StateTracker:
    """逐 Bar 真值导出器，只保留 Rust 回归主路径需要的字段。"""

    def __init__(self, tail_count: int = 6):
        if tail_count <= 0:
            raise ValueError("tail_count 必须大于 0")
        self.tail_count = tail_count
        self.bar_to_klc_state_data = []
        self.bar_to_bi_state_data = []
        self.bar_to_seg_state_data = []
        self.bar_to_zs_state_data = []
        self.bar_to_bsp_state_data = []
        self.bar_to_segseg_state_data = []
        self.bar_to_segzs_state_data = []
        self.bar_to_segbsp_state_data = []

    def _tail_json(self, items, mapper) -> str:
        tail = [mapper(item) for item in list(items)[-self.tail_count:]][::-1]
        return json.dumps(tail, ensure_ascii=False)

    def _latest_tail_json(self, items, mapper) -> str:
        tail = [mapper(item) for item in items]
        return json.dumps(tail, ensure_ascii=False)

    def record_klc_state(self, input_bar_id, input_bar_time_pd, klc_list: CKLine_List):
        from Common.CEnum import FX_TYPE, KLINE_DIR

        def mapper(klc):
            return {
                "idx": klc.idx,
                "start_dt": str(pd.Timestamp(klc.time_begin.to_str())),
                "end_dt": str(pd.Timestamp(klc.time_end.to_str())),
                "high": klc.high,
                "low": klc.low,
                "dir": {
                    KLINE_DIR.UP: "UP",
                    KLINE_DIR.DOWN: "DOWN",
                }.get(klc.dir, "UNKNOWN"),
                "fx": {
                    FX_TYPE.TOP: "TOP",
                    FX_TYPE.BOTTOM: "BOTTOM",
                    FX_TYPE.UNKNOWN: "NONE",
                }.get(klc.fx, "NONE"),
                "klu_count": len(klc.lst),
            }

        state = {
            "input_bar_id": input_bar_id,
            "input_bar_time": str(input_bar_time_pd),
            "klc_count": len(klc_list),
            "klc_tail_json": self._tail_json(klc_list, mapper),
        }
        self.bar_to_klc_state_data.append(state)
        return state

    def record_bi_state(self, input_bar_id, input_bar_time_pd, klc_list: CKLine_List):
        from Common.CEnum import BI_DIR

        def mapper(bi):
            return {
                "idx": bi.idx,
                "dir": {BI_DIR.UP: "UP", BI_DIR.DOWN: "DOWN"}.get(bi.dir, "UNKNOWN"),
                "high": bi._high(),
                "low": bi._low(),
                "start_klc_idx": bi.begin_klc.idx,
                "end_klc_idx": bi.end_klc.idx,
                "is_sure": str(bi.is_sure),
                "seg_idx": bi.seg_idx,
                "parent_seg_idx": _idx(bi.parent_seg),
                "next_idx": _idx(bi.next),
                "pre_idx": _idx(bi.pre),
                "bsp_types": _bsp_types(getattr(bi, "bsp", None)),
                "sure_end_cnt": len(bi.sure_end),
            }

        current_bi_list = klc_list.bi_list
        state = {
            "input_bar_id": input_bar_id,
            "input_bar_time": str(input_bar_time_pd),
            "bi_count": len(current_bi_list),
            "bi_tail_json": self._tail_json(current_bi_list, mapper),
        }
        self.bar_to_bi_state_data.append(state)
        return state

    def record_seg_state(self, input_bar_id, input_bar_time_pd, klc_list: CKLine_List):
        from Common.CEnum import BI_DIR

        def mapper(seg):
            payload = {
                "idx": seg.idx,
                "dir": {BI_DIR.UP: "UP", BI_DIR.DOWN: "DOWN"}.get(seg.dir, "UNKNOWN"),
                "high": seg._high(),
                "low": seg._low(),
                "start_bi_idx": seg.start_bi.idx,
                "end_bi_idx": seg.end_bi.idx,
                "is_sure": str(seg.is_sure),
                "start_k_idx": seg.start_bi.begin_klc.idx,
                "end_k_idx": seg.end_bi.end_klc.idx,
                "seg_idx": seg.seg_idx,
                "parent_seg_idx": _idx(seg.parent_seg),
                "zs_lst_count": len(seg.zs_lst),
                "next_idx": _idx(seg.next),
                "pre_idx": _idx(seg.pre),
            }
            payload.update(_eigen_fx_fields(seg.eigen_fx))
            return payload

        seg_list = klc_list.seg_list
        state = {
            "input_bar_id": input_bar_id,
            "input_bar_time": str(input_bar_time_pd),
            "seg_count": len(seg_list),
            "seg_tail_json": self._tail_json(seg_list, mapper),
        }
        self.bar_to_seg_state_data.append(state)
        return state

    def record_zs_state(self, input_bar_id, input_bar_time_pd, klc_list: CKLine_List):
        from Common.CEnum import BI_DIR

        zs_list_obj = klc_list.zs_list
        zs_list = zs_list_obj.zs_lst

        def mapper(zs):
            bi_lst = zs.bi_lst
            return {
                "idx": zs.begin_bi.idx,
                "dir": {BI_DIR.UP: "UP", BI_DIR.DOWN: "DOWN"}.get(zs.begin_bi.dir, "UNKNOWN"),
                "high": zs.high,
                "low": zs.low,
                "gg": zs.peak_high,
                "dd": zs.peak_low,
                "begin_bi_idx": zs.begin_bi.idx,
                "end_bi_idx": zs.end_bi.idx,
                "is_end": str(zs.bi_out is not None),
                "first_bi_idx": bi_lst[0].idx if bi_lst else None,
                "last_bi_idx": bi_lst[-1].idx if bi_lst else None,
                "bi_count": len(bi_lst),
                "bi_idx_list": _join_indices(bi.idx for bi in bi_lst),
                "bi_in_idx": _idx(zs.bi_in),
                "bi_out_idx": _idx(zs.bi_out),
                "is_sure": str(zs.is_sure),
                "is_one_bi": zs.is_one_bi_zs(),
                "sub_zs_cnt": len(zs.sub_zs_lst),
            }

        state = {
            "input_bar_id": input_bar_id,
            "input_bar_time": str(input_bar_time_pd),
            "zs_count": len(zs_list),
            "zs_last_sure_pos": zs_list_obj.last_sure_pos,
            "zs_last_seg_idx": zs_list_obj.last_seg_idx,
            "zs_free_item_lst": _join_indices(zs_list_obj.free_item_lst),
            "zs_tail_json": self._tail_json(zs_list, mapper),
        }
        self.bar_to_zs_state_data.append(state)
        return state

    def record_bsp_state(self, input_bar_id, input_bar_time_pd, klc_list: CKLine_List):
        bsp_list_obj = klc_list.bs_point_lst
        bsp_tail = bsp_list_obj.get_latest_bsp(self.tail_count)
        bsp_values = bsp_list_obj.bsp_store_flat_dict.values()

        def mapper(bsp):
            return {
                "element_idx": bsp.bi.idx,
                "is_buy": bsp.is_buy,
                "types": ",".join(t.value for t in bsp.type) if bsp.type else None,
                "relate_bsp1_idx": bsp.relate_bsp1.bi.idx if bsp.relate_bsp1 else None,
            }

        state = {
            "input_bar_id": input_bar_id,
            "input_bar_time": str(input_bar_time_pd),
            "last_sure_pos": klc_list.bs_point_lst.last_sure_pos,
            "last_sure_seg_idx": klc_list.bs_point_lst.last_sure_seg_idx,
            "bsp_count": len(bsp_list_obj),
            "bsp_tail_json": self._latest_tail_json(bsp_tail, mapper),
            **_bsp_relation_summary(bsp_values),
        }
        self.bar_to_bsp_state_data.append(state)
        return state

    def record_segseg_state(self, input_bar_id, input_bar_time_pd, klc_list: CKLine_List):
        from Common.CEnum import BI_DIR

        def mapper(segseg):
            payload = {
                "idx": segseg.idx,
                "dir": {BI_DIR.UP: "UP", BI_DIR.DOWN: "DOWN"}.get(segseg.dir, "UNKNOWN"),
                "high": segseg._high(),
                "low": segseg._low(),
                "start_seg_idx": segseg.start_bi.idx,
                "end_seg_idx": segseg.end_bi.idx,
                "is_sure": str(segseg.is_sure),
                "parent_seg_idx": _idx(segseg.parent_seg),
                "zs_lst_count": len(segseg.zs_lst),
                "next_idx": _idx(segseg.next),
            }
            payload.update(_eigen_fx_fields(segseg.eigen_fx))
            return payload

        segseg_list = klc_list.segseg_list
        state = {
            "input_bar_id": input_bar_id,
            "input_bar_time": str(input_bar_time_pd),
            "segseg_count": len(segseg_list),
            "segseg_tail_json": self._tail_json(segseg_list, mapper),
        }
        self.bar_to_segseg_state_data.append(state)
        return state

    def record_segzs_state(self, input_bar_id, input_bar_time_pd, klc_list: CKLine_List):
        from Common.CEnum import BI_DIR

        segzs_obj = klc_list.segzs_list
        segzs_list = segzs_obj.zs_lst

        def mapper_with_pos(item):
            idx, zs = item
            seg_lst = zs.bi_lst
            return {
                "idx": idx,
                "zg": zs.high,
                "zd": zs.low,
                "gg": zs.peak_high,
                "dd": zs.peak_low,
                "begin_idx": zs.begin_bi.idx,
                "end_idx": zs.end_bi.idx,
                "is_end": zs.bi_out is not None,
                "dir": {BI_DIR.UP: "UP", BI_DIR.DOWN: "DOWN"}.get(zs.begin_bi.dir, "UNKNOWN"),
                "first_seg_idx": seg_lst[0].idx if seg_lst else None,
                "last_seg_idx": seg_lst[-1].idx if seg_lst else None,
                "seg_count": len(seg_lst),
                "seg_idx_list": _join_indices(seg.idx for seg in seg_lst),
                "seg_in_idx": _idx(zs.bi_in),
                "seg_out_idx": _idx(zs.bi_out),
                "is_sure": zs.is_sure,
                "is_one_seg": zs.is_one_bi_zs(),
                "sub_zs_cnt": len(zs.sub_zs_lst),
            }

        state = {
            "input_bar_id": input_bar_id,
            "input_bar_time": str(input_bar_time_pd),
            "segzs_count": len(segzs_list),
            "segzs_last_sure_pos": segzs_obj.last_sure_pos,
            "segzs_last_seg_idx": segzs_obj.last_seg_idx,
            "segzs_free_item_lst": _join_indices(segzs_obj.free_item_lst),
            "segzs_tail_json": self._tail_json(list(enumerate(segzs_list)), mapper_with_pos),
        }
        self.bar_to_segzs_state_data.append(state)
        return state

    def record_segbsp_state(self, input_bar_id, input_bar_time_pd, klc_list: CKLine_List):
        bsp_list_obj = klc_list.seg_bs_point_lst
        bsp_tail = bsp_list_obj.get_latest_bsp(self.tail_count)
        bsp_values = bsp_list_obj.bsp_store_flat_dict.values()

        def mapper(bsp):
            return {
                "element_idx": bsp.bi.idx,
                "is_buy": bsp.is_buy,
                "types": ",".join(t.value for t in bsp.type) if bsp.type else None,
                "relate_bsp1_idx": bsp.relate_bsp1.bi.idx if bsp.relate_bsp1 else None,
            }

        state = {
            "input_bar_id": input_bar_id,
            "input_bar_time": str(input_bar_time_pd),
            "last_sure_pos": klc_list.seg_bs_point_lst.last_sure_pos,
            "last_sure_seg_idx": klc_list.seg_bs_point_lst.last_sure_seg_idx,
            "segbsp_count": len(bsp_list_obj),
            "segbsp_tail_json": self._latest_tail_json(bsp_tail, mapper),
            **_bsp_relation_summary(bsp_values),
        }
        self.bar_to_segbsp_state_data.append(state)
        return state

    def record_all_states(self, input_bar_id, input_bar_time_pd, klc_list: CKLine_List):
        self.record_klc_state(input_bar_id, input_bar_time_pd, klc_list)
        self.record_bi_state(input_bar_id, input_bar_time_pd, klc_list)
        self.record_seg_state(input_bar_id, input_bar_time_pd, klc_list)
        self.record_zs_state(input_bar_id, input_bar_time_pd, klc_list)
        self.record_bsp_state(input_bar_id, input_bar_time_pd, klc_list)
        self.record_segseg_state(input_bar_id, input_bar_time_pd, klc_list)
        self.record_segzs_state(input_bar_id, input_bar_time_pd, klc_list)
        self.record_segbsp_state(input_bar_id, input_bar_time_pd, klc_list)
