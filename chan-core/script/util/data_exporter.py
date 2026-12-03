# 导出数据文件到指定格式的工具
import pandas as pd
import os
import logging
from tqdm import tqdm
from typing import Dict, List, Optional
from KLine.KLine_List import CKLine_List
# 延迟导入
# from Common.CEnum import BI_DIR, FX_TYPE, KLINE_DIR, BSP_TYPE

logger: logging.Logger = logging.getLogger("pychan_trace")

# 回归基线空数据时也必须产出带表头的空 CSV。
# 这样 Rust 侧在启用比较项后可以把“文件缺失”与“结果为空”严格区分开。
EMPTY_CSV_COLUMNS: Dict[str, List[str]] = {
    "python_klc_1m.csv": [
        "idx", "start_dt", "end_dt", "high", "low", "dir", "fx", "klu_count"
    ],
    "python_bi_1m.csv": [
        "idx", "start_klc_idx", "end_klc_idx", "high", "low", "dir", "is_sure",
        "seg_idx", "parent_seg_idx", "next_idx", "pre_idx", "bsp_types", "sure_end_cnt"
    ],
    "python_seg_1m.csv": [
        "seg_idx", "start_bi_idx", "end_bi_idx", "direction", "high", "low", "is_sure",
        "reason", "zs_lst_count", "seg_seg_idx", "parent_seg_idx", "next_idx", "pre_idx",
        "eigen_dir", "eigen_lv", "eigen_ele0", "eigen_ele1", "eigen_ele1_gap",
        "eigen_ele2", "eigen_lst", "eigen_last_evidence_idx"
    ],
    "python_zs_1m.csv": [
        "begin_bi_idx", "end_bi_idx", "zg", "zd", "gg", "dd", "bi_in_idx", "bi_out_idx",
        "bi_count", "bi_idx_list", "is_sure", "is_one_bi_zs", "sub_zs_cnt"
    ],
    "python_bsp_1m.csv": [
        "is_buy", "bi_idx", "types", "klu_idx", "relate_bsp1_idx", "is_segbsp", "features"
    ],
    "python_segseg_1m.csv": [
        "seg_idx", "start_bi_idx", "end_bi_idx", "direction", "high", "low", "is_sure",
        "reason", "zs_lst_count", "seg_seg_idx", "parent_seg_idx", "next_idx",
        "eigen_dir", "eigen_lv", "eigen_ele0", "eigen_ele1", "eigen_ele1_gap",
        "eigen_ele2", "eigen_lst", "eigen_last_evidence_idx"
    ],
    "python_segzs_1m.csv": [
        "begin_bi_idx", "end_bi_idx", "zg", "zd", "gg", "dd", "bi_in_idx", "bi_out_idx",
        "bi_count", "bi_idx_list", "is_sure", "is_one_bi_zs", "sub_zs_cnt"
    ],
    "python_segbsp_1m.csv": [
        "is_buy", "bi_idx", "types", "klu_idx", "relate_bsp1_idx", "is_segbsp", "features"
    ],
    "python_bar_to_klc_state_1m.csv": [
        "input_bar_id", "input_bar_time", "klc_count", "klc_tail_json"
    ],
    "python_bar_to_bi_state_1m.csv": [
        "input_bar_id", "input_bar_time", "bi_count", "bi_tail_json"
    ],
    "python_bar_to_seg_state_1m.csv": [
        "input_bar_id", "input_bar_time", "seg_count", "seg_tail_json"
    ],
    "python_bar_to_zs_state_1m.csv": [
        "input_bar_id", "input_bar_time", "zs_count", "zs_last_sure_pos",
        "zs_last_seg_idx", "zs_free_item_lst", "zs_tail_json"
    ],
    "python_bar_to_bsp_state_1m.csv": [
        "input_bar_id", "input_bar_time", "last_sure_pos", "last_sure_seg_idx",
        "bsp_count", "bsp_tail_json", "relation_non1_count",
        "relation_resolved_count", "relation_missing_count", "relation_signature"
    ],
    "python_bar_to_segseg_state_1m.csv": [
        "input_bar_id", "input_bar_time", "segseg_count", "segseg_tail_json"
    ],
    "python_bar_to_segzs_state_1m.csv": [
        "input_bar_id", "input_bar_time", "segzs_count", "segzs_last_sure_pos",
        "segzs_last_seg_idx", "segzs_free_item_lst", "segzs_tail_json"
    ],
    "python_bar_to_segbsp_state_1m.csv": [
        "input_bar_id", "input_bar_time", "last_sure_pos", "last_sure_seg_idx",
        "segbsp_count", "segbsp_tail_json", "relation_non1_count",
        "relation_resolved_count", "relation_missing_count", "relation_signature"
    ],
    "python_bar_to_metric_state_1m.csv": [
        "input_bar_id", "input_bar_time", "metric_models_len", "macd_len", "boll_len",
        "rsi_len", "kdj_len", "trend_len"
    ],
}


