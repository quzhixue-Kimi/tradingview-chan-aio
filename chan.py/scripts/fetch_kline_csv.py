#!/usr/bin/env python3
"""Fetch K‑line data from yfinance and write CSV files.

与生产环境 chan_api_server.py 保持一致，使用 ticker.history() 而非 yf.download()，
避免 timezone 问题。每个 interval 独立 try/except，失败只跳过该 interval。
"""

import argparse
import logging
import sys
import time
from datetime import datetime, timedelta
from pathlib import Path
from typing import List, Optional, Set

try:
    import pandas as pd
except ImportError as e:
    raise ImportError("pandas is required. Install via: pip install pandas") from e
import yfinance as yf


def _normalize_columns(df: pd.DataFrame) -> pd.DataFrame:
    """与 chan_api_server.py 完全一致"""
    rename_map = {}
    for col in df.columns:
        raw = str(col).strip()
        key = raw.lower()
        if raw in ["日期"] or key in ["time", "date", "datetime", "timestamp", "dt"]:
            rename_map[col] = "time"
        elif raw in ["开盘"] or key == "open":
            rename_map[col] = "open"
        elif raw in ["最高"] or key == "high":
            rename_map[col] = "high"
        elif raw in ["最低"] or key == "low":
            rename_map[col] = "low"
        elif raw in ["收盘"] or key == "close":
            rename_map[col] = "close"
        elif raw in ["成交量"] or key in ["volume", "vol"]:
            rename_map[col] = "volume"
    df = df.rename(columns=rename_map)
    required = ["time", "open", "high", "low", "close"]
    missing = [c for c in required if c not in df.columns]
    if missing:
        raise ValueError(
            f"missing columns after normalize: {missing}, raw columns={list(df.columns)}"
        )
    if "volume" not in df.columns:
        df["volume"] = 0.0
    df["time"] = pd.to_datetime(df["time"], errors="coerce")
    df = (
        df.dropna(subset=["time"])
        .sort_values("time")
        .drop_duplicates(subset=["time"])
        .reset_index(drop=True)
    )
    for c in ["open", "high", "low", "close", "volume"]:
        df[c] = pd.to_numeric(df[c], errors="coerce")
    df = df.dropna(subset=["open", "high", "low", "close"]).reset_index(drop=True)
    if df.empty:
        raise ValueError("normalized dataframe is empty")
    # 与 production 代码一致：如果有时区则移除，不做转换
    if getattr(df["time"].dt, "tz", None) is not None:
        df["time"] = df["time"].dt.tz_localize(None)
    return df[["time", "open", "high", "low", "close", "volume"]]


def _save_csv(df: pd.DataFrame, path: Path) -> None:
    out = df.copy()
    out["time"] = pd.to_datetime(out["time"]).dt.strftime("%Y-%m-%d %H:%M:%S")
    out.to_csv(path, index=False, encoding="utf-8-sig")


def _today_str() -> str:
    return datetime.now().strftime("%Y-%m-%d")


def fetch_daily_from_yfinance(code: str) -> pd.DataFrame:
    ticker = yf.Ticker(code.upper())
    start_date = (datetime.now() - timedelta(days=365 * 20 + 30)).strftime("%Y-%m-%d")
    df = ticker.history(start=start_date, interval="1d", auto_adjust=False, actions=False)
    if df is None or df.empty:
        raise ValueError(f"empty daily data for {code}")
    df = df.reset_index()
    if "Date" in df.columns:
        df = df.rename(columns={"Date": "time"})
    elif "Datetime" in df.columns:
        df = df.rename(columns={"Datetime": "time"})
    df = df.rename(columns={"Open": "open", "High": "high", "Low": "low", "Close": "close", "Volume": "volume"})
    return _normalize_columns(df)


def fetch_60m_from_yfinance(code: str) -> pd.DataFrame:
    ticker = yf.Ticker(code.upper())
    df = ticker.history(period="730d", interval="60m", auto_adjust=False, actions=False)
    if df is None or df.empty:
        raise ValueError(f"empty 60m data for {code}")
    df = df.reset_index()
    if "Datetime" in df.columns:
        df = df.rename(columns={"Datetime": "time"})
    elif "Date" in df.columns:
        df = df.rename(columns={"Date": "time"})
    df = df.rename(columns={"Open": "open", "High": "high", "Low": "low", "Close": "close", "Volume": "volume"})
    return _normalize_columns(df)


