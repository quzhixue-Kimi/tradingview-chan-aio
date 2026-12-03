#!/usr/bin/env python3
# 生成 chan-core 正式回归配置集的脚本
"""按正式矩阵规则生成 config_sets 下的回归配置文件。"""

from __future__ import annotations

import argparse
import json
from copy import deepcopy
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Dict, Iterable, List

import yaml

REPO_ROOT = Path(__file__).resolve().parents[1]
DEFAULT_OUTPUT_DIR = REPO_ROOT / "config_sets"

CORE_LIMIT = 10_000
EXTENDED_LIMIT = 12_000

ALL_BS_TYPES = ["1", "1p", "2", "2s", "3a", "3b"]


class NoAliasSafeDumper(yaml.SafeDumper):
    """关闭 YAML 锚点，保证生成文件是直写值。"""

    def ignore_aliases(self, data: Any) -> bool:
        return True


@dataclass(frozen=True)
class CoreVariant:
    """核心矩阵中的“笔 + 线段”组合。"""

    tag: str
    description: str
    overrides: Dict[str, Any]


@dataclass(frozen=True)
class ZSVariant:
    """中枢矩阵中的配置组合。"""

    tag: str
    description: str
    overrides: Dict[str, Any]


@dataclass(frozen=True)
class BspScenario:
    """买卖点覆盖场景。"""

    tag: str
    description: str
    overrides: Dict[str, Any]


BASE_CHAN_CONFIG: Dict[str, Any] = {
    # 回归运行时基线：逐 Bar 推进，关闭无关噪声输出。
    "trigger_step": True,
    "skip_step": 0,
    "print_warning": False,
    "print_err_time": True,
    # 笔配置基线：使用 normal，其他维度按正式默认值显式固定。
    "bi_algo": "normal",
    "bi_strict": True,
    "bi_fx_check": "strict",
    "gap_as_kl": False,
    "bi_end_is_peak": True,
    "bi_allow_sub_peak": True,
    # 线段配置基线：算法固定为 chan，仅 left_seg_method 参与矩阵。
    "seg_algo": "chan",
    "left_seg_method": "peak",
    # 中枢配置基线：使用显式基线，避免受到脚本隐式默认值污染。
    "zs_combine": True,
    "zs_combine_mode": "zs",
    "one_bi_zs": False,
    "zs_algo": "normal",
    # 笔级买卖点基线：显式写出正式默认值，避免隐式继承。
    "divergence_rate": float("inf"),
    "min_zs_cnt": 1,
    "bsp1_only_multibi_zs": True,
    "max_bs2_rate": 0.9999,
    "macd_algo": "peak",
    "bs1_peak": True,
    "bs_type": list(ALL_BS_TYPES),
    "bsp2_follow_1": True,
    "bsp3_follow_1": True,
    "bsp3_peak": False,
    "bsp2s_follow_2": False,
    "max_bsp2s_lv": None,
    "strict_bsp3": False,
    "bsp3a_max_zs_cnt": 1,
    # 线段级买卖点基线：显式写出 pychan 的 seg 默认覆盖。
    "divergence_rate-seg": float("inf"),
    "min_zs_cnt-seg": 1,
    "bsp1_only_multibi_zs-seg": False,
    "max_bs2_rate-seg": 0.9999,
    "macd_algo-seg": "slope",
    "bs1_peak-seg": True,
    "bs_type-seg": list(ALL_BS_TYPES),
    "bsp2_follow_1-seg": True,
    "bsp3_follow_1-seg": True,
    "bsp3_peak-seg": False,
    "bsp2s_follow_2-seg": False,
    "max_bsp2s_lv-seg": None,
    "strict_bsp3-seg": False,
    "bsp3a_max_zs_cnt-seg": 1,
}


def parse_args() -> argparse.Namespace:
    """解析命令行参数。"""

    parser = argparse.ArgumentParser(description="生成 chan-core 正式回归配置集")
    parser.add_argument(
        "--output-dir",
        type=Path,
        default=DEFAULT_OUTPUT_DIR,
        help="输出目录，默认写入仓库根下的 config_sets",
    )
    return parser.parse_args()


def bool_token(value: bool) -> str:
    """将布尔值转换成稳定的文件名 token。"""

    return "on" if value else "off"


def make_config_payload(limit: int, name: str, description: str, overrides: Dict[str, Any]) -> Dict[str, Any]:
    """创建单个配置文件的最终 YAML 结构。"""

    chan_config = deepcopy(BASE_CHAN_CONFIG)
    chan_config.update(deepcopy(overrides))
    return {
        "name": name,
        "limit": limit,
        "description": description,
        "chan_config": chan_config,
    }


