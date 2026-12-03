"""示例：性能基准与压测入口"""
import sys
import time
from pathlib import Path
from typing import Optional

from chan_core_py import *


def get_data_path(path: str) -> str:
    """拼接测试数据文件路径"""
    for base in [
        Path(__file__).parent.parent.parent.parent,
        Path(__file__).parent.parent.parent,
        Path.cwd(),
    ]:
        p = base / path
        if p.exists():
            return str(p)
    return path


def print_config_details(config: ChanConfig):
    """输出当前配置摘要，便于性能测试排障"""
    print("\n===== 缠论配置详情 =====")
    print("【笔配置】")
    print("  算法: {}".format(config.bi_algo))
    print("  严格模式: {}".format(config.is_strict))
    print("  分型检查方法: {}".format(config.bi_fx_check))
    print("  缺口作为K线: {}".format(config.gap_as_kl))
    print("  笔终点是否为峰值: {}".format(config.bi_end_is_peak))
    print("  允许次级顶底: {}".format(config.bi_allow_sub_peak))

    print("【线段配置】")
    print("  算法: {}".format(config.seg_algo))
    print("  剩余元素处理: {}".format(config.left_seg_method))

    print("【中枢配置】")
    print("  需要合并: {}".format(config.need_combine))
    print("  中枢合并模式: {}".format(config.zs_combine_mode))
    print("  单笔中枢: {}".format(config.one_bi_zs))
    print("  中枢算法: {}".format(config.zs_algo))

    print("【买卖点配置 - 笔级别】")
    print("  一类买点仅限多笔中枢: {}".format(config.bsp1_only_multibi_zs))
    print("  背离率: {}".format(config.divergence_rate))
    print("  MACD算法: {}".format(config.macd_algo))
    print("  最小ZS长度: {}".format(config.min_zs_cnt))
    print("  最大二类买卖点回调率: {}".format(config.max_bs2_rate))

    print("【全局配置】")
    print("  触发步骤: {}".format(config.trigger_step))
    print("  跳过步骤: {}".format(config.skip_step))
    print("  K线数据检查: {}".format(config.kl_data_check))
    print("  最大K线错位计数: {}".format(config.max_kl_misalign_cnt))
    print("  最大K线不一致计数: {}".format(config.max_kl_inconsistent_cnt))
    print("  自动跳过非法子级别: {}".format(config.auto_skip_illegal_sub_lv))

    print("【MACD配置】")
    print("  快线周期: {}".format(config.macd_fast))
    print("  慢线周期: {}".format(config.macd_slow))
    print("  信号线周期: {}".format(config.macd_signal))
    print("=====================")


def load_config(config_path: str) -> Optional[ChanConfig]:
    """从指定路径加载配置并补齐默认买卖点类型"""
    try:
        config = ChanConfig.from_path(config_path)
        print("配置加载成功，检查买卖点配置:")

        if not config.has_bi_buy_target_types:
            print("警告: 笔级别买点类型为空，将添加默认类型")
            config.add_bi_buy_target_type("1")
            config.add_bi_buy_target_type("2")
            config.add_bi_buy_target_type("3a")

        if not config.has_seg_buy_target_types:
            print("警告: 段级别买点类型为空，将添加默认类型")
            config.add_seg_buy_target_type("1")
            config.add_seg_buy_target_type("2")
            config.add_seg_buy_target_type("3a")

        return config
    except Exception as e:
        print("配置加载失败: {}".format(e))
        return None


def load_config_or_default(config_path: str) -> ChanConfig:
    if Path(config_path).exists():
        return load_config(config_path) or ChanConfig.default()
    else:
        print("配置文件不存在: {}".format(config_path))
        return ChanConfig.default()


def load_kline_data(file_path: str, limit: int) -> list:
    """加载CSV格式的K线数据"""
    from datetime import datetime, timezone
    import csv

    data = []
    with open(file_path, "r") as f:
        reader = csv.reader(f)
        next(reader)  # skip header
        for idx, row in enumerate(reader):
            if limit > 0 and idx >= limit:
                break
            if len(row) < 5:
                continue
            dt = datetime.strptime(row[0], "%Y-%m-%d %H:%M:%S").replace(tzinfo=timezone.utc)
            ts_ms = int(dt.timestamp() * 1000)
            open_price = float(row[1])
            high = float(row[2])
            low = float(row[3])
            close = float(row[4])
            data.append((ts_ms, open_price, high, low, close))
    return data


