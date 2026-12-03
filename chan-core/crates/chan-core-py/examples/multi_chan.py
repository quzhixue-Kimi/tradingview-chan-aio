"""示例：构建并运行多通道引擎"""
import csv
import sys
import time
from datetime import datetime, timezone
from pathlib import Path

from chan_core_py import *

# 获取数据路径
def get_data_path(relative_path: str) -> str:
    path = Path(relative_path)
    if path.exists():
        return str(path)
    alt = Path(__file__).parent.parent.parent.parent / relative_path
    if alt.exists():
        return str(alt)
    alt2 = Path(__file__).parent.parent.parent / relative_path
    return str(alt2)


# 打印配置详情
def print_config_details(config: ChanConfig):
    print()
    print("===== 缠论配置详情 =====")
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

    print("【买卖点配置 - 段级别】")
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


def load_config() -> ChanConfig:
    config_path = get_data_path("test_data/chan_config.toml")
    print("尝试加载配置文件: {}".format(config_path))

    if Path(config_path).exists():
        config = ChanConfig.from_path(config_path)
        print("配置加载成功")
    else:
        print("配置文件不存在: {}".format(config_path))
        sys.exit(1)

    print_config_details(config)
    return config


def load_kline_data(file_path: str) -> list:
    data = []
    with open(file_path, "r") as f:
        reader = csv.reader(f)
        next(reader)  # skip header
        for row in reader:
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


BSP_ORDER = ["1", "1p", "2", "2s", "3a", "3b"]
BSP_LABEL = {"1": "T1", "1p": "T1P", "2": "T2", "2s": "T2S", "3a": "T3A", "3b": "T3B"}


def combo_priority(key: str) -> int:
    if "2" in key and "3b" in key and "2s" not in key:
        return 1
    elif "2s" in key and "3b" in key:
        return 2
    return 3


def print_bsp_stats(label: str, bsps: list):
    if not bsps:
        return

    print()
    print("{}买卖点统计:".format(label))

    actual_buy = 0
    actual_sell = 0
    type_stats = {}
    multi_type_points = {}

    for bsp in bsps:
        if bsp.is_buy:
            actual_buy += 1
        else:
            actual_sell += 1

    for bsp in bsps:
        is_buy = bsp.is_buy
        types = list(bsp.types)

        if len(types) > 1:
            sorted_types = sorted(types)
            type_key = str(sorted_types)
            multi_type_points[type_key] = multi_type_points.get(type_key, 0) + 1

        for bs_type in types:
            if bs_type not in type_stats:
                type_stats[bs_type] = [0, 0]
            if is_buy:
                type_stats[bs_type][0] += 1
            else:
                type_stats[bs_type][1] += 1

    for bs_type in BSP_ORDER:
        if bs_type in type_stats:
            buy_count, sell_count = type_stats[bs_type]
            display_label = BSP_LABEL.get(bs_type, bs_type)
            print("  {}: 总数={}, 买={}, 卖={}".format(
                display_label, buy_count + sell_count, buy_count, sell_count
            ))

    if multi_type_points:
        print("  多类型买卖点组合:")
        combo_pairs = sorted(multi_type_points.items(), key=lambda x: combo_priority(x[0]))
        for types_str, count in combo_pairs:
            print("    {}: {}".format(types_str, count))
        print("  多类型买卖点总数: {}".format(sum(multi_type_points.values())))

    print()
    print("{}买卖点总计: 买点={}, 卖点={}, 总数={}".format(
        label, actual_buy, actual_sell, len(bsps)
    ))


