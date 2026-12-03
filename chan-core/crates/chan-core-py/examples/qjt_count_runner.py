"""区间套统计示例：使用CMultiChan统计指定年份（日线+60m）区间套个数"""
import argparse
import csv
import json
import sys
from datetime import datetime, timezone
from pathlib import Path

from chan_core_py import *


def load_bars(path: str) -> list:
    """读取输入CSV为K线序列"""
    bars = []
    with open(path, "r") as f:
        reader = csv.reader(f)
        next(reader)  # skip header
        for row in reader:
            if len(row) < 5:
                continue
            dt = datetime.strptime(row[0], "%Y-%m-%d %H:%M:%S").replace(tzinfo=timezone.utc)
            vol = float(row[5]) if len(row) > 5 else 0.0
            bar = BarData(dt, float(row[1]), float(row[2]), float(row[3]), float(row[4]), vol)
            bars.append(bar)
    return bars


def bsp_types_to_label(types: list) -> str:
    """将BSP类型列表转成标签字符串（如1,2,3a）"""
    return ",".join(types)


def generate_synthetic_60m_bars(year: int, count: int) -> list:
    """生成合成60m K线数据用于演示"""
    from datetime import timedelta

    bars = []
    base = datetime(year, 1, 1, 0, 0, 0, tzinfo=timezone.utc)
    price = 50000.0

    for i in range(count):
        dt = base + timedelta(hours=i)
        open_price = price
        close_price = price + (i % 13.0 - 6.0) * 10.0
        high_price = max(open_price, close_price) + 50.0
        low_price = min(open_price, close_price) - 50.0
        volume = 100.0 + abs(i % 20.0) * 50.0

        bars.append(BarData(dt, open_price, high_price, low_price, close_price, volume))
        price = close_price
    return bars


def main():
    parser = argparse.ArgumentParser(description="统计指定年份（1d + 60m）区间套数量")
    parser.add_argument("--input", default="/tmp/btcusdt_60m_2025_for_rust.csv", help="输入60m CSV路径")
    parser.add_argument("--year", type=int, default=2025, help="统计年份")
    parser.add_argument("--out-hits", default="/tmp/qjt_rust_hits_2025.jsonl", help="明细输出JSONL路径")
    parser.add_argument("--out-summary", default="/tmp/qjt_rust_summary_2025.json", help="汇总输出JSON路径")
    args = parser.parse_args()

    input_path = Path(args.input)
    if input_path.exists():
        bars = load_bars(str(input_path))
        csv_label = str(input_path)
    else:
        print("CSV 未找到: {}".format(args.input), file=sys.stderr)
        print("正在生成合成60m数据用于演示...", file=sys.stderr)
        bars = generate_synthetic_60m_bars(args.year, 365 * 24)
        csv_label = "(synthetic)"

    freq_day = CFreq.parse("1d")
    freq_60m = CFreq.parse("60m")

    config = ChanConfig.default()
    multi = CMultiChan([freq_day, freq_60m], base_freq=freq_60m, config=config)

    for bar in bars:
        multi.push_bar(bar)

    # Get day and 60m views
    day_view = multi.view(freq_day)
    sub_view = multi.view(freq_60m)

    if day_view is None or sub_view is None:
        print("无法获取视图", file=sys.stderr)
        return

    # Get KLU data
    day_candles = multi.get_candle_dicts_for(freq_day)
    sub_candles = multi.get_candle_dicts_for(freq_60m)

    day_bsps = day_view.bi_bsps
    sub_bsps = sub_view.bi_bsps

    freq_day_seconds = freq_day.seconds

    hits = []
    for parent_bsp in day_bsps:
        parent_klu_idx = parent_bsp.klu_idx
        if parent_klu_idx >= len(day_candles):
            continue

        parent_klu = day_candles[parent_klu_idx]
        parent_ts_ms = parent_klu["ts"]
        parent_dt = datetime.fromtimestamp(parent_ts_ms / 1000.0, tz=timezone.utc)

        if parent_dt.year != args.year:
            continue

        parent_start_ms = parent_ts_ms
        parent_end_ms = parent_ts_ms + freq_day_seconds * 1000

        for sub_bsp in sub_bsps:
            if sub_bsp.klu_idx >= len(sub_candles):
                continue
            if "1" not in sub_bsp.types:  # T1
                continue

            sub_klu = sub_candles[sub_bsp.klu_idx]
            if sub_klu["ts"] < parent_start_ms or sub_klu["ts"] >= parent_end_ms:
                continue

            sub_dt = datetime.fromtimestamp(sub_klu["ts"] / 1000.0, tz=timezone.utc)

            hits.append({
                "day_time": parent_dt.strftime("%Y/%m/%d"),
                "day_klu_idx": parent_klu_idx,
                "parent_bsp_type": bsp_types_to_label(parent_bsp.types),
                "is_buy": parent_bsp.is_buy,
                "sub_bsp_type": bsp_types_to_label(sub_bsp.types),
                "sub_klu_idx": sub_bsp.klu_idx,
                "sub_time": sub_dt.strftime("%Y/%m/%d %H:%M"),
                "target_klc_idx": 0,
                "price": sub_klu["open"],
            })

    # Write hits
    with open(args.out_hits, "w") as f:
        for item in hits:
            f.write(json.dumps(item, ensure_ascii=False) + "\n")

    summary = {
        "input_csv": csv_label,
        "year": args.year,
        "bar_count": len(bars),
        "qjt_count": len(hits),
        "rust_hits_jsonl": str(args.out_hits),
    }
    summary_text = json.dumps(summary, indent=2)
    with open(args.out_summary, "w") as f:
        f.write(summary_text)
    print(summary_text)


if __name__ == "__main__":
    main()
