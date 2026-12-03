# 解析并管理脚本使用的配置项
import os
from pathlib import Path
import yaml
import logging
from enum import Enum
from typing import Dict, List, Any, Optional

try:  # Python 3.11+
    import tomllib  # type: ignore
except ModuleNotFoundError:  # pragma: no cover - 备选方案
    tomllib = None  # type: ignore

from pychan.ChanConfig import CChanConfig
from pychan.KLine.KLine_List import CKLine_List

logger: logging.Logger = logging.getLogger("pychan_trace")
CONFIG_ENV_KEY = "CHAN_CONFIG_PATH"


def _load_external_config(config_path: str) -> Dict[str, Any]:
    """从 YAML / TOML 文件加载外部配置"""

    path = Path(config_path).expanduser().resolve()
    if not path.exists():
        raise FileNotFoundError(f"配置文件不存在: {path}")

    if path.suffix.lower() in {".yaml", ".yml"}:
        with path.open("r", encoding="utf-8") as fh:
            data = yaml.safe_load(fh) or {}
    elif path.suffix.lower() == ".toml":
        if tomllib is None:
            raise RuntimeError("当前环境不支持 TOML 解析，请安装 Python 3.11+ 或引入 tomllib")
        with path.open("rb") as fh:
            data = tomllib.load(fh)
    else:
        raise ValueError(f"暂不支持的配置格式: {path.suffix}")

    if not isinstance(data, dict):
        raise ValueError("配置文件需为字典结构")

    # 允许将实际参数放在 chan_config 节点下，同时忽略常见的元数据字段
    if "chan_config" in data and isinstance(data["chan_config"], dict):
        payload = dict(data["chan_config"])
    else:
        payload = dict(data)

    for meta_key in ("name", "limit", "description"):
        payload.pop(meta_key, None)

    return payload


def init_config(config_path: Optional[str] = None, overrides: Optional[Dict[str, Any]] = None) -> 'CChanConfig':
    """
    初始化缠论配置
    
    Returns:
        CChanConfig: 配置对象
    """
    # 导入放在函数内，避免循环导入
    from ChanConfig import CChanConfig
    
    """
    config_dict = {
        "bi_strict": True,
        "trigger_step": True, 
        "skip_step": 0,
        "divergence_rate": float("inf"),
        "bsp2_follow_1": False,
        "bsp3_follow_1": False,
        "min_zs_cnt": 0,
        "bs1_peak": False,
        "macd_algo": "peak",
        "bs_type": '1,2,3a,1p,2s,3b',
        "print_warning": True, 
        "zs_algo": "normal",
        "bi_fx_check": "half", 
        "gap_as_kl": False,    
        'bi_end_is_peak': True, 
        "bi_allow_sub_peak": True,
    }
    """
    
    base_conf = {
        "trigger_step": True,
        "bi_strict": True,
        "skip_step": 0,
        "divergence_rate": float("inf"),
        "bsp2_follow_1": False,
        "bsp3_follow_1": False,
        "min_zs_cnt": 0,
        "bs1_peak": False,
        "macd_algo": "peak",
        "bs_type": "1,2,3a,1p,2s,3b",
        "print_warning": False,
        "zs_algo": "over_seg",
    }

    external_conf: Dict[str, Any] = {}

    config_path = config_path or os.environ.get(CONFIG_ENV_KEY)
    if config_path:
        try:
            external_conf = _load_external_config(config_path)
            logger.info("使用外部配置文件: %s", config_path)
        except Exception as exc:
            logger.error("加载外部配置失败: %s", exc)
            raise

    if overrides:
        external_conf.update(overrides)

    merged_conf = {**base_conf, **external_conf}

    config: 'CChanConfig' = CChanConfig(merged_conf)
    return config



