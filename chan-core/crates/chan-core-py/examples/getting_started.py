"""示例：5分钟上手的最小多周期入口"""
from chan_core_py import *
from datetime import datetime, timezone


def main():
    freqs = CFreq.from_str_list("1m,5m,15m")
    base_freq = freqs[0]

    builder = CMultiChan.builder(base_freq)
    builder.with_shared_config(freqs, ChanConfig.default())
    multi = builder.build()

    for minute in range(5):
        dt = datetime(2024, 10, 1, 9, minute, 0, tzinfo=timezone.utc)
        close = 1.0 + minute * 0.02
        bar = BarData(dt, close - 0.01, close + 0.02, close - 0.03, close, 0.0)
        multi.push_bar(bar)

    for view in multi.iter_views():
        ctx = view.context
        print(
            "{} -> KLU={}, BI={}, SEG={}".format(
                view.freq,
                ctx.klu_count,
                ctx.bi_count,
                ctx.seg_count,
            )
        )


if __name__ == "__main__":
    main()