def build_empty_dataframe_for_csv(csv_path: str) -> Optional[pd.DataFrame]:
    """按回归文件名返回带表头的空 DataFrame。"""
    basename = os.path.basename(csv_path)
    cols = EMPTY_CSV_COLUMNS.get(basename)
    if cols is None:
        return None
    return pd.DataFrame(columns=cols)

# 处理单个K线组合项目，返回格式化后的字典
def process_klc_item(klc) -> Dict[str, object]:
    """处理单个K线组合项目，返回格式化后的字典"""
    from Common.CEnum import FX_TYPE, KLINE_DIR
    
    fx_str: Optional[str] = {
        FX_TYPE.TOP: "TOP", 
        FX_TYPE.BOTTOM: "BOTTOM", 
        FX_TYPE.UNKNOWN: "NONE"
    }.get(klc.fx)
    
    dir_str: Optional[str] = {
        KLINE_DIR.UP: "UP", 
        KLINE_DIR.DOWN: "DOWN"
    }.get(klc.dir)
    
    # 转换时间为pandas时间戳
    start_dt: pd.Timestamp = pd.Timestamp(klc.time_begin.to_str())
    end_dt: pd.Timestamp = pd.Timestamp(klc.time_end.to_str())
    
    return {
        'idx': klc.idx,
        'start_dt': start_dt,
        'end_dt': end_dt,
        'high': klc.high,
        'low': klc.low,
        'dir': dir_str,
        'fx': fx_str,
        'klu_count': len(klc.lst)
    }

# 处理单个笔项目，返回格式化后的字典
def process_bi_item(bi) -> Dict[str, object]:
    """处理单个笔项目，返回格式化后的字典"""
    from Common.CEnum import BI_DIR
    
    dir_str: str = {
        BI_DIR.UP: "UP", 
        BI_DIR.DOWN: "DOWN"
    }.get(bi.dir, "UNKNOWN")
    
    # 获取起始和结束K线组合索引
    start_klc_idx: int = bi.begin_klc.idx
    end_klc_idx: int = bi.end_klc.idx
    
    return {
        'idx': bi.idx,
        'start_klc_idx': start_klc_idx,
        'end_klc_idx': end_klc_idx,
        'high': bi._high(),
        'low': bi._low(),
        'dir': dir_str,
        'is_sure': str(bi.is_sure),
        'seg_idx': str(bi.seg_idx if bi.seg_idx is not None else ""),
        'parent_seg_idx': str(bi.parent_seg.idx if bi.parent_seg is not None else ""),
        'next_idx': bi.next.idx if bi.next is not None else None,
        'pre_idx': bi.pre.idx if bi.pre is not None else None,
        'bsp_types': ",".join([t.value for t in bi.bsp.type]) if getattr(bi, "bsp", None) and bi.bsp.type else "",
        'sure_end_cnt': len(bi.sure_end),
    }