def ensure_empty_output_dir(output_dir: Path) -> None:
    """确保输出目录为空，避免旧配置与新矩阵混杂。"""

    if output_dir.exists():
        existing_files = sorted(path for path in output_dir.rglob("*") if path.is_file())
        if existing_files:
            raise RuntimeError(
                f"输出目录非空: {output_dir}。请先清理旧 config_sets，再重新生成。"
            )
    output_dir.mkdir(parents=True, exist_ok=True)


def write_yaml(path: Path, payload: Dict[str, Any]) -> None:
    """以稳定格式写出 YAML 文件。"""

    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("w", encoding="utf-8") as fh:
        yaml.dump(
            payload,
            fh,
            Dumper=NoAliasSafeDumper,
            allow_unicode=True,
            sort_keys=False,
            default_flow_style=False,
        )


def iter_core_variants() -> Iterable[CoreVariant]:
    """生成“笔 × 线段”核心矩阵。"""

    for is_strict in (True, False):
        for bi_fx_check in ("strict", "loss", "half", "totally"):
            for gap_as_kl in (False, True):
                for bi_end_is_peak in (True, False):
                    for bi_allow_sub_peak in (True, False):
                        for left_seg_method in ("peak", "all"):
                            tag = (
                                f"core__strict_{bool_token(is_strict)}"
                                f"__fx_{bi_fx_check}"
                                f"__gap_{bool_token(gap_as_kl)}"
                                f"__end_peak_{bool_token(bi_end_is_peak)}"
                                f"__sub_peak_{bool_token(bi_allow_sub_peak)}"
                                f"__left_{left_seg_method}"
                            )
                            description = (
                                "核心矩阵：全量覆盖笔配置（bi_algo 固定 normal）"
                                "并叠加线段 left_seg_method。"
                            )
                            overrides = {
                                "bi_strict": is_strict,
                                "bi_fx_check": bi_fx_check,
                                "gap_as_kl": gap_as_kl,
                                "bi_end_is_peak": bi_end_is_peak,
                                "bi_allow_sub_peak": bi_allow_sub_peak,
                                "left_seg_method": left_seg_method,
                            }
                            yield CoreVariant(
                                tag=tag,
                                description=description,
                                overrides=overrides,
                            )


def representative_core_variants() -> List[CoreVariant]:
    """返回中枢矩阵使用的两个代表性核心组合。"""

    return [
        CoreVariant(
            tag="core_default_peak",
            description="代表组合 A：正式默认核心组合，作为中枢与买卖点扩展的主基线。",
            overrides={
                "bi_strict": True,
                "bi_fx_check": "strict",
                "gap_as_kl": False,
                "bi_end_is_peak": True,
                "bi_allow_sub_peak": True,
                "left_seg_method": "peak",
            },
        ),
        CoreVariant(
            tag="core_contrast_all",
            description="代表组合 B：与默认主线形成强对比的核心组合，用于扩大中枢回归覆盖面。",
            overrides={
                "bi_strict": False,
                "bi_fx_check": "loss",
                "gap_as_kl": True,
                "bi_end_is_peak": False,
                "bi_allow_sub_peak": False,
                "left_seg_method": "all",
            },
        ),
    ]


def is_invalid_zs_combo(zs_algo: str, one_bi_zs: bool) -> bool:
    """判断是否为 pychan 与 chan-core 都直接拒绝的非法中枢组合。"""

    return one_bi_zs and zs_algo == "over_seg"


def iter_zs_variants() -> Iterable[ZSVariant]:
    """生成中枢组合矩阵。"""

    for zs_algo in ("normal", "over_seg", "auto"):
        for one_bi_zs in (False, True):
            if is_invalid_zs_combo(zs_algo=zs_algo, one_bi_zs=one_bi_zs):
                continue
            # 不合并时，combine_mode 没有独立语义，固定成 zs 作为规范写法。
            yield ZSVariant(
                tag=(
                    f"combine_off__mode_zs"
                    f"__one_bi_{bool_token(one_bi_zs)}"
                    f"__algo_{zs_algo}"
                ),
                description="中枢矩阵：关闭中枢合并，覆盖 one_bi_zs 与 zs_algo。",
                overrides={
                    "zs_combine": False,
                    "zs_combine_mode": "zs",
                    "one_bi_zs": one_bi_zs,
                    "zs_algo": zs_algo,
                },
            )

            for zs_combine_mode in ("zs", "peak"):
                yield ZSVariant(
                    tag=(
                        f"combine_on__mode_{zs_combine_mode}"
                        f"__one_bi_{bool_token(one_bi_zs)}"
                        f"__algo_{zs_algo}"
                    ),
                    description="中枢矩阵：开启中枢合并，覆盖 combine_mode、one_bi_zs 与 zs_algo。",
                    overrides={
                        "zs_combine": True,
                        "zs_combine_mode": zs_combine_mode,
                        "one_bi_zs": one_bi_zs,
                        "zs_algo": zs_algo,
                    },
                )


