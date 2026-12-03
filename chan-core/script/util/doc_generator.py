# 生成文档或报告的辅助脚本
import os
import logging

logger = logging.getLogger("pychan_trace")

def generate_data_format_doc(project_root):
    """
    生成描述所有数据文件格式的Markdown文档
    
    Args:
        project_root: 项目根目录路径
    """
    logger.info("生成数据格式文档...")
    
    doc_path = os.path.join(project_root, 'test_data/data_format.md')
    
    # 基本文件信息
    file_info = [
        {"name": "python_klc_1m", "description": "K线组合数据", "format": "CSV"},
        {"name": "python_bi_1m", "description": "笔数据", "format": "CSV"},
        {"name": "python_seg_1m", "description": "线段数据", "format": "CSV"},
        {"name": "python_zs_1m", "description": "中枢数据", "format": "CSV"},
        {"name": "python_bsp_1m", "description": "买卖点数据", "format": "CSV"},
        {"name": "python_segseg_1m", "description": "线段的线段数据", "format": "CSV"},
        {"name": "python_segzs_1m", "description": "线段的中枢数据", "format": "CSV"},
        {"name": "python_segbsp_1m", "description": "线段的买卖点数据", "format": "CSV"},
        {"name": "python_bar_to_klc_state_1m", "description": "逐Bar KLC状态", "format": "CSV"},
        {"name": "python_bar_to_bi_state_1m", "description": "逐Bar 笔状态", "format": "CSV"},
        {"name": "python_bar_to_seg_state_1m", "description": "逐Bar 线段状态", "format": "CSV"},
        {"name": "python_bar_to_zs_state_1m", "description": "逐Bar 中枢状态", "format": "CSV"},
        {"name": "python_bar_to_bsp_state_1m", "description": "逐Bar 买卖点状态", "format": "CSV"},
        {"name": "python_bar_to_segseg_state_1m", "description": "逐Bar 线段的线段状态", "format": "CSV"},
        {"name": "python_bar_to_segzs_state_1m", "description": "逐Bar 线段的中枢状态", "format": "CSV"},
        {"name": "python_bar_to_segbsp_state_1m", "description": "逐Bar 线段的买卖点状态", "format": "CSV"},
        {"name": "chan_config.yaml", "description": "缠论配置", "format": "YAML"}
    ]
    
    # 详细字段说明
    field_descriptions = {
        "python_klc_1m": [
            {"name": "idx", "type": "int", "description": "K线组合索引"},
            {"name": "start_dt", "type": "datetime", "description": "开始时间"},
            {"name": "end_dt", "type": "datetime", "description": "结束时间"},
            {"name": "high", "type": "float", "description": "最高价"},
            {"name": "low", "type": "float", "description": "最低价"},
            {"name": "dir", "type": "string", "description": "方向，UP或DOWN"},
            {"name": "fx", "type": "string", "description": "分型，TOP、BOTTOM或NONE"},
            {"name": "klu_count", "type": "int", "description": "包含的K线数量"}
        ],
        "python_bi_1m": [
            {"name": "idx", "type": "int", "description": "笔索引"},
            {"name": "start_klc_idx", "type": "int", "description": "起始K线组合索引"},
            {"name": "end_klc_idx", "type": "int", "description": "结束K线组合索引"},
            {"name": "high", "type": "float", "description": "最高价"},
            {"name": "low", "type": "float", "description": "最低价"},
            {"name": "dir", "type": "string", "description": "方向，UP或DOWN"},
            {"name": "is_sure", "type": "string", "description": "是否确定，\"True\"或\"False\""},
            {"name": "seg_idx", "type": "string", "description": "所属线段索引"},
            {"name": "parent_seg_idx", "type": "string", "description": "父级线段索引"}
        ],
        "python_seg_1m": [
            {"name": "seg_idx", "type": "int", "description": "线段索引"},
            {"name": "start_bi_idx", "type": "int", "description": "起始笔索引"},
            {"name": "end_bi_idx", "type": "int", "description": "结束笔索引"},
            {"name": "direction", "type": "string", "description": "方向，UP或DOWN"},
            {"name": "high", "type": "float", "description": "最高价"},
            {"name": "low", "type": "float", "description": "最低价"},
            {"name": "is_sure", "type": "string", "description": "是否确定，\"True\"或\"False\""},
            {"name": "reason", "type": "string", "description": "形成原因"},
            {"name": "zs_lst_count", "type": "int", "description": "包含的中枢数量"},
            {"name": "seg_seg_idx", "type": "string", "description": "所属线段的线段索引"},
            {"name": "parent_seg_idx", "type": "string", "description": "父级线段索引"}
        ],
        "python_zs_1m": [
            {"name": "begin_bi_idx", "type": "int", "description": "起始笔索引"},
            {"name": "end_bi_idx", "type": "int", "description": "结束笔索引"},
            {"name": "zg", "type": "float", "description": "中枢上沿"},
            {"name": "zd", "type": "float", "description": "中枢下沿"},
            {"name": "gg", "type": "float", "description": "中枢最高点"},
            {"name": "dd", "type": "float", "description": "中枢最低点"},
            {"name": "bi_in_idx", "type": "string", "description": "进入中枢的笔索引"},
            {"name": "bi_out_idx", "type": "string", "description": "离开中枢的笔索引"}
        ],
        "python_bsp_1m": [
            {"name": "is_buy", "type": "bool", "description": "是否是买点"},
            {"name": "bi_idx", "type": "int", "description": "笔索引"},
            {"name": "types", "type": "string", "description": "买卖点类型字符串表示"},
            {"name": "klu_idx", "type": "int", "description": "K线组合索引"},
            {"name": "relate_bsp1_idx", "type": "string", "description": "关联的一类买卖点笔索引"}
        ],
        "python_segseg_1m": [
            {"name": "segseg_idx", "type": "int", "description": "线段的线段索引"},
            {"name": "start_seg_idx", "type": "int", "description": "起始线段索引"},
            {"name": "end_seg_idx", "type": "int", "description": "结束线段索引"},
            {"name": "direction", "type": "string", "description": "方向，UP或DOWN"},
            {"name": "high", "type": "float", "description": "最高价"},
            {"name": "low", "type": "float", "description": "最低价"},
            {"name": "is_sure", "type": "string", "description": "是否确定，\"True\"或\"False\""}
        ],
        "python_segzs_1m": [
            {"name": "zg", "type": "float", "description": "中枢上沿"},
            {"name": "zd", "type": "float", "description": "中枢下沿"},
            {"name": "gg", "type": "float", "description": "中枢最高点"},
            {"name": "dd", "type": "float", "description": "中枢最低点"},
            {"name": "direction", "type": "string", "description": "方向，UP或DOWN"},
            {"name": "is_end", "type": "bool", "description": "是否结束"},
            {"name": "begin_idx", "type": "int", "description": "起始线段索引"},
            {"name": "end_idx", "type": "int", "description": "结束线段索引"},
            {"name": "seg_count", "type": "int", "description": "包含的线段数量"},
            {"name": "first_seg_idx", "type": "int", "description": "第一线段索引"},
            {"name": "last_seg_idx", "type": "int", "description": "最后线段索引"}
        ],
        "python_segbsp_1m": [
            {"name": "is_buy", "type": "bool", "description": "是否是买点"},
            {"name": "bi_idx", "type": "int", "description": "笔索引"},
            {"name": "types", "type": "string", "description": "买卖点类型字符串表示"},
            {"name": "klu_idx", "type": "int", "description": "K线组合索引"},
            {"name": "relate_bsp1_idx", "type": "string", "description": "关联的一类买卖点笔索引"}
        ],
        "python_bar_to_klc_state_1m": [
            {"name": "input_bar_id", "type": "int", "description": "输入Bar的ID"},
            {"name": "input_bar_time", "type": "datetime", "description": "输入Bar的时间"},
            {"name": "current_klc_idx", "type": "int", "description": "当前KLC索引"},
            {"name": "klc_start_dt", "type": "datetime", "description": "KLC开始时间"},
            {"name": "klc_end_dt", "type": "datetime", "description": "KLC结束时间"},
            {"name": "klc_high", "type": "float", "description": "KLC最高价"},
            {"name": "klc_low", "type": "float", "description": "KLC最低价"},
            {"name": "klc_dir", "type": "string", "description": "KLC方向"},
            {"name": "klc_fx", "type": "string", "description": "KLC分型"},
            {"name": "klc_klu_count", "type": "int", "description": "KLC包含的K线数量"}
        ],
        "python_bar_to_bi_state_1m": [
            {"name": "input_bar_id", "type": "int", "description": "输入Bar的ID"},
            {"name": "input_bar_time", "type": "datetime", "description": "输入Bar的时间"},
            {"name": "bi_count", "type": "int", "description": "笔总数"},
            {"name": "last_bi_idx", "type": "int", "description": "最后一笔索引"},
            {"name": "last_bi_dir", "type": "string", "description": "最后一笔方向"},
            {"name": "last_bi_high", "type": "float", "description": "最后一笔最高价"},
            {"name": "last_bi_low", "type": "float", "description": "最后一笔最低价"},
            {"name": "last_bi_start_klc_idx", "type": "int", "description": "最后一笔起始KLC索引"},
            {"name": "last_bi_end_klc_idx", "type": "int", "description": "最后一笔结束KLC索引"},
            {"name": "last_bi_is_sure", "type": "string", "description": "最后一笔是否确定"},
            {"name": "last_bi_seg_idx", "type": "int", "description": "最后一笔所属线段索引"},
            {"name": "second_last_bi_idx", "type": "int", "description": "倒数第二笔索引"},
            {"name": "second_last_bi_dir", "type": "string", "description": "倒数第二笔方向"},
            {"name": "second_last_bi_high", "type": "float", "description": "倒数第二笔最高价"},
            {"name": "second_last_bi_low", "type": "float", "description": "倒数第二笔最低价"},
            {"name": "second_last_bi_start_klc_idx", "type": "int", "description": "倒数第二笔起始KLC索引"},
            {"name": "second_last_bi_end_klc_idx", "type": "int", "description": "倒数第二笔结束KLC索引"},
            {"name": "second_last_bi_is_sure", "type": "string", "description": "倒数第二笔是否确定"},
            {"name": "second_last_bi_seg_idx", "type": "int", "description": "倒数第二笔所属线段索引"}
        ],
        "python_bar_to_seg_state_1m": [
            {"name": "input_bar_id", "type": "int", "description": "输入Bar的ID"},
            {"name": "input_bar_time", "type": "datetime", "description": "输入Bar的时间"},
            {"name": "seg_count", "type": "int", "description": "线段总数"},
            {"name": "last_seg_idx", "type": "int", "description": "最后一线段索引"},
            {"name": "last_seg_dir", "type": "string", "description": "最后一线段方向"},
            {"name": "last_seg_high", "type": "float", "description": "最后一线段最高价"},
            {"name": "last_seg_low", "type": "float", "description": "最后一线段最低价"},
            {"name": "last_seg_start_bi_idx", "type": "int", "description": "最后一线段起始笔索引"},
            {"name": "last_seg_end_bi_idx", "type": "int", "description": "最后一线段结束笔索引"},
            {"name": "last_seg_is_sure", "type": "string", "description": "最后一线段是否确定"},
            {"name": "last_seg_start_k_idx", "type": "int", "description": "最后一线段起始K线索引"},
            {"name": "last_seg_end_k_idx", "type": "int", "description": "最后一线段结束K线索引"},
            {"name": "last_seg_seg_idx", "type": "int", "description": "最后一线段的所属segseg索引"},
            {"name": "last_seg_zs_lst_count", "type": "int", "description": "最后一线段包含的中枢数量"},
            {"name": "second_last_seg_idx", "type": "int", "description": "倒数第二线段索引"},
            {"name": "second_last_seg_dir", "type": "string", "description": "倒数第二线段方向"},
            {"name": "second_last_seg_high", "type": "float", "description": "倒数第二线段最高价"},
            {"name": "second_last_seg_low", "type": "float", "description": "倒数第二线段最低价"},
            {"name": "second_last_seg_start_bi_idx", "type": "int", "description": "倒数第二线段起始笔索引"},
            {"name": "second_last_seg_end_bi_idx", "type": "int", "description": "倒数第二线段结束笔索引"},
            {"name": "second_last_seg_is_sure", "type": "string", "description": "倒数第二线段是否确定"},
            {"name": "second_last_seg_start_k_idx", "type": "int", "description": "倒数第二线段起始K线索引"},
            {"name": "second_last_seg_end_k_idx", "type": "int", "description": "倒数第二线段结束K线索引"},
            {"name": "second_last_seg_seg_idx", "type": "int", "description": "倒数第二线段的所属segseg索引"},
            {"name": "second_last_seg_zs_lst_count", "type": "int", "description": "倒数第二线段包含的中枢数量"}
        ],
        "python_bar_to_zs_state_1m": [
            {"name": "input_bar_id", "type": "int", "description": "输入Bar的ID"},
            {"name": "input_bar_time", "type": "datetime", "description": "输入Bar的时间"},
            {"name": "zs_count", "type": "int", "description": "中枢总数"},
            {"name": "last_zs_zg", "type": "float", "description": "最后一中枢上沿"},
            {"name": "last_zs_zd", "type": "float", "description": "最后一中枢下沿"},
            {"name": "last_zs_gg", "type": "float", "description": "最后一中枢最高点"},
            {"name": "last_zs_dd", "type": "float", "description": "最后一中枢最低点"},
            {"name": "last_zs_begin_idx", "type": "int", "description": "最后一中枢起始笔索引"},
            {"name": "last_zs_end_idx", "type": "int", "description": "最后一中枢结束笔索引"},
            {"name": "last_zs_is_end", "type": "bool", "description": "最后一中枢是否结束"},
            {"name": "last_zs_dir", "type": "string", "description": "最后一中枢方向"},
            {"name": "last_zs_first_bi_idx", "type": "int", "description": "最后一中枢包含的第一笔索引"},
            {"name": "last_zs_last_bi_idx", "type": "int", "description": "最后一中枢包含的最后一笔索引"}
        ],
        "python_bar_to_bsp_state_1m": [
            {"name": "input_bar_id", "type": "int", "description": "输入Bar的ID"},
            {"name": "input_bar_time", "type": "datetime", "description": "输入Bar的时间"},
            {"name": "last_sure_pos", "type": "int", "description": "最后确认位置"},
            {"name": "bsp_count", "type": "int", "description": "买卖点总数"},
            {"name": "last_bsp_bi_idx", "type": "int", "description": "最后买卖点笔索引"},
            {"name": "last_bsp_is_buy", "type": "bool", "description": "最后买卖点是否为买点"},
            {"name": "last_bsp_types", "type": "string", "description": "最后买卖点类型集合（逗号分隔）"},
            {"name": "last_bsp_relate_bsp1_idx", "type": "int", "description": "最后买卖点关联的一类买卖点笔索引"},
            # 不同买卖点类型的统计信息会动态添加
        ],
        "python_bar_to_segseg_state_1m": [
            {"name": "input_bar_id", "type": "int", "description": "输入Bar的ID"},
            {"name": "input_bar_time", "type": "datetime", "description": "输入Bar的时间"},
            {"name": "segseg_count", "type": "int", "description": "线段的线段总数"},
            {"name": "last_segseg_idx", "type": "int", "description": "最后一线段的线段索引"},
            {"name": "last_segseg_dir", "type": "string", "description": "最后一线段的线段方向"},
            {"name": "last_segseg_high", "type": "float", "description": "最后一线段的线段最高价"},
            {"name": "last_segseg_low", "type": "float", "description": "最后一线段的线段最低价"},
            {"name": "last_segseg_start_seg_idx", "type": "int", "description": "最后一线段的线段起始线段索引"},
            {"name": "last_segseg_end_seg_idx", "type": "int", "description": "最后一线段的线段结束线段索引"},
            {"name": "last_segseg_is_sure", "type": "string", "description": "最后一线段的线段是否确定"},
            {"name": "last_segseg_zs_lst_count", "type": "int", "description": "最后一线段的线段包含的中枢数量"},
            {"name": "second_last_segseg_idx", "type": "int", "description": "倒数第二线段的线段索引"},
            {"name": "second_last_segseg_dir", "type": "string", "description": "倒数第二线段的线段方向"},
            {"name": "second_last_segseg_high", "type": "float", "description": "倒数第二线段的线段最高价"},
            {"name": "second_last_segseg_low", "type": "float", "description": "倒数第二线段的线段最低价"},
            {"name": "second_last_segseg_start_seg_idx", "type": "int", "description": "倒数第二线段的线段起始线段索引"},
            {"name": "second_last_segseg_end_seg_idx", "type": "int", "description": "倒数第二线段的线段结束线段索引"},
            {"name": "second_last_segseg_is_sure", "type": "string", "description": "倒数第二线段的线段是否确定"},
            {"name": "second_last_segseg_zs_lst_count", "type": "int", "description": "倒数第二线段的线段包含的中枢数量"}
        ],
        "python_bar_to_segzs_state_1m": [
            {"name": "input_bar_id", "type": "int", "description": "输入Bar的ID"},
            {"name": "input_bar_time", "type": "datetime", "description": "输入Bar的时间"},
            {"name": "segzs_count", "type": "int", "description": "线段中枢总数"},
            {"name": "last_segzs_zg", "type": "float", "description": "最后一线段中枢上沿"},
            {"name": "last_segzs_zd", "type": "float", "description": "最后一线段中枢下沿"},
            {"name": "last_segzs_gg", "type": "float", "description": "最后一线段中枢最高点"},
            {"name": "last_segzs_dd", "type": "float", "description": "最后一线段中枢最低点"},
            {"name": "last_segzs_begin_idx", "type": "int", "description": "最后一线段中枢起始线段索引"},
            {"name": "last_segzs_end_idx", "type": "int", "description": "最后一线段中枢结束线段索引"},
            {"name": "last_segzs_is_end", "type": "bool", "description": "最后一线段中枢是否结束"},
            {"name": "last_segzs_dir", "type": "string", "description": "最后一线段中枢方向"},
            {"name": "last_segzs_first_seg_idx", "type": "int", "description": "最后一线段中枢包含的第一线段索引"},
            {"name": "last_segzs_last_seg_idx", "type": "int", "description": "最后一线段中枢包含的最后一线段索引"},
            {"name": "last_segzs_idx", "type": "int", "description": "最后一线段中枢索引"}
        ],
        "python_bar_to_segbsp_state_1m": [
            {"name": "input_bar_id", "type": "int", "description": "输入Bar的ID"},
            {"name": "input_bar_time", "type": "datetime", "description": "输入Bar的时间"},
            {"name": "last_sure_pos", "type": "int", "description": "最后确认位置"},
            {"name": "segbsp_count", "type": "int", "description": "线段买卖点总数"},
            {"name": "last_segbsp_seg_idx", "type": "int", "description": "最后线段买卖点线段索引"},
            {"name": "last_segbsp_is_buy", "type": "bool", "description": "最后线段买卖点是否为买点"},
            {"name": "last_segbsp_types", "type": "string", "description": "最后线段买卖点类型集合（逗号分隔）"},
            {"name": "last_segbsp_relate_bsp1_idx", "type": "int", "description": "最后线段买卖点关联的一类买卖点线段索引"},
            # 不同买卖点类型的统计信息会动态添加
        ],
        "chan_config.yaml": [
            {"section": "bi_config", "description": "笔配置，包含笔算法、严格模式、分型检查等"},
            {"section": "seg_config", "description": "线段配置，包含线段算法、左线段方法等"},
            {"section": "zs_config", "description": "中枢配置，包含中枢算法、组合模式等"},
            {"section": "bs_point_config", "description": "买卖点配置，包含买点和卖点的详细参数"},
            {"section": "seg_bs_point_config", "description": "线段级买卖点配置"},
            {"section": "global_config", "description": "全局配置参数，包含触发步长、数据检查等"},
            {"section": "indicators", "description": "技术指标配置，包含MACD、BOLL、RSI等"}
        ]
    }
    
    with open(doc_path, 'w', encoding='utf-8') as f:
        # 写入标题
        f.write("# 缠论数据格式文档\n\n")
        f.write("本文档描述了由 generate_pychan_bi.py 生成的各种数据文件的结构。\n\n")
        
        # 写入文件概览
        f.write("## 数据文件概览\n\n")
        f.write("| 文件名称 | 说明 | 格式 |\n")
        f.write("|---------|------|------|\n")
        for file in file_info:
            f.write(f"| {file['name']} | {file['description']} | {file['format']} |\n")
        f.write("\n")
        
        # 写入详细结构
        f.write("## 详细数据结构\n\n")
        
        for file in file_info:
            name = file['name']
            desc = file['description']
            
            f.write(f"### {desc} ({name})\n\n")
            
            if name in field_descriptions:
                fields = field_descriptions[name]
                
                if name == "chan_config.yaml":
                    # YAML配置特殊处理
                    f.write("YAML格式的缠论配置信息，包含以下主要部分：\n\n")
                    for section in fields:
                        f.write(f"- {section['section']}: {section['description']}\n")
                else:
                    # 普通CSV文件
                    f.write("包含" + desc.split(" ")[0] + "的基本信息：\n\n")
                    f.write("| 字段名 | 类型 | 说明 |\n")
                    f.write("|-------|------|-----|\n")
                    for field in fields:
                        f.write(f"| {field['name']} | {field['type']} | {field['description']} |\n")
            f.write("\n")
    
    logger.info(f"数据格式文档已生成：{doc_path}")
    return doc_path 