# 处理单个线段项目，返回格式化后的字典
def process_seg_item(seg):
    """处理单个线段项目，返回格式化后的字典"""
    from Common.CEnum import BI_DIR
    
    dir_str = {
        BI_DIR.UP: "UP", 
        BI_DIR.DOWN: "DOWN"
    }.get(seg.dir)
    
    # 获取起始和结束笔索引
    start_bi_idx = seg.start_bi.idx
    end_bi_idx = seg.end_bi.idx
    eigen_fx = seg.eigen_fx
    def _ele_idx(ele):
        return [bi.idx for bi in ele.lst] if ele is not None else None
    eigen_dir = None
    eigen_lv = None
    eigen_ele0 = eigen_ele1 = eigen_ele2 = None
    eigen_ele1_gap = None
    eigen_lst = None
    eigen_last_evidence = None
    if eigen_fx is not None:
        eigen_dir = eigen_fx.dir.name if hasattr(eigen_fx.dir, "name") else str(eigen_fx.dir)
        eigen_lv = eigen_fx.lv.name if hasattr(eigen_fx.lv, "name") else str(eigen_fx.lv)
        eigen_ele0 = _ele_idx(eigen_fx.ele[0])
        eigen_ele1 = _ele_idx(eigen_fx.ele[1])
        eigen_ele2 = _ele_idx(eigen_fx.ele[2])
        if eigen_fx.ele[1] is not None and hasattr(eigen_fx.ele[1], "gap"):
            eigen_ele1_gap = eigen_fx.ele[1].gap
        eigen_lst = [bi.idx for bi in eigen_fx.lst]
        eigen_last_evidence = eigen_fx.last_evidence_bi.idx if getattr(eigen_fx, "last_evidence_bi", None) else None

    return {
        'seg_idx': seg.idx,
        'start_bi_idx': start_bi_idx,
        'end_bi_idx': end_bi_idx,
        'direction': dir_str,
        'high': seg._high(),
        'low': seg._low(),
        'is_sure': str(seg.is_sure),
        'reason': seg.reason,
        'zs_lst_count': len(seg.zs_lst),
        'seg_seg_idx': str(seg.seg_idx if seg.seg_idx is not None else ""),
        'parent_seg_idx': str(seg.parent_seg.idx if seg.parent_seg is not None else ""),
        'next_idx': seg.next.idx if seg.next is not None else None,
        'pre_idx': seg.pre.idx if seg.pre is not None else None,
        'eigen_dir': eigen_dir,
        'eigen_lv': eigen_lv,
        'eigen_ele0': eigen_ele0,
        'eigen_ele1': eigen_ele1,
        'eigen_ele1_gap': eigen_ele1_gap,
        'eigen_ele2': eigen_ele2,
        'eigen_lst': eigen_lst,
        'eigen_last_evidence_idx': eigen_last_evidence,
    }

# 处理单个中枢项目，返回格式化后的字典
def process_zs_item(zs):
    """处理单个中枢项目，返回格式化后的字典"""
    # 获取begin_idx和end_idx
    begin_idx = zs.begin_bi.idx
    end_idx = zs.end_bi.idx
    bi_lst = zs.bi_lst
    bi_idx_list = [bi.idx for bi in bi_lst]
    return {
        'begin_bi_idx': begin_idx,
        'end_bi_idx': end_idx,
        'zg': zs.high,
        'zd': zs.low,
        'gg': zs.peak_high,
        'dd': zs.peak_low,
        'bi_in_idx': str(zs.bi_in.idx if zs.bi_in is not None else ""),
        'bi_out_idx': str(zs.bi_out.idx if zs.bi_out is not None else ""),
        'bi_count': len(bi_lst),
        'bi_idx_list': bi_idx_list,
        'is_sure': zs.is_sure,
        'is_one_bi_zs': zs.is_one_bi_zs(),
        'sub_zs_cnt': len(zs.sub_zs_lst),
    }