def combo_priority(key: str) -> int:
    if "T2" in key and "T3B" in key:
        return 1
    elif "T2S" in key and "T3B" in key:
        return 2
    return 3


BSP_ORDER = ["1", "1p", "2", "2s", "3a", "3b"]
BSP_LABEL = {"1": "T1", "1p": "T1P", "2": "T2", "2s": "T2S", "3a": "T3A", "3b": "T3B"}


def summarize_bsp_infos(label: str, infos: list):
    """打印买卖点汇总统计"""
    if not infos:
        return

    print("{}买卖点统计:".format(label))

    total_buy = 0
    total_sell = 0
    multi_type_points = set()
    multi_type_combinations = {}
    type_stats = {}

    for info in infos:
        if len(info.types) > 1:
            multi_type_points.add(info.element)

            sorted_types = sorted(info.types)
            combo_key = "[{}]".format(", ".join(sorted_types))
            multi_type_combinations[combo_key] = multi_type_combinations.get(combo_key, 0) + 1

    for info in infos:
        for bs_type in info.types:
            if bs_type not in type_stats:
                type_stats[bs_type] = [0, 0]
            if info.is_buy:
                type_stats[bs_type][0] += 1
                total_buy += 1
            else:
                type_stats[bs_type][1] += 1
                total_sell += 1

    for bs_type in BSP_ORDER:
        if bs_type in type_stats:
            buy_count, sell_count = type_stats[bs_type]
            if buy_count + sell_count == 0:
                continue
            display = BSP_LABEL.get(bs_type, bs_type)
            print("  {}: 总数={}, 买={}, 卖={}".format(display, buy_count + sell_count, buy_count, sell_count))

    if multi_type_combinations:
        print("  多类型买卖点组合:")
        combo_pairs = sorted(multi_type_combinations.items(), key=lambda x: combo_priority(x[0]))
        for combination, count in combo_pairs:
            print("    {}: {}".format(combination, count))
        total_multi_count = sum(multi_type_combinations.values())
        print("  多类型买卖点组合总数: {}".format(total_multi_count))

    print("  多类型买卖点: {}".format(len(multi_type_points)))
    print("  总计: 买点={}, 卖点={}, 总数={}".format(total_buy, total_sell, len(infos)))


def print_component_stats(engine: ChanEngine, elapsed: float):
    """打印组件统计信息"""
    print("===== 缠论组件统计 =====")
    print("总K线数量: {}".format(engine.klu_count()))
    print("合并K线数量: {}".format(engine.klc_count()))
    print("笔数量: {}".format(engine.bi_count()))
    print("线段数量: {}".format(engine.seg_count()))
    print("买卖点数量: {}".format(engine.bi_bsp_count()))
    print("处理总时间: {:.2f}秒".format(elapsed))
    print("处理速度: {:.0f} K线/秒".format(engine.klu_count() / elapsed))
    print("========================")

    bbs_infos = engine.bi_bsp_infos
    summarize_bsp_infos("笔", bbs_infos)
    sbs_infos = engine.seg_bsp_infos
    summarize_bsp_infos("线段", sbs_infos)


def main():
    print("缠论性能测试程序启动...")

    input_path = "test_data/klu_1m.csv"
    config_path = "test_data/chan_config.toml"
    limit = 100000
    show_progress = False

    args = sys.argv[1:]
    i = 0
    while i < len(args):
        if args[i] == "--input":
            i += 1
            if i < len(args):
                input_path = args[i]
        elif args[i] == "--limit":
            i += 1
            if i < len(args):
                limit = int(args[i])
        elif args[i] == "--progress":
            show_progress = True
        i += 1

    kl_input_path = get_data_path(input_path)
    print("加载K线数据: {}".format(kl_input_path))
    kl_data = load_kline_data(kl_input_path, limit)
    print("已加载 {} 条K线数据".format(len(kl_data)))

    config = load_config_or_default(get_data_path(config_path))
    print_config_details(config)

    engine = ChanEngine(config)
    freq = CFreq.parse("1m")

    show_progress = show_progress or bool(__import__("os").environ.get("PERF_TEST_PROGRESS"))

    start_time = time.time()

    for i, (ts_ms, open_price, high, low, close) in enumerate(kl_data):
        engine.on_bar(i, freq, ts_ms, open_price, high, low, close)

        if show_progress and (i + 1) % 5000 == 0:
            print("  已处理 {}/{}...".format(i + 1, len(kl_data)))

    elapsed = time.time() - start_time

    print_component_stats(engine, elapsed)


if __name__ == "__main__":
    main()
