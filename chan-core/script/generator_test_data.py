# 生成或刷新测试基线数据的脚本
# generate_pychan_bi.py
# 该脚本使用 pychan 库读取 kline_1m.csv 数据，计算笔 (Bi) 和 KLC，
# 并将结果及中间状态保存到 CSV 文件。
# 统一生成新旧两个版本的配置文件：TOML（老版本）和YAML（新版本）

import os
import sys
import pandas as pd
import logging
import argparse
import traceback
from typing import Tuple
from tqdm import tqdm

try:
    import tomllib
except ModuleNotFoundError:  # pragma: no cover
    tomllib = None


def _resolve_tail_count(cli_tail_count: int | None) -> int:
    """统一解析尾部导出数量，优先命令行，其次测试配置文件，最后默认 6。"""
    if cli_tail_count is not None:
        return cli_tail_count
    config_path = os.environ.get("CHAN_TEST_CONFIG")
    if config_path and tomllib and os.path.exists(config_path):
        with open(config_path, "rb") as fh:
            data = tomllib.load(fh)
        tail_count = int(data.get("tail_count", 6))
        if tail_count <= 0:
            raise ValueError("tail_count 必须大于 0")
        return tail_count
    return 6

# 设置递归深度
sys.setrecursionlimit(10000000)

def main() -> None:
    # 解析命令行参数
    parser = argparse.ArgumentParser(description='处理K线数据')
    parser.add_argument('--limit', type=int, default=0, help='限制处理的K线数量（设置为0表示不限制）')
    parser.add_argument('--config', type=str, default=None, help='可选的 YAML/TOML 配置文件路径')
    parser.add_argument('--tail-count', type=int, default=None, help='逐 Bar 真值导出的尾部元素数量')
    args = parser.parse_args()
    
    # 步骤1: 导入不依赖pychan的设置模块并初始化环境
    from util.setup import setup_debug_logger, setup_chan_path, get_project_paths, get_output_paths
    
    # 初始化日志
    debug_logger: logging.Logger = setup_debug_logger()
    
    # 获取项目路径
    script_dir: str
    project_root: str
    script_dir, project_root = get_project_paths()
    
    # 设置pychan路径 - 在此之前不能导入依赖pychan的模块
    setup_chan_path()
    
    # 步骤2: 获取输出路径
    output_paths: dict[str, str] = get_output_paths()
    
    # 步骤3: 导入现在可以安全导入的pychan依赖模块
    from util.data_loader import load_kline_data, create_klu_from_values
    from util.config import init_config, save_config_to_files, print_config_info
    from util.chan_processor import ChanProcessor
    from util.state_tracker import StateTracker
    from util.data_exporter import export_all_results, export_state_data, print_statistics
    from util.doc_generator import generate_data_format_doc
    from KLine.KLine_Unit import CKLine_Unit
    from ChanConfig import CChanConfig
    
    # 步骤4: 加载数据
    try:
        df_input: pd.DataFrame = load_kline_data(output_paths['INPUT_CSV'])
        # 限制处理的K线数量
        if args.limit > 0 and len(df_input) > args.limit:
            debug_logger.info(f"限制处理前 {len(df_input)} 条K线到 {args.limit} 条")
            df_input = df_input.head(args.limit)
    except Exception as e:
        debug_logger.error(f"加载数据失败: {e}")
        debug_logger.error(traceback.format_exc())
        # 严禁兜底：直接失败退出
        sys.exit(1)
    
    # 步骤5: 初始化配置
    config: CChanConfig = init_config(args.config)
    
    # 步骤6: 创建处理器和状态跟踪器
    chan_processor: ChanProcessor = ChanProcessor(config)
    state_tracker: StateTracker = StateTracker(tail_count=_resolve_tail_count(args.tail_count))
    
    # 步骤7: 打印配置信息
    print_config_info(chan_processor.klc_list)
    
    # 步骤8: 处理K线数据
    klu_count: int = 0
    debug_logger.info("正在处理 K 线并计算(日志写入 trace_pychan_calls.log)...")
    for row in tqdm(
        df_input.itertuples(index=False),
        total=len(df_input),
        desc="Processing KLU",
    ):
        input_bar_id: int = row.id
        try:
            # 转换为pandas时间戳
            input_bar_time_pd: pd.Timestamp = pd.Timestamp(row.time)
            
            # 创建K线单元
            klu: CKLine_Unit
            klu, klu_count = create_klu_from_values(
                row.time,
                row.open,
                row.high,
                row.low,
                row.close,
                klu_count,
            )
            
            # 处理K线
            chan_processor.process_step(row, klu, input_bar_id, input_bar_time_pd, state_tracker)
            
        except Exception as e:
            debug_logger.error(f"处理 KLU 时出错 (ID {input_bar_id}): {e}")
            debug_logger.error(traceback.format_exc())
            # 严禁兜底：立刻抛出，让调用方感知失败
            raise
    
    # 步骤9: 计算额外实体（如果需要）
    chan_processor.calculate_additional_entities()
    
    # 步骤10: 保存配置文件（新旧两个版本）
    # 使用config.py中的统一函数，自动生成TOML（老版本）和YAML（新版本）
    output_dir = os.path.dirname(output_paths['CONFIG_TOML'])
    save_config_to_files(config, chan_processor.klc_list, output_dir, args.limit)
    
    # 步骤11: 导出结果和状态数据
    export_all_results(chan_processor.klc_list, output_paths)
    export_state_data(state_tracker, output_paths)

    # 步骤12: 打印统计信息
    print_statistics(chan_processor.klc_list)
    
    # 步骤13: 生成数据格式文档
    generate_data_format_doc(project_root)
    
    # 步骤14: 总结输出
    yaml_config_path = os.path.join(output_dir, 'chan_config.yaml')
    debug_logger.info(f"处理完成！共处理了 {len(df_input)} 条K线数据。")
    debug_logger.info(f"已生成Rust兼容配置文件:")
    debug_logger.info(f"  - YAML配置: {yaml_config_path}")

if __name__ == "__main__":
    try:
        main()
    except Exception:
        # 已记录具体栈信息，再次确保非零退出码；确保标准错误也看到栈
        traceback.print_exc()
        sys.exit(1)