# 处理单个买卖点项目，返回格式化后的字典
def process_bsp_item(bsp):
    """处理单个买卖点项目，返回格式化后的字典"""
    features_dict = {k: v for k, v in bsp.features.items()} if getattr(bsp, "features", None) else {}
    return {
        'is_buy': bsp.is_buy,
        'bi_idx': bsp.bi.idx,
        'types': bsp.type2str(),
        'klu_idx': bsp.klu.idx,
        'relate_bsp1_idx': str(bsp.relate_bsp1.bi.idx if bsp.relate_bsp1 is not None else ""),
        'is_segbsp': getattr(bsp, "is_segbsp", False),
        'features': features_dict,
    }

# -------------------------我是优雅的分割线-----------------------------------
# 保存DataFrame到csv文件
def save_dataframe(data_list, csv_path, description):
    """
    保存DataFrame到csv文件
    
    Args:
        data_list: 数据列表
        csv_path: CSV输出路径
        description: 数据描述
    """
    if not data_list:
        df_output = build_empty_dataframe_for_csv(csv_path)
        if df_output is None:
            logger.warning(f"警告：{description} 数据为空，且未配置空文件表头，不保存文件。")
            return
        output_dir = os.path.dirname(csv_path)
        if output_dir and not os.path.exists(output_dir):
            os.makedirs(output_dir)
        df_output.to_csv(csv_path, index=False)
        logger.warning(f"警告：{description} 数据为空，已写入带表头空文件以保持回归契约。")
        return
        
    logger.info(f"正在将 {description} 保存到 {csv_path}...")
    df_output = pd.DataFrame(data_list)
    output_dir = os.path.dirname(csv_path)
    if output_dir and not os.path.exists(output_dir):
        os.makedirs(output_dir)
    df_output.to_csv(csv_path, index=False)
    logger.info(f"{description} 保存成功！")

# 导出K线组合结果
def export_klc_results(klc_list:CKLine_List, output_csv):
    """
    导出K线组合结果
    
    Args:
        klc_list: K线组合列表
        output_csv: 输出的CSV文件路径
    """
    logger.info("提取最终 KLC 结果...")
    final_klc_results = []
    
    for klc in tqdm(klc_list, desc="Extracting Final KLC data"):
        final_klc_results.append(process_klc_item(klc))
    
    save_dataframe(final_klc_results, output_csv, "最终 KLC 结果")
    return final_klc_results

# 导出笔结果
def export_bi_results(klc_list:CKLine_List, output_csv):
    """
    导出笔结果
    
    Args:
        klc_list: K线组合列表
        output_csv: 输出的CSV文件路径
    """
    logger.info("提取最终 Bi 结果...")
    final_bi_results = []
    
    for bi in tqdm(klc_list.bi_list, desc="Extracting Final Bi data"):
        final_bi_results.append(process_bi_item(bi))
    
    save_dataframe(final_bi_results, output_csv, "最终 Bi 结果")
    return final_bi_results

# 导出线段结果
def export_seg_results(klc_list:CKLine_List, output_csv):
    """
    导出线段结果
    
    Args:
        klc_list: K线组合列表
        output_csv: 输出的CSV文件路径
    """
    logger.info("提取最终线段结果...")
    final_seg_results = []
    
    for seg in tqdm(klc_list.seg_list, desc="Extracting Final Segment data"):
        final_seg_results.append(process_seg_item(seg))
    
    save_dataframe(final_seg_results, output_csv, "最终线段结果")
    return final_seg_results

# 导出中枢结果
def export_zs_results(klc_list:CKLine_List, output_csv):
    """
    导出中枢结果
    
    Args:
        klc_list: K线组合列表
        output_csv: 输出的CSV文件路径
    """
    logger.info("提取最终中枢结果...")
    final_zs_results = []
    
    for zs in tqdm(klc_list.zs_list.zs_lst, desc="Extracting Final ZS data"):
        final_zs_results.append(process_zs_item(zs))
    
    save_dataframe(final_zs_results, output_csv, "最终中枢结果")
    return final_zs_results