def create_rust_compatible_yaml(config: 'CChanConfig', klc_list: CKLine_List, limit: int) -> Dict[str, Any]:
    """创建与Rust直接兼容的YAML配置结构"""
    
    # 从klc_list中获取各个组件的配置
    bi_config = klc_list.bi_list.config
    seg_config = klc_list.seg_list.config
    zs_config = klc_list.zs_list.config
    bsp_config = klc_list.bs_point_lst.config
    seg_bsp_config = klc_list.seg_bs_point_lst.config
    
    # 枚举值映射函数
    def normalize_enum_value(value: Any) -> str:
        """Extract a comparable string representation from Enum-like values"""
        if isinstance(value, Enum):
            return value.name
        if hasattr(value, 'name'):
            return str(value.name)
        if hasattr(value, 'value') and isinstance(value.value, str):
            return value.value
        if isinstance(value, str):
            return value
        return str(value)

    def map_enum_value(value: Any, enum_type: str) -> str:
        """将Python枚举值映射为Rust格式"""
        normalized_value = normalize_enum_value(value)
        value_lower = normalized_value.lower()

        if enum_type == "bi_algo":
            return {"normal": "Normal", "fx": "Fx"}.get(value_lower, "Normal")
        elif enum_type == "fx_check_method":
            return {
                "strict": "Strict",
                "loose": "Loose",
                "loss": "Loose",
                "half": "Half",
                "totally": "Totally",
            }.get(value_lower, normalized_value or "Half")
        elif enum_type == "seg_algo":
            return {"chan": "Chan", "1+1": "1+1", "break": "Break"}.get(value_lower, normalized_value or "Chan")
        elif enum_type == "left_seg_method":
            return {"peak": "Peak", "all": "All"}.get(value_lower, normalized_value or "Peak")
        elif enum_type == "zs_algo":
            return {"normal": "Normal", "over_seg": "OverSeg", "auto": "Auto"}.get(value_lower, normalized_value or "Normal")
        elif enum_type == "zs_combine_mode":
            return {"zs": "ZS", "peak": "Peak"}.get(value_lower, normalized_value or "ZS")
        elif enum_type == "macd_algo":
            return {"peak": "Peak", "area": "Area", "slope": "Slope", "diff": "Diff",
                   "fullarea": "FullArea", "full_area": "FullArea",
                   "amp": "Amp", "amount": "Amount",
                   "volume": "Volume", "volumn": "Volume",
                   "volumeavg": "VolumeAvg", "volume_avg": "VolumeAvg",
                   "volumnavg": "VolumeAvg", "volumn_avg": "VolumeAvg",
                   "amountavg": "AmountAvg", "amount_avg": "AmountAvg",
                   "turnrateavg": "TurnrateAvg", "turnrate_avg": "TurnrateAvg",
                   "rsi": "Rsi"}.get(value_lower, normalized_value or "Peak")
        else:
            return normalized_value
    
    def map_bs_types(bs_types: List[str]) -> List[str]:
        """将Python买卖点类型映射为Rust格式"""
        mapping = {
            "1": "T1", "2": "T2", "3a": "T3A", 
            "1p": "T1P", "2s": "T2S", "3b": "T3B"
        }
        return [mapping.get(t.lower(), t) for t in bs_types]
    
    def create_point_config(point_conf) -> Dict[str, Any]:
        """创建买卖点配置"""
        # 获取目标类型
        target_types = []
        if hasattr(point_conf, 'tmp_target_types') and point_conf.tmp_target_types:
            for target in point_conf.tmp_target_types:
                if hasattr(target, 'value'):
                    target_types.append(str(target.value))
                elif hasattr(target, 'name'):
                    target_types.append(target.name)
                else:
                    target_types.append(str(target))
        
        # 映射为Rust格式
        target_types = map_bs_types(target_types)
        
        # 处理macd_algo
        macd_algo = getattr(point_conf, 'macd_algo', 'peak')
        if hasattr(macd_algo, 'name'):
            macd_algo = macd_algo.name
        elif hasattr(macd_algo, 'value'):
            macd_algo = str(macd_algo.value)
        else:
            macd_algo = str(macd_algo)
        
        # 处理divergence_rate
        divergence_rate = getattr(point_conf, 'divergence_rate', float('inf'))
        if divergence_rate == float('inf'):
            divergence_rate = "inf"
        elif divergence_rate == float('-inf'):
            divergence_rate = "-inf"
        
        return {
            "divergence_rate": divergence_rate,
            "min_zs_cnt": getattr(point_conf, 'min_zs_cnt', 0),
            "bsp1_only_multibi_zs": getattr(point_conf, 'bsp1_only_multibi_zs', True),
            "max_bs2_rate": getattr(point_conf, 'max_bs2_rate', 0.9999),
            "macd_algo": map_enum_value(macd_algo, "macd_algo"),
            "bs1_peak": getattr(point_conf, 'bs1_peak', False),
            "target_types": target_types,
            "bsp2_follow_1": getattr(point_conf, 'bsp2_follow_1', False),
            "bsp3_follow_1": getattr(point_conf, 'bsp3_follow_1', False),
            "bsp3_peak": getattr(point_conf, 'bsp3_peak', False),
            "bsp2s_follow_2": getattr(point_conf, 'bsp2s_follow_2', False),
            "max_bsp2s_lv": getattr(point_conf, 'max_bsp2s_lv', None),
            "strict_bsp3": getattr(point_conf, 'strict_bsp3', False),
            "bsp3a_max_zs_cnt": getattr(point_conf, 'bsp3a_max_zs_cnt', 1),
        }
    
    # 构建Rust兼容的配置结构
    rust_config = {
        # 笔配置
        "bi_config": {
            "bi_algo": map_enum_value(getattr(bi_config, 'bi_algo', 'normal'), "bi_algo"),
            "is_strict": getattr(bi_config, 'is_strict', True),
            "bi_fx_check": map_enum_value(getattr(bi_config, 'bi_fx_check', 'half'), "fx_check_method"),
            "gap_as_kl": getattr(bi_config, 'gap_as_kl', False),
            "bi_end_is_peak": getattr(bi_config, 'bi_end_is_peak', True),
            "bi_allow_sub_peak": getattr(bi_config, 'bi_allow_sub_peak', True),
        },
        
        # 线段配置
        "seg_config": {
            "seg_algo": map_enum_value(getattr(seg_config, 'seg_algo', 'chan'), "seg_algo"),
            "left_seg_method": map_enum_value(getattr(seg_config, 'left_method', 'peak'), "left_seg_method"),
        },
        
        # 中枢配置
        "zs_config": {
            "need_combine": getattr(zs_config, 'need_combine', True),
            "zs_combine_mode": map_enum_value(getattr(zs_config, 'zs_combine_mode', 'zs'), "zs_combine_mode"),
            "one_bi_zs": getattr(zs_config, 'one_bi_zs', False),
            "zs_algo": map_enum_value(getattr(zs_config, 'zs_algo', 'normal'), "zs_algo"),
        },
        
        # 买卖点配置
        "bs_point_config": {
            "b_conf": create_point_config(bsp_config.b_conf),
            "s_conf": create_point_config(bsp_config.s_conf),
        },
        
        # 线段买卖点配置
        "seg_bs_point_config": {
            "b_conf": create_point_config(seg_bsp_config.b_conf),
            "s_conf": create_point_config(seg_bsp_config.s_conf),
        },
        
        # 全局配置
        "global_config": {
            "trigger_step": getattr(config, 'trigger_step', True),
            "skip_step": getattr(config, 'skip_step', 0),
            "kl_data_check": getattr(config, 'kl_data_check', True),
            "max_kl_misalign_cnt": getattr(config, 'max_kl_misalgin_cnt', 2),
            "max_kl_inconsistent_cnt": getattr(config, 'max_kl_inconsistent_cnt', 5),
            "auto_skip_illegal_sub_lv": getattr(config, 'auto_skip_illegal_sub_lv', False),
            "print_warning": getattr(config, 'print_warning', True),
            "print_err_time": getattr(config, 'print_err_time', True),
            "mean_metrics": [],
            "trend_metrics": [],
        },
        
        # 技术指标配置
        "indicators": {
            "macd": {
                "fast": 12,
                "slow": 26,
                "signal": 9
            },
            "boll": {
                "period": 20,
                "std_dev": 2.0
            },
            "rsi": {
                "period": 14
            },
            "kdj": {
                "n": 9
            },
            "demark": {
                "setup_period": 9,
                "countdown_period": 13,
                "break_period": 4,
                "tdsq_range": 5,
                "strict_tdsq": True,
                "reverse_tdsq": False,
                "print_tdsq_result": False
            }
        }
    }
    
    return rust_config

