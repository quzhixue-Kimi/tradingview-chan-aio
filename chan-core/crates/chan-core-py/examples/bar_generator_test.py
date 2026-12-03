"""示例：测试bar生成与合并逻辑"""
import sys
from collections import defaultdict
from datetime import datetime, timedelta, timezone

from chan_core_py import *


def generate_1min_bars(start_time: datetime, count: int) -> list:
    """生成连续的1分钟K线测试数据"""
    bars = []
    time = start_time
    price = 100.0

    for i in range(count):
        open_price = price
        close_price = open_price + (i % 5.0 - 2.0)
        high_price = max(open_price, close_price) + 1.0
        low_price = min(open_price, close_price) - 1.0
        volume = 100.0 + (i % 10.0) * 10.0

        bars.append(BarData(time, open_price, high_price, low_price, close_price, volume))

        price = close_price
        time += timedelta(minutes=1)

    return bars


def generate_discontinuous_1min_bars(
    start_time: datetime, count: int, gap_pattern: list
) -> list:
    """生成不连续的1分钟K线测试数据（插入缺口）"""
    bars = []
    time = start_time
    price = 100.0
    i = 0

    while len(bars) < count:
        if gap_pattern and i % len(gap_pattern) == 0:
            gap = gap_pattern[i % len(gap_pattern)]
            time += timedelta(minutes=gap)
            i += 1
            continue

        open_price = price
        close_price = open_price + (i % 5.0 - 2.0)
        high_price = max(open_price, close_price) + 1.0
        low_price = min(open_price, close_price) - 1.0
        volume = 100.0 + (i % 10.0) * 10.0

        bars.append(BarData(time, open_price, high_price, low_price, close_price, volume))

        price = close_price
        time += timedelta(minutes=1)
        i += 1

    return bars


def verify_bar_timestamps(output_bars: list, freq: CFreq) -> bool:
    """验证生成的K线时间点是否符合周期整点要求"""
    if not output_bars:
        print("没有生成任何K线数据!")
        return False

    freq_seconds = freq.seconds

    for i, bar in enumerate(output_bars):
        expected_start = freq_start_time(bar.dt, freq)

        if bar.dt != expected_start:
            print(
                "K线 #{} 时间戳不是整点时间! 实际: {}, 应为: {}".format(
                    i, bar.dt, expected_start
                )
            )
            return False

        if i > 0:
            prev_bar = output_bars[i - 1]
            expected_diff = int((bar.dt - prev_bar.dt).total_seconds())

            if expected_diff % freq_seconds != 0:
                print(
                    "K线 #{} 和 K线 #{} 的时间间隔不正确! 间隔: {}秒, 应为{}秒的整数倍".format(
                        i - 1, i, expected_diff, freq_seconds
                    )
                )
                return False

    return True


def verify_bar_data(input_bars: list, output_bars: list, freq: CFreq) -> bool:
    """验证合成K线的OHLC/成交量是否正确"""
    if not output_bars:
        print("没有生成任何K线数据!")
        return False

    if not verify_bar_timestamps(output_bars, freq):
        return False

    grouped_bars = defaultdict(list)
    for bar in input_bars:
        period_start = freq_start_time(bar.dt, freq)
        grouped_bars[period_start].append(bar)

    for output_bar in output_bars:
        key = output_bar.dt
        if key in grouped_bars:
            period_bars = grouped_bars[key]

            expected_open = period_bars[0].open
            expected_close = period_bars[-1].close
            expected_high = max(b.high for b in period_bars)
            expected_low = min(b.low for b in period_bars)
            expected_volume = sum(b.volume for b in period_bars)

            if abs(output_bar.open - expected_open) > 0.0001:
                print(
                    "K线 {} 开盘价不匹配! 期望: {}, 实际: {}".format(
                        output_bar.dt, expected_open, output_bar.open
                    )
                )
                return False
            if abs(output_bar.close - expected_close) > 0.0001:
                print(
                    "K线 {} 收盘价不匹配! 期望: {}, 实际: {}".format(
                        output_bar.dt, expected_close, output_bar.close
                    )
                )
                return False
            if abs(output_bar.high - expected_high) > 0.0001:
                print(
                    "K线 {} 最高价不匹配! 期望: {}, 实际: {}".format(
                        output_bar.dt, expected_high, output_bar.high
                    )
                )
                return False
            if abs(output_bar.low - expected_low) > 0.0001:
                print(
                    "K线 {} 最低价不匹配! 期望: {}, 实际: {}".format(
                        output_bar.dt, expected_low, output_bar.low
                    )
                )
                return False
            if abs(output_bar.volume - expected_volume) > 0.0001:
                print(
                    "K线 {} 成交量不匹配! 期望: {}, 实际: {}".format(
                        output_bar.dt, expected_volume, output_bar.volume
                    )
                )
                return False
        else:
            print("找不到对应于时间 {} 的输入K线!".format(output_bar.dt))
            return False

    return True