# 导出买卖点结果
def export_bsp_results(klc_list:CKLine_List, output_csv):
    """
    导出买卖点结果
    
    Args:
        klc_list: K线组合列表
        output_csv: 输出的CSV文件路径
    """
    logger.info("提取最终买卖点结果...")
    final_bsp_results = []
    
    for bsp in tqdm(klc_list.bs_point_lst.getSortedBspList(), desc="Extracting Final BSP data"):
        final_bsp_results.append(process_bsp_item(bsp))
    
    save_dataframe(final_bsp_results, output_csv, "最终买卖点结果")
    return final_bsp_results

# 导出线段的线段结果
def export_segseg_results(klc_list:CKLine_List, output_csv):
    """
    导出线段的线段结果
    
    Args:
        klc_list: K线组合列表
        output_csv: 输出的CSV文件路径
    """
    logger.info("提取最终线段的线段结果...")
    final_segseg_results = []
    
    for seg in tqdm(klc_list.segseg_list, desc="Extracting Final Segment data"):
        item = process_seg_item(seg)
        # 线段的线段没有 pre 指针，移除该字段以与 Python 实际对象对齐
        item.pop('pre_idx', None)
        final_segseg_results.append(item)
    
    save_dataframe(final_segseg_results, output_csv, "最终线段的线段结果")
    return final_segseg_results

# 导出线段的中枢结果
def export_segzs_results(klc_list:CKLine_List, output_csv):
    """
    导出线段的中枢结果
    
    Args:
        klc_list: K线组合列表
        output_csv: 输出的CSV文件路径
    """
    logger.info("提取最终线段的中枢结果...")
    final_segzs_results = []
    
    for zs in tqdm(klc_list.segzs_list.zs_lst, desc="Extracting Final ZS data"):
        final_segzs_results.append(process_zs_item(zs))
    
    save_dataframe(final_segzs_results, output_csv, "最终线段的中枢结果")
    return final_segzs_results

# 导出线段的买卖点结果
def export_segbsp_results(klc_list:CKLine_List, output_csv):
    """
    导出线段的买卖点结果
    
    Args:
        klc_list: K线组合列表
        output_csv: 输出的CSV文件路径
    """
    logger.info("提取最终线段的买卖点结果...")
    final_segbsp_results = []
    
    for bsp in tqdm(klc_list.seg_bs_point_lst.getSortedBspList(), desc="Extracting Final BSP data"):
        final_segbsp_results.append(process_bsp_item(bsp))
    
    save_dataframe(final_segbsp_results, output_csv, "最终线段的买卖点结果")
    return final_segbsp_results

# 导出所有结果数据
def export_all_results(klc_list:CKLine_List, output_paths):
    """
    导出所有结果数据
    
    Args:
        klc_list: K线组合列表
        output_paths: 输出路径字典
    """
    # 导出K线组合结果
    export_klc_results(klc_list, output_paths['OUTPUT_KLC_CSV'])
    
    # 导出笔结果
    export_bi_results(klc_list, output_paths['OUTPUT_BI_CSV'])
    
    # 导出线段结果
    export_seg_results(klc_list, output_paths['OUTPUT_SEG_CSV'])
    
    # 导出中枢结果
    export_zs_results(klc_list, output_paths['OUTPUT_ZS_CSV'])
    
    # 导出买卖点结果
    export_bsp_results(klc_list, output_paths['OUTPUT_BSP_CSV'])
    
    # 导出线段的线段结果
    export_segseg_results(klc_list, output_paths['OUTPUT_SEGSEG_CSV'])
    
    # 导出线段的中枢结果
    export_segzs_results(klc_list, output_paths['OUTPUT_SEGZS_CSV'])
    
    # 导出线段的买卖点结果
    export_segbsp_results(klc_list, output_paths['OUTPUT_SEGBSP_CSV'])