def fetch_30m_from_yfinance(code: str) -> pd.DataFrame:
    ticker = yf.Ticker(code.upper())
    df = ticker.history(period="60d", interval="30m", auto_adjust=False, actions=False)
    if df is None or df.empty:
        raise ValueError(f"empty 30m data for {code}")
    df = df.reset_index()
    if "Datetime" in df.columns:
        df = df.rename(columns={"Datetime": "time"})
    elif "Date" in df.columns:
        df = df.rename(columns={"Date": "time"})
    df = df.rename(columns={"Open": "open", "High": "high", "Low": "low", "Close": "close", "Volume": "volume"})
    return _normalize_columns(df)


def fetch_15m_from_yfinance(code: str) -> pd.DataFrame:
    ticker = yf.Ticker(code.upper())
    df = ticker.history(period="60d", interval="15m", auto_adjust=False, actions=False)
    if df is None or df.empty:
        raise ValueError(f"empty 15m data for {code}")
    df = df.reset_index()
    if "Datetime" in df.columns:
        df = df.rename(columns={"Datetime": "time"})
    elif "Date" in df.columns:
        df = df.rename(columns={"Date": "time"})
    df = df.rename(columns={"Open": "open", "High": "high", "Low": "low", "Close": "close", "Volume": "volume"})
    return _normalize_columns(df)


def fetch_5m_from_yfinance(code: str) -> pd.DataFrame:
    ticker = yf.Ticker(code.upper())
    df = ticker.history(period="60d", interval="5m", auto_adjust=False, actions=False)
    if df is None or df.empty:
        raise ValueError(f"empty 5m data for {code}")
    df = df.reset_index()
    if "Datetime" in df.columns:
        df = df.rename(columns={"Datetime": "time"})
    elif "Date" in df.columns:
        df = df.rename(columns={"Date": "time"})
    df = df.rename(columns={"Open": "open", "High": "high", "Low": "low", "Close": "close", "Volume": "volume"})
    return _normalize_columns(df)


def fetch_1m_from_yfinance(code: str, days: int = 29, chunk_days: int = 7) -> pd.DataFrame:
    """分段下载 1m 数据。

    Yahoo 的 1m 数据只保留最近约 30 天，且单次请求最多约 7~8 天，
    所以按 chunk_days 分段请求再拼接。单段失败只跳过该段。
    """
    logger = logging.getLogger("fetch_kline_csv")
    ticker = yf.Ticker(code.upper())
    now = datetime.now()
    cur = now - timedelta(days=days)
    end = now + timedelta(days=1)  # end 为开区间，多加一天以包含今天
    frames = []
    while cur < end:
        nxt = min(cur + timedelta(days=chunk_days), end)
        try:
            part = ticker.history(
                start=cur.strftime("%Y-%m-%d"),
                end=nxt.strftime("%Y-%m-%d"),
                interval="1m",
                auto_adjust=False,
                actions=False,
            )
            if part is not None and not part.empty:
                frames.append(part)
        except Exception as e:
            logger.warning(
                "1m chunk %s -> %s for %s failed: %s",
                cur.date(), nxt.date(), code, e,
            )
        cur = nxt
        time.sleep(0.3)  # 稍微降速，减少被限流的概率
    if not frames:
        raise ValueError(f"empty 1m data for {code}")
    df = pd.concat(frames).reset_index()
    if "Datetime" in df.columns:
        df = df.rename(columns={"Datetime": "time"})
    elif "Date" in df.columns:
        df = df.rename(columns={"Date": "time"})
    df = df.rename(columns={"Open": "open", "High": "high", "Low": "low", "Close": "close", "Volume": "volume"})
    # _normalize_columns 内部会按 time 排序并去重，处理分段边界的重复行
    return _normalize_columns(df)


def resample_ohlcv(df: pd.DataFrame, rule: str = "3min") -> pd.DataFrame:
    """把 time/open/high/low/close/volume 格式的 K 线重采样为更大周期。

    以每天 00:00 为起点分桶（左闭左开，标签取左端）。
    美股 9:30 开盘正好对齐 3 分钟边界；其他市场若开盘时间不是 3 的倍数分钟，
    分桶会和行情软件略有差异。
    """
    g = df.set_index("time").resample(rule, origin="start_day", closed="left", label="left")
    out = g.agg(
        {"open": "first", "high": "max", "low": "min", "close": "last", "volume": "sum"}
    )
    # 休市时段会产生空桶，去掉
    out = out.dropna(subset=["open", "high", "low", "close"]).reset_index()
    return out[["time", "open", "high", "low", "close", "volume"]]


