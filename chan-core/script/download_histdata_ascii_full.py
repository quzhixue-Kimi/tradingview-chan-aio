#!/usr/bin/env python3
"""下载 HistData 的 M1 ASCII 数据并转换为 chan-core 标准 CSV。"""

from __future__ import annotations

import csv
import zipfile
from dataclasses import dataclass
from datetime import datetime, timedelta
from pathlib import Path
from typing import Iterable

from histdata.api import download_hist_data


@dataclass(frozen=True)
class 下载任务:
    """描述一次需要下载的年包或月包。"""

    年: int
    月: int | None


@dataclass(frozen=True)
class 程序参数:
    """描述一个标的的正式下载参数。"""

    品种: str
    起始年: int
    结束年: int
    结束月: int
    截止时间: datetime | None
    输出目录: Path


def 构建下载任务(起始年: int, 结束年: int, 结束月: int) -> list[下载任务]:
    """按 HistData 规则生成下载计划。"""

    if 起始年 > 结束年:
        raise ValueError("起始年不能晚于结束年")
    if not 1 <= 结束月 <= 12:
        raise ValueError("结束月必须在 1 到 12 之间")

    任务列表: list[下载任务] = []
    for 年 in range(起始年, 结束年):
        任务列表.append(下载任务(年=年, 月=None))
    for 月 in range(1, 结束月 + 1):
        任务列表.append(下载任务(年=结束年, 月=月))
    return 任务列表


def 下载单个压缩包(品种: str, 任务: 下载任务, 原始目录: Path) -> Path:
    """下载单个 HistData 压缩包；若已存在则直接复用。"""

    if 任务.月 is None:
        文件名 = f"DAT_ASCII_{品种.upper()}_M1_{任务.年}.zip"
    else:
        文件名 = f"DAT_ASCII_{品种.upper()}_M1_{任务.年}{任务.月:02d}.zip"
    目标路径 = 原始目录 / 文件名
    if 目标路径.exists():
        return 目标路径

    原始目录.mkdir(parents=True, exist_ok=True)
    实际路径 = Path(
        download_hist_data(
            year=str(任务.年),
            month=任务.月,
            pair=品种.lower(),
            output_directory=str(原始目录),
            verbose=False,
        )
    )
    if 实际路径 != 目标路径:
        raise RuntimeError(f"下载结果文件名不符合预期: {实际路径} != {目标路径}")
    return 目标路径


def 遍历压缩包记录(压缩包路径: Path) -> Iterable[list[str]]:
    """按行读取压缩包内 CSV 记录。"""

    with zipfile.ZipFile(压缩包路径) as 压缩包:
        成员列表 = [名称 for 名称 in 压缩包.namelist() if 名称.lower().endswith(".csv")]
        if len(成员列表) != 1:
            raise RuntimeError(f"{压缩包路径} 内 CSV 成员数量异常: {成员列表}")
        with 压缩包.open(成员列表[0]) as 文件对象:
            文本流 = (行.decode("utf-8").strip() for 行 in 文件对象)
            for 行文本 in 文本流:
                if not 行文本:
                    continue
                yield 行文本.split(";")


def 解析时间(原始字段: str) -> datetime:
    """把 HistData 的 `YYYYMMDD HHMMSS` 合并时间字段解析为正式时间对象。"""

    return datetime.strptime(原始字段, "%Y%m%d %H%M%S")


def 写出标准_csv(参数: 程序参数, 压缩包路径列表: list[Path]) -> Path:
    """把一组 HistData 压缩包写成 chan-core 正式 CSV。"""

    输出路径 = 参数.输出目录 / f"{参数.品种.upper()}_1m_full.csv"
    参数.输出目录.mkdir(parents=True, exist_ok=True)

    索引 = 0
    上一根时间: datetime | None = None
    with 输出路径.open("w", newline="") as 文件:
        写入器 = csv.writer(文件)
        写入器.writerow(["time", "open", "high", "low", "close", "idx"])
        for 压缩包路径 in 压缩包路径列表:
            for 记录 in 遍历压缩包记录(压缩包路径):
                时间 = 解析时间(记录[0])
                if 参数.截止时间 is not None and 时间 > 参数.截止时间:
                    continue
                if 上一根时间 is not None and 时间 <= 上一根时间:
                    时间 = 上一根时间.replace(second=0) + timedelta(minutes=1)
                写入器.writerow(
                    [
                        时间.strftime("%Y-%m-%d %H:%M:%S"),
                        记录[1].strip(),
                        记录[2].strip(),
                        记录[3].strip(),
                        记录[4].strip(),
                        索引,
                    ]
                )
                上一根时间 = 时间
                索引 += 1
    return 输出路径


def 生成单个品种_csv(参数: 程序参数) -> Path:
    """下载单个品种全量数据并转换成标准 CSV。"""

    原始目录 = 参数.输出目录 / "histdata_raw" / 参数.品种.upper()
    压缩包路径列表 = [
        下载单个压缩包(参数.品种, 任务, 原始目录)
        for 任务 in 构建下载任务(参数.起始年, 参数.结束年, 参数.结束月)
    ]
    return 写出标准_csv(参数, 压缩包路径列表)


def main() -> None:
    """生成 EURUSD / GBPUSD / XAUUSD 三组正式 CSV。"""

    输出目录 = Path("test_data_cache/histdata")
    截止时间 = datetime.strptime("2026-04-08 23:59:00", "%Y-%m-%d %H:%M:%S")
    参数列表 = [
        程序参数("EURUSD", 2000, 2026, 4, 截止时间, 输出目录),
        程序参数("GBPUSD", 2000, 2026, 4, 截止时间, 输出目录),
        程序参数("XAUUSD", 2009, 2026, 4, 截止时间, 输出目录),
    ]

    for 参数 in 参数列表:
        输出路径 = 生成单个品种_csv(参数)
        print(f"{参数.品种.upper()} -> {输出路径}")


if __name__ == "__main__":
    main()