def print_component_stats(view: EngineView):
    freq = view.freq
    ctx = view.context
    freq_str = str(freq).upper()

    print()
    print("=====[{}]-缠论组件统计:  =====".format(freq_str))
    print("总K线数量: {}".format(ctx.klu_count))
    print("合并K线数量: {}".format(ctx.klc_count))
    print("笔数量: {}".format(ctx.bi_count))
    print("线段数量: {}".format(ctx.seg_count))
    print("中枢数量: {}".format(ctx.zs_count))
    print("买卖点数量: {}".format(view.bi_bsp_count))
    print("线段的线段数量: {}".format(ctx.segs_seg_count))
    print("线段中枢数量: {}".format(ctx.seg_zs_count))
    print("线段买卖点数量: {}".format(view.seg_bsp_count))
    print("========================")

    print_bsp_stats("笔", view.bi_bsps)
    print_bsp_stats("线段", view.seg_bsps)


def print_config_info(config: ChanConfig):
    print("=== 配置信息 ===")
    print("买卖点配置:")
    print("  买点BSP1仅多笔中枢: {}".format(config.bsp1_only_multibi_zs))
    print("  买点背离率: {}".format(config.divergence_rate))
    print("  买点MACD算法: {}".format(config.macd_algo))
    print("  买点最小中枢数: {}".format(config.min_zs_cnt))
    print("  买点最大二买率: {}".format(config.max_bs2_rate))

    print("线段买卖点配置:")
    print("  线段买点BSP1仅多笔中枢: {}".format(config.bsp1_only_multibi_zs))
    print("  线段买点背离率: {}".format(config.divergence_rate))
    print("  线段买点MACD算法: {}".format(config.macd_algo))
    print("  线段买点最小中枢数: {}".format(config.min_zs_cnt))
    print("  线段买点最大二买率: {}".format(config.max_bs2_rate))

    print("全局配置:")
    print("  触发步骤: {}".format(config.trigger_step))
    print("  跳过步骤: {}".format(config.skip_step))
    print("  K线数据检查: {}".format(config.kl_data_check))
    print("  最大K线错位计数: {}".format(config.max_kl_misalign_cnt))
    print("  最大K线不一致计数: {}".format(config.max_kl_inconsistent_cnt))
    print("  自动跳过非法子级别: {}".format(config.auto_skip_illegal_sub_lv))

    print("MACD配置:")
    print("  快线周期: {}".format(config.macd_fast))
    print("  慢线周期: {}".format(config.macd_slow))
    print("  信号线周期: {}".format(config.macd_signal))


def main():
    import argparse
    parser = argparse.ArgumentParser()
    parser.add_argument("--limit", type=int, default=0)
    args, _ = parser.parse_known_args()

    print("多周期缠论分析程序启动...")

    kl_input_path = get_data_path("test_data/klu_1m.csv")
    print("加载K线数据: {}".format(kl_input_path))
    kl_data = load_kline_data(kl_input_path)
    if args.limit > 0:
        kl_data = kl_data[:args.limit]
    print("已加载 {} 条K线数据".format(len(kl_data)))

    config = load_config()
    print_config_info(config)

    lv_list = CFreq.from_str_list("1m,3m,5m,15m,30m,1h,4h,1d,1w")
    base_freq = CFreq.parse("1m")

    multi = CMultiChan(lv_list, base_freq=base_freq, config=config)

    start_time = time.time()

    error_count = 0
    max_errors = 10

    for i, (ts_ms, open_price, high, low, close) in enumerate(kl_data):
        dt = datetime.fromtimestamp(ts_ms / 1000.0, tz=timezone.utc)
        bar = BarData(dt, open_price, high, low, close, 0.0)

        try:
            multi.push_bar(bar)
        except Exception as e:
            error_count += 1
            print("处理第 {} 条K线时出错: {}".format(i, e))
            if error_count >= max_errors:
                print("错误过多，停止处理")
                break

        if (i + 1) % 1000 == 0:
            print("  已处理 {}/{}...".format(i + 1, len(kl_data)))

    elapsed = time.time() - start_time

    print()
    print("===== 多周期缠论统计 =====")
    print("处理总时间: {:.2f}秒".format(elapsed))

    freqs = [str(v.freq) for v in multi.iter_views()]
    print("分析周期: {}".format(", ".join(freqs)))

    for view in multi.iter_views():
        print_component_stats(view)

    print("========================")


if __name__ == "__main__":
    main()