DEFAULT_INTERVALS = ["1d", "1h", "30m", "15m", "5m", "3m", "1m"]

# interval -> (fetch 函数, 文件名后缀)
SIMPLE_FETCHERS = {
    "1d": (fetch_daily_from_yfinance, "1d"),
    "1h": (fetch_60m_from_yfinance, "yf_1h_730d"),
    "30m": (fetch_30m_from_yfinance, "yf_30m_60d"),
    "15m": (fetch_15m_from_yfinance, "yf_15m_60d"),
    "5m": (fetch_5m_from_yfinance, "yf_5m_60d"),
}


def download_and_save(
    symbol: str,
    output_dir: Path,
    today_str: str,
    intervals: Optional[Set[str]] = None,
) -> None:
    logger = logging.getLogger("fetch_kline_csv")
    wanted = set(intervals) if intervals else set(DEFAULT_INTERVALS)
    sym = symbol.upper()

    # 1d / 1h / 30m / 15m / 5m：各自独立 try/except
    for name, (fetcher, suffix) in SIMPLE_FETCHERS.items():
        if name not in wanted:
            continue
        try:
            logger.info("Fetching %s for %s", name.upper(), symbol)
            df = fetcher(symbol)
            path = output_dir / f"{sym}_{today_str}_{suffix}.csv"
            _save_csv(df, path)
            logger.info("Saved %s %s", name.upper(), path.name)
        except Exception as e:
            logger.warning("%s for %s failed: %s", name.upper(), symbol, e)

    # 1m 与 3m：3m 由 1m 重采样得到，所以 1m 只下载一次
    if "1m" in wanted or "3m" in wanted:
        df_1m = None
        try:
            logger.info("Fetching 1M for %s", symbol)
            df_1m = fetch_1m_from_yfinance(symbol)
        except Exception as e:
            logger.warning("1M for %s failed: %s", symbol, e)

        if df_1m is not None:
            if "1m" in wanted:
                path = output_dir / f"{sym}_{today_str}_yf_1m_30d.csv"
                _save_csv(df_1m, path)
                logger.info("Saved 1M %s (%d rows)", path.name, len(df_1m))
            if "3m" in wanted:
                try:
                    df_3m = resample_ohlcv(df_1m, "3min")
                    path = output_dir / f"{sym}_{today_str}_yf_3m_30d.csv"
                    _save_csv(df_3m, path)
                    logger.info("Saved 3M %s (%d rows)", path.name, len(df_3m))
                except Exception as e:
                    logger.warning("3M resample for %s failed: %s", symbol, e)


def parse_symbols(arg: str) -> List[str]:
    return [s.strip() for s in arg.split(",") if s.strip()]


def main() -> None:
    logging.basicConfig(
        level=logging.INFO,
        format="%(asctime)s [%(levelname)s] %(message)s",
        datefmt="%Y-%m-%d %H:%M:%S",
    )
    parser = argparse.ArgumentParser(description="Fetch yfinance K‑line CSVs")
    parser.add_argument("--symbols", required=True, type=parse_symbols, help="逗号分隔的股票代码，如 AAPL,TSLA")
    parser.add_argument("--output-dir", default="data_cache", help="CSV 输出目录（默认 ./data_cache）")
    parser.add_argument(
        "--intervals",
        default=",".join(DEFAULT_INTERVALS),
        type=parse_symbols,
        help="逗号分隔的周期，可选 1d,1h,30m,15m,5m,3m,1m（默认全部）。3m 由 1m 重采样得到",
    )
    args = parser.parse_args()
    bad = [i for i in args.intervals if i not in DEFAULT_INTERVALS]
    if bad:
        parser.error(f"unsupported intervals: {bad}; choose from {DEFAULT_INTERVALS}")
    out_dir = Path(args.output_dir).expanduser().resolve()
    out_dir.mkdir(parents=True, exist_ok=True)
    today_str = _today_str()
    for sym in args.symbols:
        try:
            download_and_save(sym, out_dir, today_str, set(args.intervals))
        except Exception as e:
            logging.exception("Failed to fetch data for %s: %s", sym, e)


if __name__ == "__main__":
    main()