def bsp_reference_overrides() -> Dict[str, Any]:
    """返回买卖点覆盖场景使用的完整三层代表组合。"""

    return {
        "bi_strict": True,
        "bi_fx_check": "strict",
        "gap_as_kl": False,
        "bi_end_is_peak": True,
        "bi_allow_sub_peak": True,
        "left_seg_method": "peak",
        "zs_combine": True,
        "zs_combine_mode": "zs",
        "one_bi_zs": False,
        "zs_algo": "over_seg",
    }


def bsp_reference_tag() -> str:
    """返回买卖点覆盖使用的参考组合标签。"""

    return "core_default_peak__zs_over_seg"


def bsp_scenarios() -> List[BspScenario]:
    """返回买卖点覆盖场景。"""

    return [
        BspScenario(
            tag="bsp__baseline_all_types",
            description="买卖点基线：完整买卖点类型集合，显式固定笔级与线段级默认值。",
            overrides={},
        ),
        BspScenario(
            tag="bsp__all_types_relaxed_diff",
            description="买卖点宽松覆盖：弱化跟随与峰值限制，并覆盖 diff 算法。",
            overrides={
                "macd_algo": "diff",
                "divergence_rate": 1.5,
                "min_zs_cnt": 0,
                "bsp1_only_multibi_zs": False,
                "bs1_peak": False,
                "bsp2_follow_1": False,
                "bsp3_follow_1": False,
                "bsp3_peak": False,
                "bsp2s_follow_2": False,
                "strict_bsp3": False,
                "bsp3a_max_zs_cnt": 3,
            },
        ),
        BspScenario(
            tag="bsp__t1_peak_area",
            description="买卖点一类覆盖：只保留 1/1p，覆盖 area 算法与峰值约束。",
            overrides={
                "macd_algo": "area",
                "bs_type": ["1", "1p"],
                "min_zs_cnt": 1,
                "bsp1_only_multibi_zs": True,
                "bs1_peak": True,
                "divergence_rate": 0.9,
            },
        ),
        BspScenario(
            tag="bsp__t2_follow_retrace",
            description="买卖点二类覆盖：只保留 2/2s，覆盖 follow 约束与 retrace 比例。",
            overrides={
                "bs_type": ["2", "2s"],
                "min_zs_cnt": 1,
                "bsp1_only_multibi_zs": True,
                "bs1_peak": True,
                "bsp2_follow_1": True,
                "bsp2s_follow_2": True,
                "max_bs2_rate": 0.618,
                "max_bsp2s_lv": 3,
                "macd_algo": "peak",
            },
        ),
        BspScenario(
            tag="bsp__t3_strict_peak",
            description="买卖点三类覆盖：只保留 3a/3b，覆盖 strict_bsp3 与跨中枢数量限制。",
            overrides={
                "bs_type": ["3a", "3b"],
                "min_zs_cnt": 1,
                "bsp1_only_multibi_zs": True,
                "bs1_peak": True,
                "bsp3_follow_1": True,
                "strict_bsp3": True,
                "bsp3_peak": True,
                "bsp3a_max_zs_cnt": 2,
                "macd_algo": "peak",
            },
        ),
        BspScenario(
            tag="bsp__strict_all_types_peak",
            description="买卖点严格覆盖：全类型、全跟随、峰值与层级上限全部开启。",
            overrides={
                "divergence_rate": 1.0,
                "min_zs_cnt": 1,
                "bsp1_only_multibi_zs": True,
                "bs1_peak": True,
                "bsp2_follow_1": True,
                "bsp2s_follow_2": True,
                "max_bs2_rate": 0.8,
                "max_bsp2s_lv": 2,
                "bsp3_follow_1": True,
                "strict_bsp3": True,
                "bsp3_peak": True,
                "bsp3a_max_zs_cnt": 1,
                "macd_algo": "peak",
                "min_zs_cnt-seg": 1,
                "bsp1_only_multibi_zs-seg": True,
                "bs1_peak-seg": True,
                "bsp2_follow_1-seg": True,
                "bsp2s_follow_2-seg": True,
                "max_bs2_rate-seg": 0.8,
                "max_bsp2s_lv-seg": 2,
                "bsp3_follow_1-seg": True,
                "strict_bsp3-seg": True,
                "bsp3_peak-seg": True,
                "bsp3a_max_zs_cnt-seg": 1,
            },
        ),
        BspScenario(
            tag="bsp__seg_override_amp",
            description="买卖点线段覆盖：显式覆盖 seg 专属类型与 amp/slope 路径。",
            overrides={
                "bs_type": ALL_BS_TYPES,
                "bs_type-seg": ["1", "2", "3a", "3b"],
                "macd_algo": "peak",
                "macd_algo-seg": "amp",
                "min_zs_cnt": 1,
                "min_zs_cnt-seg": 0,
                "bsp1_only_multibi_zs": True,
                "bsp1_only_multibi_zs-seg": True,
                "bsp2_follow_1": True,
                "bsp2s_follow_2-seg": True,
                "max_bs2_rate": 0.8,
                "max_bs2_rate-seg": 0.7,
                "bsp3_follow_1": True,
                "strict_bsp3": False,
                "bsp3_peak-seg": True,
            },
        ),
    ]