def save_rust_compatible_yaml(config: 'CChanConfig', klc_list: CKLine_List, yaml_path: str, limit: int):
    """保存Rust兼容格式的YAML配置文件"""
    try:
        rust_config = create_rust_compatible_yaml(config, klc_list, limit)
        
        with open(yaml_path, 'w', encoding='utf-8') as f:
            yaml.dump(rust_config, f, default_flow_style=False, 
                     allow_unicode=True, sort_keys=False, indent=2)
        
        logger.info(f"✅ Rust兼容YAML配置已保存到: {yaml_path}")
        
    except Exception as e:
        logger.error(f"❌ 保存Rust兼容YAML配置失败: {e}")
        import traceback
        logger.error(traceback.format_exc())



def save_config_to_files(config: 'CChanConfig', klc_list: CKLine_List, output_dir: str, limit: int = 10000) -> None:
    """
    将ChanConfig配置保存为Rust兼容YAML格式
    
    Args:
        config: CChanConfig对象
        klc_list: K线组合列表，用于获取子模块的配置
        output_dir: 输出目录
        limit: K线数量限制，用于YAML配置
    """
    # 检查输出目录是否存在
    if not os.path.exists(output_dir):
        os.makedirs(output_dir)
    
    # 输出文件路径
    yaml_path: str = os.path.join(output_dir, 'chan_config.yaml')
    
    logger.info(f"正在保存ChanConfig配置...")
    
    # ===== 生成Rust兼容YAML配置 =====
    save_rust_compatible_yaml(config, klc_list, yaml_path, limit)



