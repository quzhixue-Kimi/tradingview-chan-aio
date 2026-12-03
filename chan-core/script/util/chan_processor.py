# 封装 chan 数据处理管线的工具类
import pandas as pd
import logging
from tqdm import tqdm
import sys
from typing import TYPE_CHECKING

# 避免提前导入，延迟到实际使用时
# from Common.CEnum import KL_TYPE

if TYPE_CHECKING:
    from KLine.KLine_Unit import CKLine_Unit
    from KLine.KLine_List import CKLine_List
    from ChanConfig import CChanConfig
    from util.state_tracker import StateTracker

logger: logging.Logger = logging.getLogger("pychan_trace")

class ChanProcessor:
    """
    缠论处理器，负责缠论相关计算
    """
    
    def __init__(self, config: 'CChanConfig') -> None:
        """
        初始化缠论处理器
        
        Args:
            config: 缠论配置对象
        """
        self.config: 'CChanConfig' = config
        
        # 避免循环引用，在需要时导入
        from Common.CEnum import KL_TYPE
        from KLine.KLine_List import CKLine_List
        self.klc_list: 'CKLine_List' = CKLine_List(KL_TYPE.K_1M, config)
        
    def process_step(self, row: pd.Series, klu: 'CKLine_Unit', input_bar_id: int, input_bar_time_pd: pd.Timestamp, state_tracker: 'StateTracker') -> None:
        """
        处理单步K线，更新状态
        
        Args:
            row: 当前行数据
            klu: K线单元
            input_bar_id: 输入条ID
            input_bar_time_pd: 输入条时间
            state_tracker: 状态跟踪器
        """
        # 添加单个K线单元到K线组合列表
        self.klc_list.add_single_klu(klu)
        
        # 记录所有状态
        state_tracker.record_all_states(input_bar_id, input_bar_time_pd, self.klc_list)
    
    def calculate_additional_entities(self) -> None:
        """
        手动计算线段和中枢（如果配置为不触发式计算）
        """
        if not self.config.trigger_step:
            logger.info("======手工计算线段和中枢=======....")
            self.klc_list.cal_seg_and_zs()