# 导出状态数据
def export_state_data(state_tracker, output_paths):
    """
    导出状态数据
    
    Args:
        state_tracker: StateTracker对象
        output_paths: 包含所有输出路径的字典
    """
    # 导出K线组合状态
    save_dataframe(
        state_tracker.bar_to_klc_state_data, 
        output_paths['BAR_TO_KLC_STATE_CSV'], 
        "逐 Bar KLC 状态"
    )
    
    # 导出笔状态
    save_dataframe(
        state_tracker.bar_to_bi_state_data, 
        output_paths['BAR_TO_BI_STATE_CSV'], 
        "逐 Bar Bi 状态"
    )
    
    # 导出线段状态
    save_dataframe(
        state_tracker.bar_to_seg_state_data, 
        output_paths['BAR_TO_SEG_STATE_CSV'], 
        "逐 Bar 线段状态"
    )
    
    # 导出中枢状态
    save_dataframe(
        state_tracker.bar_to_zs_state_data, 
        output_paths['BAR_TO_ZS_STATE_CSV'], 
        "逐 Bar 中枢状态"
    )
    
    # 导出买卖点状态
    save_dataframe(
        state_tracker.bar_to_bsp_state_data, 
        output_paths['BAR_TO_BSP_STATE_CSV'], 
        "逐 Bar 买卖点状态"
    )
    
    # 导出线段的线段状态
    save_dataframe(
        state_tracker.bar_to_segseg_state_data, 
        output_paths['BAR_TO_SEGSEG_STATE_CSV'], 
        "逐 Bar 线段的线段状态"
    )
    
    # 导出线段的中枢状态
    save_dataframe(
        state_tracker.bar_to_segzs_state_data, 
        output_paths['BAR_TO_SEGZS_STATE_CSV'], 
        "逐 Bar 线段的中枢状态"
    )
    
    # 导出线段的买卖点状态
    save_dataframe(
        state_tracker.bar_to_segbsp_state_data, 
        output_paths['BAR_TO_SEGBSP_STATE_CSV'], 
        "逐 Bar 线段的买卖点状态"
    )

# 打印统计信息
def print_statistics(klc_list):
    """
    打印统计信息
    """
    if klc_list is None:
        print("KLC列表为空，无法打印统计信息")
        return
    
    print("\n-------- 统计信息 --------")
    print(f"K线组合数量: {len(klc_list)}")
    print(f"笔数量: {len(klc_list.bi_list)}")
    
    # 笔级别统计
    print(f"笔段数量: {len(klc_list.seg_list)}")
    print(f"中枢数量: {len(klc_list.zs_list.zs_lst)}")
    print(f"买卖点数量: {len(klc_list.bs_point_lst.getSortedBspList())}")
    
    # 买卖点类型统计
    bsp_store = klc_list.bs_point_lst.bsp_store_dict
    print("\n买卖点类型统计:")
    from Common.CEnum import BSP_TYPE
    for bsp_type in BSP_TYPE:
        type_key = bsp_type.value
        if type_key in bsp_store:
            buy_count = len(bsp_store[type_key][True]) if True in bsp_store[type_key] else 0
            sell_count = len(bsp_store[type_key][False]) if False in bsp_store[type_key] else 0
            print(f"  {type_key}: 买点 {buy_count}, 卖点 {sell_count}")
    
    # 线段级别统计
    print(f"\n线段的线段数量: {len(klc_list.segseg_list)}")
    print(f"线段的中枢数量: {len(klc_list.segzs_list.zs_lst)}")
    print(f"线段的买卖点数量: {len(klc_list.seg_bs_point_lst.getSortedBspList())}")
    
    # 线段买卖点类型统计
    seg_bsp_store = klc_list.seg_bs_point_lst.bsp_store_dict
    print("\n线段买卖点类型统计:")
    from Common.CEnum import BSP_TYPE
    for bsp_type in BSP_TYPE:
        type_key = bsp_type.value
        if type_key in seg_bsp_store:
            seg_buy_count = len(seg_bsp_store[type_key][True]) if True in seg_bsp_store[type_key] else 0
            seg_sell_count = len(seg_bsp_store[type_key][False]) if False in seg_bsp_store[type_key] else 0
            print(f"  {type_key}: 买点 {seg_buy_count}, 卖点 {seg_sell_count}")
    
    print("-------------------------") 
