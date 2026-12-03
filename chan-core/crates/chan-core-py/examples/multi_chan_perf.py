"""示例：多通道性能测试脚本"""
import sys
import time
from pathlib import Path
from datetime import datetime
from typing import Optional

from chan_core_py import *


def data_path(relative: str) -> str:
    """拼接示例数据路径"""
    # try workspace root first, then relative
    for base in [
        Path(__file__).parent.parent.parent.parent,
        Path(__file__).parent.parent.parent,
        Path.cwd(),
    ]:
        p = base / relative
        if p.exists():
            return str(p)
    return relative


def load_config(path: str) -> ChanConfig:
    """加载配置文件（不存在时使用默认配置）"""
    if Path(path).exists():
        return ChanConfig.from_path(path)
    return ChanConfig.default()


def load_bars(csv_path: str) -> list:
    """读取CSV数据并生成BarData序列"""
    import csv

    bars = []
    with open(csv_path, "r") as f:
        reader = csv.reader(f)
        next(reader)  # skip header
        for row in reader:
            if len(row) < 5:
                continue
            dt = datetime.strptime(row[0], "%Y-%m-%d %H:%M:%S").replace(
                tzinfo=__import__("datetime").timezone.utc
            )
            bar = BarData(
                dt,
                float(row[1]),
                float(row[2]),
                float(row[3]),
                float(row[4]),
                0.0,
            )
            bars.append(bar)
    return bars


def main():
    csv_path = data_path("test_data/klu_1m.csv")
    config_path = data_path("test_data/chan_config.toml")

    base_config = load_config(config_path)

    limit: Optional[int] = None
    auto_snapshot = True
    args = sys.argv[1:]
    i = 0
    while i < len(args):
        arg = args[i]
        if arg == "--limit":
            i += 1
            if i < len(args):
                parsed = int(args[i])
                if parsed > 0:
                    limit = parsed
        elif arg == "--disable-snapshot":
            auto_snapshot = False
        elif arg == "--auto-snapshot":
            i += 1
            if i < len(args):
                auto_snapshot = args[i].lower() == "true"
        i += 1

    freqs_str = ["1m", "3m", "5m", "15m", "30m", "1h"]
    levels = [CFreq.parse(f) for f in freqs_str]
    base_freq = min(levels, key=lambda f: f.seconds)

    builder = CMultiChan.builder(base_freq)
    builder.with_shared_config(levels, base_config)
    builder.with_auto_snapshot(auto_snapshot)
    multi = builder.build()

    print("自动快照: {}".format(auto_snapshot))

    bars = load_bars(csv_path)
    if limit is not None and len(bars) > limit:
        bars = bars[:limit]
    if not bars:
        print("输入数据为空，无法测试")
        return
    print("开始测试")
    start = time.time()
    for bar in bars:
        multi.push_bar(bar)
    elapsed = time.time() - start
    print("测试结果")
    rate = len(bars) / elapsed

    print("处理总时间: {:.4f} 秒".format(elapsed))
    print("处理速度: {:.0f} K线/秒".format(rate))

    print("\n各周期统计:")
    for view in multi.iter_views():
        freq = view.freq
        ctx = view.context
        print(
            "  {} -> KLUs: {}, KLCs: {}, Bis: {}, Segs: {}, ZS: {}".format(
                freq,
                ctx.klu_count,
                ctx.klc_count,
                ctx.bi_count,
                ctx.seg_count,
                ctx.zs_count,
            )
        )


if __name__ == "__main__":
    main()
