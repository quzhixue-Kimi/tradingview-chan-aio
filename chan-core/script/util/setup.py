# 设置脚本环境依赖与路径的初始化逻辑
import os
import sys
import logging
from datetime import datetime
from typing import Tuple, Dict

# 获取项目路径
def get_project_paths() -> Tuple[str, str]:
    script_dir: str = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    project_root: str = os.path.dirname(script_dir)
    return script_dir, project_root 

# 初始化调试日志
def setup_debug_logger() -> logging.Logger:
    # 使用项目根目录下的logs
    script_dir, project_root = get_project_paths()
    log_dir: str = os.path.join(project_root, "logs")
    os.makedirs(log_dir, exist_ok=True)
    log_file: str = os.path.join(log_dir, "trace_pychan_calls.log")
    
    logger: logging.Logger = logging.getLogger("pychan_trace")
    logger.setLevel(logging.DEBUG)
    
    # 创建文件处理器
    fh: logging.FileHandler = logging.FileHandler(log_file, mode='w', encoding='utf-8')
    fh.setLevel(logging.DEBUG)
    
    # 创建格式化器
    formatter: logging.Formatter = logging.Formatter('%(asctime)s - %(levelname)s - %(message)s')
    fh.setFormatter(formatter)
    
    # 添加处理器到logger
    logger.addHandler(fh)
    
    # 创建控制台处理器
    ch: logging.StreamHandler = logging.StreamHandler()
    ch.setLevel(logging.INFO)
    ch.setFormatter(formatter)
    logger.addHandler(ch)
    
    logger.info(f"调试日志初始化完成，记录到: {log_file}")
    return logger

# 设置chan路径
def setup_chan_path(verbose: bool = True) -> str:
    cpath_current: str = os.path.abspath(os.path.dirname(os.path.dirname(__file__)))
    while cpath_current != os.path.dirname(cpath_current):
        chan_path: str = os.path.join(cpath_current, "pychan")
        if os.path.exists(chan_path):
            break
        cpath_current = os.path.dirname(cpath_current)
    cpath: str = os.path.abspath(cpath_current)
    chan_path = os.path.abspath(os.path.join(cpath, "pychan"))
    if verbose:
        print(f'chan_path:{chan_path} cpath:{cpath}')
    sys.path.append(cpath)
    sys.path.append(chan_path)
    return cpath

def get_output_paths() -> Dict[str, str]:
    """
    获取所有输出文件路径
    
    Returns:
        dict: 包含所有输出路径的字典
    """
    script_dir: str
    project_root: str
    script_dir, project_root = get_project_paths()
    
    base_output = os.environ.get("CHAN_TEST_DATA_DIR", os.path.join(project_root, "test_data"))

    paths: Dict[str, str] = {
        # 输入文件
        'INPUT_CSV': os.path.join(base_output, 'klu_1m.csv'),

        # 输出目录
        'OUTPUT_DIR': base_output,

        # 配置文件
        'CONFIG_TOML': os.path.join(base_output, 'chan_config.toml'),

        # 输出文件 - K线组合
        'OUTPUT_KLC_CSV': os.path.join(base_output, 'python_klc_1m.csv'),

        # 输出文件 - 笔
        'OUTPUT_BI_CSV': os.path.join(base_output, 'python_bi_1m.csv'),

        # 输出文件 - 线段
        'OUTPUT_SEG_CSV': os.path.join(base_output, 'python_seg_1m.csv'),

        # 输出文件 - 中枢
        'OUTPUT_ZS_CSV': os.path.join(base_output, 'python_zs_1m.csv'),

        # 输出文件 - 买卖点
        'OUTPUT_BSP_CSV': os.path.join(base_output, 'python_bsp_1m.csv'),

        # 输出文件 - 线段的线段
        'OUTPUT_SEGSEG_CSV': os.path.join(base_output, 'python_segseg_1m.csv'),

        # 输出文件 - 线段的中枢
        'OUTPUT_SEGZS_CSV': os.path.join(base_output, 'python_segzs_1m.csv'),

        # 输出文件 - 线段的买卖点
        'OUTPUT_SEGBSP_CSV': os.path.join(base_output, 'python_segbsp_1m.csv'),

        # 状态记录文件 - KLC状态
        'BAR_TO_KLC_STATE_CSV': os.path.join(base_output, 'python_bar_to_klc_state_1m.csv'),

        # 状态记录文件 - 笔状态
        'BAR_TO_BI_STATE_CSV': os.path.join(base_output, 'python_bar_to_bi_state_1m.csv'),

        # 状态记录文件 - 线段状态
        'BAR_TO_SEG_STATE_CSV': os.path.join(base_output, 'python_bar_to_seg_state_1m.csv'),

        # 状态记录文件 - 中枢状态
        'BAR_TO_ZS_STATE_CSV': os.path.join(base_output, 'python_bar_to_zs_state_1m.csv'),

        # 状态记录文件 - 买卖点状态
        'BAR_TO_BSP_STATE_CSV': os.path.join(base_output, 'python_bar_to_bsp_state_1m.csv'),

        # 状态记录文件 - 线段的线段状态
        'BAR_TO_SEGSEG_STATE_CSV': os.path.join(base_output, 'python_bar_to_segseg_state_1m.csv'),

        # 状态记录文件 - 线段的中枢状态
        'BAR_TO_SEGZS_STATE_CSV': os.path.join(base_output, 'python_bar_to_segzs_state_1m.csv'),

        # 状态记录文件 - 线段的买卖点状态
        'BAR_TO_SEGBSP_STATE_CSV': os.path.join(base_output, 'python_bar_to_segbsp_state_1m.csv'),
    }

    return paths 
