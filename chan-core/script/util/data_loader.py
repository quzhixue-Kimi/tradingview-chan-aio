# 加载行情与基线数据的辅助函数
import pandas as pd
import os
import logging
from tqdm import tqdm
import sys
from typing import Tuple, Optional

# 导入前需要先设置路径，这些导入需要延迟到setup_chan_path执行后
'''
from KLine.KLine_Unit import CKLine_Unit
from KLine.KLine_List import CKLine_List
from Common.CEnum import DATA_FIELD, KL_TYPE
from Common.CTime import CTime
'''

logger: logging.Logger = logging.getLogger("pychan_trace")

def load_kline_data(input_file: str) -> pd.DataFrame:
    """
    从CSV文件加载K线数据
    
    Args:
        input_file: 输入文件路径
        
    Returns:
        DataFrame: 加载的K线数据
    """
    if not os.path.exists(input_file):
        logger.error(f"错误：输入文件未找到: {input_file}")
        raise FileNotFoundError(f"输入文件未找到: {input_file}")

    logger.info(f"正在从 {input_file} 读取 K 线数据...")
    try:
        df_input: pd.DataFrame = pd.read_csv(input_file)
        if 'time' in df_input.columns:
            df_input['time'] = pd.to_datetime(df_input['time'])
        if 'id' not in df_input.columns:
            if 'idx' in df_input.columns:
                df_input['id'] = df_input['idx']
            else:
                logger.warning("警告：输入文件中缺少 'id' 或 'idx' 列，将使用行号作为 input_bar_id。")
                df_input['id'] = range(len(df_input))
    except Exception as e:
        logger.error(f"读取 CSV 文件时出错: {e}")
        raise
    logger.info(f"共读取 {len(df_input)} 条 K 线数据。")
    return df_input

def create_klc_list(kl_type, config=None):
    """
    创建K线组合列表
    
    Args:
        kl_type: K线类型
        config: 配置对象
    
    Returns:
        CKLine_List: K线组合列表
    """
    # 动态导入，确保路径已设置
    from KLine.KLine_List import CKLine_List
    return CKLine_List(kl_type, config)

def create_klu_from_row(row: pd.Series, klu_count: int) -> Tuple['CKLine_Unit', int]:
    """
    从DataFrame行创建K线单元
    
    Args:
        row: DataFrame行
        klu_count: K线计数
        
    Returns:
        CKLine_Unit: K线单元
        int: 更新后的计数
    """
    try:
        # 动态导入，确保路径已设置
        from KLine.KLine_Unit import CKLine_Unit
        from Common.CEnum import DATA_FIELD
        from Common.CTime import CTime
        
        # 创建CTime对象
        dt_obj = row['time']
        # 确保dt_obj是datetime对象
        if isinstance(dt_obj, str):
            dt_obj = pd.to_datetime(dt_obj)
        ctime_obj: CTime = CTime(dt_obj.year, dt_obj.month, dt_obj.day, dt_obj.hour, dt_obj.minute, dt_obj.second)
        
        # 创建K线单元字典
        kl_dict: dict = {
            DATA_FIELD.FIELD_TIME: ctime_obj,
            DATA_FIELD.FIELD_OPEN: row['open'],
            DATA_FIELD.FIELD_HIGH: row['high'],
            DATA_FIELD.FIELD_LOW: row['low'],
            DATA_FIELD.FIELD_CLOSE: row['close'],
        }
        
        # 创建K线单元
        klu: CKLine_Unit = CKLine_Unit(kl_dict)
        klu.set_idx(klu_count)
        
        return klu, klu_count + 1
    except Exception as e:
        logger.error(f"创建K线单元失败: {e}")
        raise


def create_klu_from_values(
    time_value,
    open_value: float,
    high_value: float,
    low_value: float,
    close_value: float,
    klu_count: int,
) -> Tuple['CKLine_Unit', int]:
    """
    从已解析的字段直接创建 K 线单元。

    该入口用于生成器热路径，避免 `DataFrame.iterrows()` 产生 Series
    以及逐行重复 `pd.to_datetime`。
    """
    try:
        from KLine.KLine_Unit import CKLine_Unit
        from Common.CEnum import DATA_FIELD
        from Common.CTime import CTime

        dt_obj = time_value
        if isinstance(dt_obj, str):
            dt_obj = pd.to_datetime(dt_obj)
        ctime_obj: CTime = CTime(
            dt_obj.year,
            dt_obj.month,
            dt_obj.day,
            dt_obj.hour,
            dt_obj.minute,
            dt_obj.second,
        )

        kl_dict: dict = {
            DATA_FIELD.FIELD_TIME: ctime_obj,
            DATA_FIELD.FIELD_OPEN: open_value,
            DATA_FIELD.FIELD_HIGH: high_value,
            DATA_FIELD.FIELD_LOW: low_value,
            DATA_FIELD.FIELD_CLOSE: close_value,
        }

        klu: CKLine_Unit = CKLine_Unit(kl_dict)
        klu.set_idx(klu_count)
        return klu, klu_count + 1
    except Exception as e:
        logger.error(f"创建K线单元失败: {e}")
        raise

def process_kline_data(df_input: pd.DataFrame, klc_list, progress_desc: str = "Processing KLU") -> int:
    """
    处理K线数据，将其添加到K线组合列表中
    
    Args:
        df_input: 输入DataFrame
        klc_list: K线组合列表
        progress_desc: 进度条描述
        
    Returns:
        int: 处理的K线计数
    """
    klu_count: int = 0
    
    logger.info("正在处理 K 线并计算")
    for idx, row in tqdm(df_input.iterrows(), total=len(df_input), desc=progress_desc):
        try:
            klu, klu_count = create_klu_from_row(row, klu_count)
            klc_list.add_single_klu(klu)
        except Exception as e:
            logger.error(f"处理 KLU 时出错 (idx {idx}, ID {row['id']}): {e}")
            import traceback
            logger.error(traceback.format_exc())
    
    return klu_count 