def write_core_configs(output_dir: Path) -> List[str]:
    """写出核心矩阵配置。"""

    names: List[str] = []
    for variant in iter_core_variants():
        payload = make_config_payload(
            limit=CORE_LIMIT,
            name=variant.tag,
            description=variant.description,
            overrides=variant.overrides,
        )
        write_yaml(output_dir / "core" / f"{variant.tag}.yaml", payload)
        names.append(variant.tag)
    return names


def write_zs_configs(output_dir: Path) -> List[str]:
    """写出中枢矩阵配置。"""

    names: List[str] = []
    for core_variant in representative_core_variants():
        for zs_variant in iter_zs_variants():
            name = f"zs__{core_variant.tag}__{zs_variant.tag}"
            description = (
                f"{core_variant.description} {zs_variant.description}"
            )
            overrides = deepcopy(core_variant.overrides)
            overrides.update(deepcopy(zs_variant.overrides))
            payload = make_config_payload(
                limit=EXTENDED_LIMIT,
                name=name,
                description=description,
                overrides=overrides,
            )
            write_yaml(output_dir / "zs" / f"{name}.yaml", payload)
            names.append(name)
    return names


def write_bsp_configs(output_dir: Path) -> List[str]:
    """写出买卖点覆盖配置。"""

    names: List[str] = []
    reference_overrides = bsp_reference_overrides()
    reference_tag = bsp_reference_tag()
    for scenario in bsp_scenarios():
        name = f"{scenario.tag}__{reference_tag}"
        description = (
            "买卖点覆盖：基于单一完整三层代表组合扩展买卖点场景。"
            f" {scenario.description}"
        )
        overrides = deepcopy(reference_overrides)
        overrides.update(deepcopy(scenario.overrides))
        payload = make_config_payload(
            limit=EXTENDED_LIMIT,
            name=name,
            description=description,
            overrides=overrides,
        )
        write_yaml(output_dir / "bsp" / f"{name}.yaml", payload)
        names.append(name)
    return names


def write_manifest(output_dir: Path, core_names: List[str], zs_names: List[str], bsp_names: List[str]) -> None:
    """写出生成结果清单。"""

    manifest = {
        "description": "chan-core 正式回归配置矩阵清单",
        "groups": {
            "core": {
                "count": len(core_names),
                "limit": CORE_LIMIT,
                "rule": "笔配置全量组合（bi_algo 固定 normal） × left_seg_method 全量",
            },
            "zs": {
                "count": len(zs_names),
                "limit": EXTENDED_LIMIT,
                "rule": "2 个代表性核心组合 × 中枢组合矩阵",
                "representative_cores": [variant.tag for variant in representative_core_variants()],
            },
            "bsp": {
                "count": len(bsp_names),
                "limit": EXTENDED_LIMIT,
                "rule": "1 个完整三层代表组合 × 买卖点覆盖场景",
                "reference_combo": bsp_reference_tag(),
            },
        },
        "counts": {
            "total": len(core_names) + len(zs_names) + len(bsp_names),
        },
    }
    manifest_path = output_dir / "manifest.json"
    with manifest_path.open("w", encoding="utf-8") as fh:
        json.dump(manifest, fh, ensure_ascii=False, indent=2)
        fh.write("\n")


def main() -> None:
    """脚本主入口。"""

    args = parse_args()
    output_dir = args.output_dir.expanduser().resolve()
    ensure_empty_output_dir(output_dir)

    core_names = write_core_configs(output_dir)
    zs_names = write_zs_configs(output_dir)
    bsp_names = write_bsp_configs(output_dir)
    write_manifest(output_dir, core_names, zs_names, bsp_names)

    total = len(core_names) + len(zs_names) + len(bsp_names)
    print(f"已生成配置目录: {output_dir}")
    print(f"  core: {len(core_names)}")
    print(f"  zs:   {len(zs_names)}")
    print(f"  bsp:  {len(bsp_names)}")
    print(f"  total:{total}")


if __name__ == "__main__":
    main()