def print_config_info(klc_list: 'CKLine_List') -> None:
    """打印配置信息"""
    # 打印 BiConfig
    try:
        bi_config_to_print = klc_list.bi_list.config
        print("\n--- 使用的 BiConfig ---")
        print(f"  bi_strict: {bi_config_to_print.is_strict}")
        print(f"  bi_fx_check: {bi_config_to_print.bi_fx_check}")
        print(f"  gap_as_kl: {bi_config_to_print.gap_as_kl}")
        print(f"  bi_end_is_peak: {bi_config_to_print.bi_end_is_peak}")
        print(f"  bi_allow_sub_peak: {bi_config_to_print.bi_allow_sub_peak}")
        print(f"  bi_algo: {bi_config_to_print.bi_algo}")
        print("----------------------\n")
    except AttributeError as e:
        logger.warning(f"警告：无法获取或打印 BiConfig 的所有属性: {e}")
    
    # 打印 SegConfig
    try:
        seg_config_to_print = klc_list.seg_list.config
        print("\n--- 使用的 SegConfig ---")
        print(f"  seg_algo: {seg_config_to_print.seg_algo}")
        print(f"  left_method: {seg_config_to_print.left_method}")
        print("----------------------\n")
    except AttributeError as e:
        logger.warning(f"警告：无法获取或打印 SegConfig 的所有属性: {e}")

    # 打印 ZSConfig
    try:
        zs_config_to_print = klc_list.zs_list.config
        print("\n--- 使用的 ZSConfig ---")
        print(f"  one_bi_zs: {zs_config_to_print.one_bi_zs}")
        print(f"  need_combine: {zs_config_to_print.need_combine}")
        print(f"  zs_combine_mode: {zs_config_to_print.zs_combine_mode}")
        print(f"  zs_algo: {zs_config_to_print.zs_algo}")
        print("----------------------\n")
    except AttributeError as e:
        logger.warning(f"警告：无法获取或打印 ZSConfig 的所有属性: {e}")

    # 打印 BSPointConfig
    try:
        bsp_config_to_print = klc_list.bs_point_lst.config
        print("\n--- 使用的 BSPointConfig ---")
        # 打印买点和卖点配置中的关键属性
        b_conf = bsp_config_to_print.b_conf
        print("  买点配置 (b_conf):")
        print(f"    divergence_rate: {b_conf.divergence_rate}")
        print(f"    min_zs_cnt: {b_conf.min_zs_cnt}")
        print(f"    bs1_peak: {b_conf.bs1_peak}")
        print(f"    max_bs2_rate: {b_conf.max_bs2_rate}")
        print(f"    bsp2_follow_1: {b_conf.bsp2_follow_1}")
        print(f"    bsp3_follow_1: {b_conf.bsp3_follow_1}")
        print(f"    bsp1_only_multibi_zs: {b_conf.bsp1_only_multibi_zs}")
        print(f"    macd_algo: {b_conf.macd_algo}")
        print(f"    bsp3_peak: {b_conf.bsp3_peak}")
        print(f"    bsp2s_follow_2: {b_conf.bsp2s_follow_2}")
        print(f"    max_bsp2s_lv: {b_conf.max_bsp2s_lv}")
        print(f"    strict_bsp3: {b_conf.strict_bsp3}")
        print(f"    bsp3a_max_zs_cnt: {getattr(b_conf, 'bsp3a_max_zs_cnt', 'N/A')}")
        print(f"    tmp_target_types: {b_conf.tmp_target_types}")
        
        s_conf = bsp_config_to_print.s_conf
        print("  卖点配置 (s_conf):")
        print(f"    divergence_rate: {s_conf.divergence_rate}")
        print(f"    min_zs_cnt: {s_conf.min_zs_cnt}")
        print(f"    bs1_peak: {s_conf.bs1_peak}")
        print(f"    max_bs2_rate: {s_conf.max_bs2_rate}")
        print(f"    bsp2_follow_1: {s_conf.bsp2_follow_1}")
        print(f"    bsp3_follow_1: {s_conf.bsp3_follow_1}")
        print(f"    bsp1_only_multibi_zs: {s_conf.bsp1_only_multibi_zs}")
        print(f"    macd_algo: {s_conf.macd_algo}")
        print(f"    bsp3_peak: {s_conf.bsp3_peak}")
        print(f"    bsp2s_follow_2: {s_conf.bsp2s_follow_2}")
        print(f"    max_bsp2s_lv: {s_conf.max_bsp2s_lv}")
        print(f"    strict_bsp3: {s_conf.strict_bsp3}")
        print(f"    bsp3a_max_zs_cnt: {getattr(s_conf, 'bsp3a_max_zs_cnt', 'N/A')}")
        print(f"    tmp_target_types: {s_conf.tmp_target_types}")
        
        print("--------------------------\n")
    except AttributeError as e:
        logger.warning(f"警告：无法获取或打印 BSPointConfig 的所有属性: {e}") 