def test_continuous_generation(freq_str: str):
    """测试从连续的1分钟K线生成指定周期的K线"""
    target_freq = CFreq.parse(freq_str)
    base_freq = CFreq.parse("1m")

    print("\n测试从连续的1分钟K线生成{}K线...".format(freq_str))

    if freq_str == "1w":
        start_time = datetime(2023, 1, 2, 0, 0, 0, tzinfo=timezone.utc)
    else:
        start_time = datetime(2023, 1, 1, 0, 0, 0, tzinfo=timezone.utc)

    minutes_map = {
        "3m": 30,
        "15m": 150,
        "1h": 600,
        "4h": 2400,
        "1d": 14400,
        "1w": 100800,
    }
    minutes = minutes_map.get(freq_str, 600)

    input_bars = generate_1min_bars(start_time, minutes)

    bar_generator = BarGenerator(base_freq, target_freq)

    output_bars = []
    for bar in input_bars:
        new_bar = bar_generator.update(bar)
        if new_bar is not None:
            output_bars.append(new_bar)

    if verify_bar_data(input_bars, output_bars, target_freq):
        print(
            "{}K线生成测试通过! 共生成{}个K线".format(freq_str, len(output_bars))
        )
    else:
        print("{}K线生成测试失败!".format(freq_str))


def test_discontinuous_generation(freq_str: str):
    """测试从不连续的1分钟K线生成指定周期的K线"""
    target_freq = CFreq.parse(freq_str)
    base_freq = CFreq.parse("1m")

    print("\n测试从不连续的1分钟K线生成{}K线...".format(freq_str))

    if freq_str == "1w":
        start_time = datetime(2023, 1, 2, 0, 0, 0, tzinfo=timezone.utc)
    else:
        start_time = datetime(2023, 1, 1, 0, 0, 0, tzinfo=timezone.utc)

    minutes_map = {
        "3m": 30,
        "15m": 150,
        "1h": 600,
        "4h": 2400,
        "1d": 14400,
        "1w": 100800,
    }
    minutes = minutes_map.get(freq_str, 600)

    gap_pattern = [1, 2]
    input_bars = generate_discontinuous_1min_bars(start_time, minutes, gap_pattern)

    print(
        "生成了{}条不连续的1分钟K线，时间点示例:".format(len(input_bars))
    )

    bar_generator = BarGenerator(base_freq, target_freq)

    output_bars = []
    for bar in input_bars:
        new_bar = bar_generator.update(bar)
        if new_bar is not None:
            output_bars.append(new_bar)

    if verify_bar_data(input_bars, output_bars, target_freq):
        print(
            "不连续数据的{}K线生成测试通过! 共生成{}个K线".format(
                freq_str, len(output_bars)
            )
        )
    else:
        print("不连续数据的{}K线生成测试失败!".format(freq_str))


def test_odd_start_time_generation(freq_str: str):
    """测试从非整点开始的1分钟K线生成指定周期的K线"""
    target_freq = CFreq.parse(freq_str)
    base_freq = CFreq.parse("1m")

    print("\n测试从非整点开始的1分钟K线生成{}K线...".format(freq_str))

    if freq_str == "1d":
        odd_start_time = datetime(2023, 1, 1, 23, 59, 0, tzinfo=timezone.utc)
    elif freq_str == "1w":
        odd_start_time = datetime(2023, 1, 1, 0, 59, 0, tzinfo=timezone.utc)
    else:
        odd_start_time = datetime(2023, 1, 1, 0, 59, 0, tzinfo=timezone.utc)

    freq_minutes_map = {"1d": 1440, "1w": 10080}
    freq_minutes = freq_minutes_map.get(freq_str, target_freq.seconds // 60)

    minutes = int(freq_minutes * 10)

    input_bars = generate_1min_bars(odd_start_time, minutes)

    bar_generator = BarGenerator(base_freq, target_freq)

    output_bars = []
    for bar in input_bars:
        new_bar = bar_generator.update(bar)
        if new_bar is not None:
            output_bars.append(new_bar)

    if freq_str in ("1d", "1w"):
        print("验证{}K线的时间对齐:".format(freq_str))
        for i, bar in enumerate(output_bars[:5]):
            if freq_str == "1d":
                if bar.dt.hour != 0 or bar.dt.minute != 0 or bar.dt.second != 0:
                    print(
                        "错误: 日K线 #{} 时间 {} 不是00:00:00!".format(i, bar.dt)
                    )
                else:
                    print(
                        "日K线 #{} 时间 {} 正确对齐到00:00:00".format(i, bar.dt)
                    )
            elif freq_str == "1w":
                if bar.dt.weekday() != 0 or bar.dt.hour != 0 or bar.dt.minute != 0 or bar.dt.second != 0:
                    print(
                        "错误: 周K线 #{} 时间 {} 不是周一00:00:00!".format(i, bar.dt)
                    )
                else:
                    print(
                        "周K线 #{} 时间 {} 正确对齐到周一00:00:00".format(i, bar.dt)
                    )

    if verify_bar_timestamps(output_bars, target_freq):
        print(
            "从非整点开始的{}K线时间点正确! 共生成{}个K线".format(
                freq_str, len(output_bars)
            )
        )
    else:
        print("从非整点开始的{}K线时间点测试失败!".format(freq_str))
        return

    if verify_bar_data(input_bars, output_bars, target_freq):
        print("从非整点开始的{}K线生成测试通过!".format(freq_str))
    else:
        print("从非整点开始的{}K线生成测试失败!".format(freq_str))


def main():
    print("开始测试K线生成器的准点生成功能...")
    print("=" * 47)

    test_freqs = ["3m", "15m", "1h", "4h", "1d", "1w"]

    for freq in test_freqs:
        test_continuous_generation(freq)
        print("-" * 47)

        test_discontinuous_generation(freq)
        print("-" * 47)

        test_odd_start_time_generation(freq)
        print("=" * 47)

    print("测试完成!")


if __name__ == "__main__":
    main()
