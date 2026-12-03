#!/usr/bin/env python3
"""
将 Python 风格的配置片段快速转换为 Rust 可读取的 chan_config.yaml。

使用方式示例：
  python script/dump_rust_config.py --dict '{"trigger_step": True, "bi_strict": True, "divergence_rate": float("inf"), "macd_algo": "peak", "bs_type": "1,2,3a,1p,2s,3b"}' --output /tmp/chan_config.yaml

或提供包含 `config = CChanConfig({...})` 的文件：
  python script/dump_rust_config.py --file my_config.py --output /tmp/chan_config.yaml
"""

import argparse
import ast
import re
import sys
from pathlib import Path

# 将项目根与 pychan 目录注入 sys.path，便于直接运行脚本
PROJECT_ROOT = Path(__file__).resolve().parents[1]
PYCHAN_DIR = PROJECT_ROOT / "pychan"
for p in (PROJECT_ROOT, PYCHAN_DIR):
    p_str = str(p)
    if p_str not in sys.path:
        sys.path.insert(0, p_str)

from pychan.ChanConfig import CChanConfig
from pychan.KLine.KLine_List import CKLine_List
from Common.CEnum import KL_TYPE
from script.util.config import save_rust_compatible_yaml


def parse_dict_from_text(text: str) -> dict:
    """
    从字符串中提取并解析 Python 字面量字典。
    允许输入形如 `config = CChanConfig({...})` 的片段。
    """
    brace_match = re.search(r"\{.*\}", text, flags=re.S)
    if not brace_match:
        raise ValueError("未找到字典字面量，请提供 {...} 形式的配置。")
    literal = brace_match.group(0)
    return ast.literal_eval(literal)


def main() -> None:
    parser = argparse.ArgumentParser(description="生成 Rust 兼容的 chan_config.yaml")
    parser.add_argument(
        "--dict",
        help="直接提供 Python 字面量字典字符串，如 '{\"trigger_step\": True, ...}'",
    )
    parser.add_argument(
        "--file",
        type=Path,
        help="包含 CChanConfig({...}) 片段的文件路径",
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=Path("chan_config.yaml"),
        help="输出 YAML 路径（默认：./chan_config.yaml）",
    )
    parser.add_argument(
        "--limit",
        type=int,
        default=10000,
        help="写入 YAML 的 limit 字段（默认 10000）",
    )
    args = parser.parse_args()

    if not args.dict and not args.file:
        raise SystemExit("必须提供 --dict 或 --file 之一")

    if args.dict:
        text = args.dict
    else:
        text = args.file.read_text(encoding="utf-8")

    conf_dict = parse_dict_from_text(text)

    # 构造 CChanConfig 与空 KLine 列表（仅用于导出配置）
    cconfig = CChanConfig(conf_dict)
    klc_list = CKLine_List(KL_TYPE.K_1M, cconfig)

    save_rust_compatible_yaml(cconfig, klc_list, str(args.output), args.limit)


if __name__ == "__main__":
    main()
