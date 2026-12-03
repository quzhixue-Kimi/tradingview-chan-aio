#!/usr/bin/env python3
# 调用 Rust 回归套件的便捷入口脚本
"""批量执行 Python 数据生成 + Rust 集成测试"""

from __future__ import annotations

import argparse
import ast
import csv
import errno
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tarfile
import time
from dataclasses import dataclass
from datetime import datetime, timezone
from pathlib import Path
from typing import Dict, List, Optional, Tuple
import threading

import yaml

try:  # Python 3.11+
    import tomllib  # type: ignore
except ModuleNotFoundError:  # pragma: no cover
    try:
        import tomli as tomllib  # type: ignore
    except ModuleNotFoundError:  # pragma: no cover
        tomllib = None  # type: ignore

CONFIG_EXTENSIONS = {".yaml", ".yml", ".toml"}

# 以当前文件定位仓库根，避免对 CWD 的依赖
REPO_ROOT = Path(__file__).resolve().parents[1]
GENERATOR_SCRIPT = REPO_ROOT / "script" / "generator_test_data.py"
GENERATOR_UTIL_DIR = REPO_ROOT / "script" / "util"
WORKSPACE_ROOT = REPO_ROOT
CHAN_CORE_DIR = REPO_ROOT / "crates" / "chan-core"
TOOLS_CRATE_DIR = REPO_ROOT / "crates" / "chan-tools"
TEST_CONFIG_PATH = CHAN_CORE_DIR / "test_config.toml"
PYCHAN_SENTINEL = REPO_ROOT / "pychan" / "ChanConfig.py"

TEST_CRATE = "chan-core"
RUNNER_CRATE = "chan-core-tools"
TEST_TARGET = "integration_bar_by_bar_test"
RUNNER_BIN = "multi_chan_snapshot_runner"
BUILD_PROFILE = "--release"
ALLOWED_STAGES = ("generate", "compare", "runner")
DEFAULT_STAGE_SPEC = ",".join(ALLOWED_STAGES)


LOCK_WAIT_TIMEOUT = 120.0  # s
LOCK_MAX_AGE = 600.0  # s
CACHE_ARCHIVE_NAME = "payload.tar.xz"
CACHE_DONE_NAME = ".done"
CACHE_META_NAME = "meta.json"

# ==== 全局状态：用于 fail-fast 时终止正在运行的子进程 ====
STOP_EVENT = threading.Event()
PROCS_LOCK = threading.Lock()
RUNNING_PROCS: set[subprocess.Popen] = set()
_FILE_HASH_CACHE: Dict[Path, str] = {}
_EMPTY_CSV_COLUMNS_CACHE: Optional[Dict[str, List[str]]] = None


def terminate_all_procs() -> None:
    with PROCS_LOCK:
        procs = list(RUNNING_PROCS)
    for p in procs:
        try:
            p.terminate()
        except Exception:
            pass
    # 给子进程一个短暂的退出窗口
    time.sleep(0.5)
    for p in procs:
        try:
            if p.poll() is None:
                p.kill()
        except Exception:
            pass


@dataclass
class ConfigEntry:
    name: str
    path: Path
    limit: int


@dataclass(frozen=True)
class StageSelection:
    """回归三阶段选择。"""

    generate: bool
    compare: bool
    runner: bool

    def names(self) -> List[str]:
        """返回当前启用的阶段名称列表。"""
        names: List[str] = []
        if self.generate:
            names.append("generate")
        if self.compare:
            names.append("compare")
        if self.runner:
            names.append("runner")
        return names

    def only_prepare(self) -> bool:
        """判断当前是否只执行数据准备/生成阶段。"""
        return not self.compare and not self.runner

    def without_generate(self) -> "StageSelection":
        """返回移除生成阶段后的执行计划。"""
        return StageSelection(generate=False, compare=self.compare, runner=self.runner)


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="批量运行多配置回归：生成 → 比对 → runner"
    )
    parser.add_argument(
        "--configs-dir",
        type=Path,
        default=Path("config_sets"),
        help="配置文件所在目录 (默认: config_sets)",
    )
    parser.add_argument(
        "--pattern",
        type=str,
        default=None,
        help="仅匹配文件名或配置 name 字段中包含该子串的配置",
    )
    parser.add_argument(
        "--limit",
        type=int,
        default=0,
        help=(
            "统一覆盖 limit，默认 0（不限量）"
        ),
    )
    parser.add_argument(
        "--keep-going",
        action="store_true",
        help="遇到失败也继续执行后续配置",
    )
    parser.add_argument(
        "--fail-fast",
        action="store_true",
        help="任一配置失败后立刻停止所有任务（强制终止正在运行的子进程）",
    )
    parser.add_argument(
        "--skip-runner",
        action="store_true",
        help="兼容旧参数：从当前阶段集合中移除 runner",
    )
    parser.add_argument(
        "--only-runner",
        action="store_true",
        help="兼容旧参数：仅运行 runner 阶段",
    )
    parser.add_argument(
        "--stages",
        type=str,
        default=DEFAULT_STAGE_SPEC,
        help=(
            "要执行的阶段，逗号分隔，可选 generate,compare,runner；"
            f"默认 {DEFAULT_STAGE_SPEC}"
        ),
    )
    parser.add_argument(
        "--runner-compare",
        type=str,
        default="all",
        help="multi_chan_snapshot_runner 的 compare 参数 (默认 all)",
    )
    parser.add_argument(
        "--runner-progress",
        action="store_true",
        help="在 runner 中显示进度条",
    )
    parser.add_argument(
        "--jobs",
        type=int,
        default=1,
        help="并行处理的配置数量（默认 1）",
    )
    parser.add_argument(
        "--cache-dir",
        type=Path,
        default=Path("test_data_cache"),
        help="缓存生成的基线数据目录（默认: test_data_cache）",
    )
    parser.add_argument(
        "--no-cache",
        action="store_true",
        help="禁用缓存，强制为每个配置重新生成基线数据",
    )
    parser.add_argument(
        "--warm-cache-first",
        action="store_true",
        help="先为所有配置生成/刷新缓存，再运行回归与 runner",
    )
    parser.add_argument(
        "--warm-cache-only",
        action="store_true",
        help="仅生成/刷新缓存，不执行后续 Rust 测试与 runner",
    )
    return parser.parse_args()


def parse_stage_selection(raw_value: str) -> StageSelection:
    """解析命令行阶段字符串。"""
    tokens = [token.strip().lower() for token in raw_value.split(",") if token.strip()]
    if not tokens:
        raise ValueError("阶段列表不能为空")

    unknown = [token for token in tokens if token not in ALLOWED_STAGES]
    if unknown:
        raise ValueError(
            f"存在非法阶段 {unknown}，只允许 {', '.join(ALLOWED_STAGES)}"
        )

    token_set = set(tokens)
    return StageSelection(
        generate="generate" in token_set,
        compare="compare" in token_set,
        runner="runner" in token_set,
    )


def resolve_stage_selection(args: argparse.Namespace) -> StageSelection:
    """统一解析新旧阶段参数，并做冲突校验。"""
    if args.only_runner and args.stages != DEFAULT_STAGE_SPEC:
        raise ValueError("不能同时指定 --only-runner 与 --stages")
    if args.only_runner and args.warm_cache_only:
        raise ValueError("不能同时指定 --only-runner 与 --warm-cache-only")

    stages = parse_stage_selection(args.stages)
    if args.only_runner:
        stages = StageSelection(generate=False, compare=False, runner=True)
    if args.skip_runner:
        stages = StageSelection(
            generate=stages.generate,
            compare=stages.compare,
            runner=False,
        )
    if args.warm_cache_only:
        stages = StageSelection(generate=True, compare=False, runner=False)

    if not stages.names():
        raise ValueError("阶段集合不能为空，至少需要一个阶段")
    if args.warm_cache_first and not stages.generate:
        raise ValueError("--warm-cache-first 需要当前阶段集合包含 generate")
    return stages


def format_size(size_bytes: int) -> str:
    """把字节数格式化成人类可读字符串。"""
    units = ["B", "KB", "MB", "GB", "TB"]
    value = float(size_bytes)
    for unit in units:
        if value < 1024.0 or unit == units[-1]:
            return f"{value:.1f}{unit}"
        value /= 1024.0
    return f"{size_bytes}B"


def calc_dir_size_bytes(root: Path) -> int:
    """统计目录内所有文件大小，用于缓存写入前的空间预检。"""
    total = 0
    for path in root.rglob("*"):
        if path.is_file():
            total += path.stat().st_size
    return total


def estimate_compressed_cache_bytes(source_dir: Path) -> int:
    """估算文本型回归产物压缩后的缓存体积。"""
    raw_bytes = calc_dir_size_bytes(source_dir)
    # 回归基线几乎全部是 CSV/YAML/JSON 等文本，xz 压缩比通常较高。
    # 这里用保守估算，避免目标盘快满时继续盲写。
    estimated = raw_bytes // 6
    return max(256 * 1024 * 1024, estimated + 64 * 1024 * 1024)


def ensure_cache_write_capacity(
    cache_root: Path,
    source_dir: Path,
    entry_name: str,
) -> None:
    """在写入缓存前检查目标磁盘可用空间，不足时直接失败。"""
    required_bytes = estimate_compressed_cache_bytes(source_dir)
    free_bytes = shutil.disk_usage(cache_root).free
    if free_bytes >= required_bytes:
        return
    raise RuntimeError(
        "缓存目录所在磁盘空间不足："
        f"配置 {entry_name} 预计压缩后至少需要 {format_size(required_bytes)}，"
        f"但缓存目录 {cache_root} 所在磁盘仅剩 {format_size(free_bytes)}。"
        " 请先清理缓存/磁盘空间，或显式改用 --cache-dir 指向空闲更大的磁盘；"
        " 如果这次只想单次排查，可使用 --no-cache。"
    )


def cache_archive_path(cache_dir: Path) -> Path:
    """返回缓存压缩包路径。"""
    return cache_dir / CACHE_ARCHIVE_NAME


def cache_meta_path(cache_dir: Path) -> Path:
    """返回缓存元数据路径。"""
    return cache_dir / CACHE_META_NAME


def cache_done_path(cache_dir: Path) -> Path:
    """返回缓存完成标记路径。"""
    return cache_dir / CACHE_DONE_NAME


def safe_extract_tar(archive_path: Path, dest_dir: Path) -> None:
    """安全解压缓存归档，防止路径逃逸。"""
    dest_dir_resolved = dest_dir.resolve()
    with tarfile.open(archive_path, "r:*") as archive:
        for member in archive.getmembers():
            target_path = (dest_dir / member.name).resolve()
            if dest_dir_resolved not in target_path.parents and target_path != dest_dir_resolved:
                raise RuntimeError(
                    f"缓存归档包含越界路径 {member.name}，拒绝解压 {archive_path}"
                )
        try:
            archive.extractall(dest_dir, filter="data")
        except TypeError:
            archive.extractall(dest_dir)


def write_compressed_cache(source_dir: Path, cache_dir: Path) -> None:
    """把生成产物流式写成压缩缓存归档，避免再落一份原始副本。"""
    archive_path = cache_archive_path(cache_dir)
    with tarfile.open(archive_path, "w|xz") as archive:
        for path in sorted(source_dir.rglob("*")):
            archive.add(path, arcname=path.relative_to(source_dir))


def restore_cache_into_workspace(cache_dir: Path, data_dir: Path) -> None:
    """把压缩缓存恢复到工作目录。"""
    archive_path = cache_archive_path(cache_dir)
    if not archive_path.exists():
        raise FileNotFoundError(f"缓存归档不存在: {archive_path}")
    safe_extract_tar(archive_path, data_dir)
    ensure_empty_csv_headers(data_dir)


def load_empty_csv_columns() -> Dict[str, List[str]]:
    """从 Python 基线导出器读取空 CSV 表头契约，避免恢复旧缓存时遗漏空文件。"""
    global _EMPTY_CSV_COLUMNS_CACHE
    if _EMPTY_CSV_COLUMNS_CACHE is not None:
        return _EMPTY_CSV_COLUMNS_CACHE

    exporter_path = GENERATOR_UTIL_DIR / "data_exporter.py"
    module = ast.parse(exporter_path.read_text(encoding="utf-8"), filename=str(exporter_path))
    for node in module.body:
        target_name = None
        value_node = None
        if isinstance(node, ast.AnnAssign) and isinstance(node.target, ast.Name):
            target_name = node.target.id
            value_node = node.value
        elif isinstance(node, ast.Assign) and len(node.targets) == 1 and isinstance(node.targets[0], ast.Name):
            target_name = node.targets[0].id
            value_node = node.value
        if target_name != "EMPTY_CSV_COLUMNS" or value_node is None:
            continue
        columns = ast.literal_eval(value_node)
        if not isinstance(columns, dict):
            raise RuntimeError("EMPTY_CSV_COLUMNS 必须是字典")
        normalized: Dict[str, List[str]] = {}
        for filename, fields in columns.items():
            if not isinstance(filename, str) or not isinstance(fields, list):
                raise RuntimeError("EMPTY_CSV_COLUMNS 的键必须是文件名，值必须是字段列表")
            normalized[filename] = [str(field) for field in fields]
        _EMPTY_CSV_COLUMNS_CACHE = normalized
        return normalized

    raise RuntimeError(f"未能在 {exporter_path} 中找到 EMPTY_CSV_COLUMNS")


def ensure_empty_csv_headers(data_dir: Path) -> None:
    """旧缓存可能缺少空结果文件；恢复后按当前契约补齐带表头的空 CSV。"""
    for filename, columns in load_empty_csv_columns().items():
        path = data_dir / filename
        if path.exists():
            continue
        with path.open("w", encoding="utf-8", newline="") as fh:
            csv.writer(fh).writerow(columns)


def validate_stage_dependencies(
    entries: List[ConfigEntry],
    args: argparse.Namespace,
    stages: StageSelection,
    cache_root: Path,
) -> None:
    """校验阶段依赖，避免在不可能成功的组合上浪费构建时间。"""
    if (args.warm_cache_first or args.warm_cache_only) and args.no_cache:
        raise ValueError("--warm-cache-first/--warm-cache-only 需要启用缓存")

    needs_prebuilt_data = not stages.generate and (stages.compare or stages.runner)
    if not needs_prebuilt_data:
        return

    if args.no_cache:
        raise ValueError("禁用缓存时，compare / runner 阶段必须同时包含 generate")

    base_csv = REPO_ROOT / "test_data" / "klu_1m.csv"
    missing_entries: List[str] = []
    for entry in entries:
        cache_key, _ = build_cache_key(entry, base_csv)
        cache_entry = cache_root / entry.name / cache_key
        if not is_cache_ready(cache_entry):
            missing_entries.append(entry.name)

    if missing_entries:
        preview = ", ".join(missing_entries[:5])
        extra = "" if len(missing_entries) <= 5 else f" 等 {len(missing_entries)} 个配置"
        raise RuntimeError(
            "当前阶段未包含 generate，且以下配置缺少预生成缓存: "
            f"{preview}{extra}"
        )


def load_config_metadata(path: Path) -> Dict[str, Optional[str]]:
    if path.suffix.lower() in {".yaml", ".yml"}:
        with path.open("r", encoding="utf-8") as fh:
            data = yaml.safe_load(fh) or {}
    elif path.suffix.lower() == ".toml":
        if tomllib is None:
            raise RuntimeError("当前环境不支持 TOML 解析，请安装 Python 3.11+ 或引入 tomllib")
        with path.open("rb") as fh:
            data = tomllib.load(fh)
    else:
        raise ValueError(f"暂不支持的配置格式: {path.suffix}")

    if not isinstance(data, dict):
        raise ValueError(f"配置文件需为字典结构: {path}")

    name = data.get("name") or path.stem
    limit = data.get("limit")
    return {"name": name, "limit": limit}


def collect_config_entries(config_dir: Path, default_limit: int, pattern: Optional[str]) -> List[ConfigEntry]:
    if not config_dir.exists():
        raise FileNotFoundError(f"配置目录不存在: {config_dir}")

    entries: List[ConfigEntry] = []
    for file_path in sorted(config_dir.rglob("*")):
        if not file_path.is_file() or file_path.suffix.lower() not in CONFIG_EXTENSIONS:
            continue
        meta = load_config_metadata(file_path)

        # 回归主路径统一以命令行 limit 为单一事实源；默认 0 表示不限量。
        limit_value = default_limit

        entry = ConfigEntry(
            name=meta["name"] or file_path.stem,
            path=file_path.resolve(),
            limit=int(limit_value),
        )

        if pattern and (pattern not in entry.name and pattern not in file_path.name):
            continue

        entries.append(entry)
    if not entries:
        raise RuntimeError(f"目录 {config_dir} 内未找到任何配置文件")
    return entries


def preflight() -> None:
    if shutil.which("cargo") is None:
        raise RuntimeError("未找到 cargo，请安装 Rust 或将其加入 PATH")
    if not GENERATOR_SCRIPT.exists():
        raise FileNotFoundError(f"缺少生成器脚本: {GENERATOR_SCRIPT}")
    if not PYCHAN_SENTINEL.exists():
        raise FileNotFoundError(
            "缺少 pychan 子模块内容，请先执行 `git submodule update --init --recursive pychan`"
        )
    if not TEST_CONFIG_PATH.exists():
        raise FileNotFoundError(f"缺少测试配置文件: {TEST_CONFIG_PATH}")
    # 基础数据文件（生成器默认读取）
    csv_path = REPO_ROOT / "test_data" / "klu_1m.csv"
    if not csv_path.exists():
        raise FileNotFoundError(f"缺少输入数据文件: {csv_path}")


def sha256_file(path: Path) -> str:
    """对文件计算 SHA256，用于缓存签名。"""
    if path in _FILE_HASH_CACHE:
        return _FILE_HASH_CACHE[path]
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(8192), b""):
            h.update(chunk)
    digest = h.hexdigest()
    _FILE_HASH_CACHE[path] = digest
    return digest


def sha256_joined_files(paths: List[Path]) -> str:
    """对多文件内容与路径一起计算联合摘要。"""
    h = hashlib.sha256()
    for path in sorted(paths):
        h.update(str(path).encode("utf-8"))
        h.update(b"\0")
        h.update(sha256_file(path).encode("utf-8"))
        h.update(b"\n")
    return h.hexdigest()


def build_cache_key(entry: ConfigEntry, base_csv: Path) -> Tuple[str, Dict[str, str]]:
    """基于配置内容、limit、基础CSV与生成脚本指纹构造缓存键与元信息。"""
    config_hash = sha256_file(entry.path)
    base_hash = sha256_file(base_csv)
    generator_files = [GENERATOR_SCRIPT, *sorted(GENERATOR_UTIL_DIR.glob("*.py"))]
    generator_hash = sha256_joined_files(generator_files)

    key_material = "|".join(
        [
            f"name={entry.name}",
            f"path={entry.path}",
            f"limit={entry.limit}",
            f"base={base_hash}",
            f"config={config_hash}",
            f"generator={generator_hash}",
        ]
    )
    cache_key = hashlib.sha256(key_material.encode("utf-8")).hexdigest()
    meta = {
        "name": entry.name,
        "config_path": str(entry.path),
        "limit": str(entry.limit),
        "base_hash": base_hash,
        "config_hash": config_hash,
        "generator_hash": generator_hash,
        "created_at": datetime.now(timezone.utc).isoformat(),
        "key_material": key_material,
    }
    return cache_key, meta


def is_cache_ready(cache_dir: Path) -> bool:
    """判定缓存目录是否已构建完成，并具备压缩归档载荷。"""
    return (
        cache_dir.exists()
        and cache_done_path(cache_dir).exists()
        and cache_archive_path(cache_dir).exists()
    )


def rewrite_test_limit(dest: Path, limit: int) -> Path:
    lines = TEST_CONFIG_PATH.read_text(encoding="utf-8").splitlines()
    replaced = False
    new_lines: List[str] = []
    for line in lines:
        if line.strip().startswith("limit"):
            new_lines.append(f"limit = {limit}")
            replaced = True
        else:
            new_lines.append(line)
    if not replaced:
        new_lines.append(f"limit = {limit}")

    dest.write_text("\n".join(new_lines) + "\n", encoding="utf-8")
    return dest


def run_command(cmd: List[str], cwd: Optional[Path] = None, env: Optional[Dict[str, str]] = None) -> None:
    merged_env = os.environ.copy()
    if env:
        merged_env.update(env)

    if STOP_EVENT.is_set():
        raise RuntimeError("检测到 fail-fast 中断，放弃执行剩余命令")

    proc = subprocess.Popen(cmd, cwd=cwd, env=merged_env)
    with PROCS_LOCK:
        RUNNING_PROCS.add(proc)
    try:
        ret = proc.wait()
    finally:
        with PROCS_LOCK:
            RUNNING_PROCS.discard(proc)

    if STOP_EVENT.is_set():
        raise RuntimeError("检测到 fail-fast 中断，放弃执行剩余命令")

    if ret != 0:
        raise subprocess.CalledProcessError(ret, cmd)


def capture_build_artifact(cmd: List[str], cwd: Path, env: Dict[str, str], target_name: str) -> Path:
    """运行 cargo 并解析 message-format=json 获取指定 target 的可执行路径。"""
    proc = subprocess.run(
        cmd,
        cwd=cwd,
        env=env,
        check=True,
        stdout=subprocess.PIPE,
        text=True,
    )
    exe_path: Optional[str] = None
    for line in proc.stdout.splitlines():
        line = line.strip()
        if not line:
            continue
        try:
            msg = json.loads(line)
        except json.JSONDecodeError:
            continue
        if msg.get("reason") != "compiler-artifact":
            continue
        target = msg.get("target") or {}
        name = target.get("name")
        if name != target_name:
            continue
        if msg.get("executable"):
            exe_path = msg["executable"]
    if not exe_path:
        raise RuntimeError(f"未找到可执行产物: {' '.join(cmd)}")
    return Path(exe_path)


def _collect_test_binaries(target_dir: Path, target_name: str) -> List[Path]:
    """收集指定测试目标在 target/release/deps 下的可执行文件。"""
    deps_dir = target_dir / "release" / "deps"
    if not deps_dir.exists():
        return []

    prefix = f"{target_name}-"
    candidates: List[Path] = []
    for path in deps_dir.iterdir():
        if not path.is_file():
            continue
        if not path.name.startswith(prefix):
            continue
        if path.suffix in {".d", ".rlib", ".rmeta", ".dylib", ".a", ".o"}:
            continue
        if not os.access(path, os.X_OK):
            continue
        candidates.append(path)
    return sorted(candidates)


def capture_test_artifact(cwd: Path, env: Dict[str, str], crate_name: str, target_name: str) -> Path:
    """预构建测试二进制后，从 target 目录中定位对应可执行文件。"""
    target_dir = Path(env["CARGO_TARGET_DIR"])
    before = set(_collect_test_binaries(target_dir, target_name))

    run_command(
        [
            "cargo",
            "test",
            "-p",
            crate_name,
            BUILD_PROFILE,
            "--test",
            target_name,
            "--no-run",
            "-q",
        ],
        cwd=cwd,
        env=env,
    )

    after = _collect_test_binaries(target_dir, target_name)
    if not after:
        raise RuntimeError(f"未找到测试二进制: {target_name}")

    new_paths = [path for path in after if path not in before]
    if len(new_paths) == 1:
        return new_paths[0]
    if len(new_paths) > 1:
        return max(new_paths, key=lambda path: path.stat().st_mtime_ns)
    return max(after, key=lambda path: path.stat().st_mtime_ns)


# 需求：测试阶段必须先编译一次测试二进制，再由各 worker 直接运行该可执行文件，保证 --jobs 并行有效且避免 Cargo 全局锁。
def run_for_config(
    entry: ConfigEntry,
    args: argparse.Namespace,
    stages: StageSelection,
    worker_id: int,
    test_bin: Optional[Path],
    runner_bin: Optional[Path],
    stop_event: threading.Event,
    cache_root: Path,
) -> None:
    if stop_event.is_set():
        return

    run_generate = stages.generate
    run_test = stages.compare
    run_runner = stages.runner
    only_prepare = stages.only_prepare()

    # 为每个配置创建隔离的数据目录，默认落到仓库所在磁盘，避免系统临时盘空间不足。
    workspace_root = Path(os.environ.get("CHAN_REGRESSION_TMPDIR") or (REPO_ROOT / ".regression_tmp"))
    workspace = workspace_root / f"chan_regression_{worker_id}_{entry.name}"
    data_dir = workspace / "test_data"
    if workspace.exists():
        shutil.rmtree(workspace)
    data_dir.mkdir(parents=True, exist_ok=True)

    test_config_path = workspace / "test_config.toml"
    rewrite_test_limit(test_config_path, entry.limit)

    total_steps = 1 + int(run_test) + int(run_runner)

    print(
        f"\n=== 配置: {entry.name} ({entry.path}) | limit={entry.limit} | "
        f"stages={','.join(stages.names())} ===",
        flush=True,
    )

    # ---------- 缓存判定 ----------
    base_csv = REPO_ROOT / "test_data" / "klu_1m.csv"
    cache_entry: Optional[Path] = None
    cache_lock: Optional[Path] = None
    lock_fd: Optional[int] = None
    cached_used = False
    generating_cache = False

    if not args.no_cache:
        cache_key, cache_meta = build_cache_key(entry, base_csv)
        cache_entry = cache_root / entry.name / cache_key
        cache_entry_parent = cache_entry.parent
        cache_entry_parent.mkdir(parents=True, exist_ok=True)
        cache_lock = cache_entry_parent / f"{cache_entry.name}.lock"

        if is_cache_ready(cache_entry):
            cached_used = True
        else:
            # 争抢构建锁，避免并发重复生成
            lock_wait_start = time.monotonic()
            while True:
                if stop_event.is_set() or STOP_EVENT.is_set():
                    raise RuntimeError("检测到 fail-fast 中断，放弃缓存锁等待")
                try:
                    lock_fd = os.open(cache_lock, os.O_CREAT | os.O_EXCL | os.O_RDWR)
                    break
                except FileExistsError:
                    # 检测陈旧锁：超过阈值则清理
                    if cache_lock.exists():
                        age = time.time() - cache_lock.stat().st_mtime
                        if age > LOCK_MAX_AGE:
                            print(
                                f"⚠️ 检测到陈旧缓存锁 {cache_lock} (age {age:.0f}s)，自动清理...",
                                flush=True,
                            )
                            try:
                                cache_lock.unlink()
                            except Exception as exc:  # noqa: BLE001
                                raise RuntimeError(
                                    f"无法清理陈旧缓存锁 {cache_lock}: {exc}"
                                ) from exc
                            continue

                    if (time.monotonic() - lock_wait_start) > LOCK_WAIT_TIMEOUT:
                        raise RuntimeError(
                            f"等待缓存锁超时: {cache_lock}。若无其他进程在生成缓存，请手动删除该锁文件。"
                        )
                    time.sleep(0.25)
                    if is_cache_ready(cache_entry):
                        cached_used = True
                        break

            if not cached_used:
                if not run_generate:
                    raise RuntimeError(
                        f"配置 {entry.name} 的缓存不存在，且当前阶段未启用 generate，无法执行 compare / runner"
                    )
                generating_cache = True
                if cache_entry.exists():
                    shutil.rmtree(cache_entry)
                cache_entry.mkdir(parents=True, exist_ok=True)

    gen_elapsed = 0.0
    try:
        if cached_used:
            step_no = 1
            print(f"[{step_no}/{total_steps}] 复用缓存数据 -> {cache_entry}", flush=True)
            gen_start = time.time()
            restore_cache_into_workspace(cache_entry, data_dir)
            gen_elapsed = time.time() - gen_start
        else:
            if not run_generate:
                raise RuntimeError(
                    f"配置 {entry.name} 缓存不存在，且当前未启用 generate 阶段，无法执行后续阶段"
                )
            # 复制基础输入 CSV
            shutil.copy(base_csv, data_dir / "klu_1m.csv")

            generator_cmd = [
                sys.executable,
                str(GENERATOR_SCRIPT),
                "--limit",
                str(entry.limit),
                "--config",
                str(entry.path),
            ]

            step_no = 1
            print(f"[{step_no}/{total_steps}] 生成 Python 基线数据...", flush=True)
            gen_start = time.time()
            try:
                run_command(
                    generator_cmd,
                    cwd=REPO_ROOT,
                    env={
                        "CHAN_TEST_DATA_DIR": str(data_dir),
                        "CHAN_TEST_CONFIG": str(test_config_path),
                    },
                )
            except Exception:
                # 生成失败时清理未完成缓存
                if generating_cache and cache_entry and cache_entry.exists():
                    shutil.rmtree(cache_entry, ignore_errors=True)
                raise
            gen_elapsed = time.time() - gen_start

            # 关键产物存在性检查（最小集合）
            required = [
                data_dir / "chan_config.yaml",
                data_dir / "python_klc_1m.csv",
            ]
            for p in required:
                if not p.exists():
                    if generating_cache and cache_entry and cache_entry.exists():
                        shutil.rmtree(cache_entry, ignore_errors=True)
                    raise FileNotFoundError(f"缺少生成的基线文件: {p}")

            # 写入缓存
            if generating_cache and cache_entry:
                ensure_cache_write_capacity(cache_root, data_dir, entry.name)
                try:
                    write_compressed_cache(data_dir, cache_entry)
                    cache_meta_path(cache_entry).write_text(
                        json.dumps(
                            {
                                **cache_meta,
                                "cache_format": "tar.xz",
                                "raw_size_bytes": calc_dir_size_bytes(data_dir),
                            },
                            ensure_ascii=False,
                            indent=2,
                        ),
                        encoding="utf-8",
                    )
                    cache_done_path(cache_entry).write_text("ok\n", encoding="utf-8")
                except OSError as exc:
                    if generating_cache and cache_entry.exists():
                        shutil.rmtree(cache_entry, ignore_errors=True)
                    if exc.errno == errno.ENOSPC:
                        raise RuntimeError(
                            f"缓存写入失败：配置 {entry.name} 在写入 {cache_entry} 时磁盘空间不足。"
                            f" 请改用 --cache-dir 指向更大磁盘，或使用 --no-cache。"
                        ) from exc
                    raise

        if only_prepare:
            total_msg = f"⏱️  用时: 生成 {gen_elapsed:.2f}s (仅生成阶段)"
            print(total_msg)
            return

        step_no = 1
        test_elapsed = 0.0
        if run_test:
            step_no += 1
            print(f"[{step_no}/{total_steps}] 运行 Rust 集成测试...", flush=True)
            test_start = time.time()
            if test_bin is None:
                raise RuntimeError("缺少测试二进制路径")
            run_command(
                [
                    str(test_bin),
                    "--nocapture",
                ],
                cwd=WORKSPACE_ROOT,
                env={
                    "RUST_BACKTRACE": "1",
                    "CHAN_TEST_DATA_DIR": str(data_dir),
                    "CHAN_TEST_CONFIG": str(test_config_path),
                },
            )
            test_elapsed = time.time() - test_start

        runner_elapsed = 0.0
        if run_runner:
            step_no += 1
            runner_cmd = [
                str(runner_bin) if runner_bin else "cargo",
                *([] if runner_bin else [
                    "run",
                    BUILD_PROFILE,
                    "-p",
                    RUNNER_CRATE,
                    "--bin",
                    RUNNER_BIN,
                    "--",
                ]),
                "--limit",
                str(entry.limit),
                "--compare",
                args.runner_compare,
                "--input",
                str(data_dir / "klu_1m.csv"),
                "--config",
                str(data_dir / "chan_config.yaml"),
            ]
            if args.runner_progress:
                runner_cmd.append("--progress")
            print(f"[{step_no}/{total_steps}] 运行 multi_chan_snapshot_runner...", flush=True)
            runner_start = time.time()
            run_command(
                runner_cmd,
                cwd=WORKSPACE_ROOT,
                env={
                    "RUST_BACKTRACE": "1",
                    "CHAN_TEST_DATA_DIR": str(data_dir),
                    "CHAN_TEST_CONFIG": str(test_config_path),
                },
            )
            runner_elapsed = time.time() - runner_start

        parts = [f"生成 {gen_elapsed:.2f}s"]
        if run_test:
            parts.append(f"测试 {test_elapsed:.2f}s")
        if run_runner:
            parts.append(f"runner {runner_elapsed:.2f}s")
        print("⏱️  用时: " + " | ".join(parts))
    finally:
        # 释放缓存锁（若有）
        if lock_fd is not None:
            os.close(lock_fd)
            if cache_lock:
                Path(cache_lock).unlink(missing_ok=True)
        # 清理临时工作目录，避免 /var 或 TMPDIR 累积大量中间数据。
        shutil.rmtree(workspace, ignore_errors=True)


def main() -> None:
    args = parse_args()
    if args.fail_fast:
        args.keep_going = False

    # 规范化路径与命令
    config_dir = args.configs_dir if args.configs_dir.is_absolute() else (REPO_ROOT / args.configs_dir)
    cache_root = args.cache_dir if args.cache_dir.is_absolute() else (REPO_ROOT / args.cache_dir)
    if not args.no_cache:
        cache_root.mkdir(parents=True, exist_ok=True)

    try:
        stages = resolve_stage_selection(args)
        preflight()
        entries = collect_config_entries(config_dir, args.limit, args.pattern)
        validate_stage_dependencies(entries, args, stages, cache_root)
    except Exception as exc:
        print(f"❌ 准备配置失败: {exc}")
        sys.exit(1)

    from concurrent.futures import ThreadPoolExecutor, as_completed

    # 预先声明测试二进制，便于 warm-cache-only 场景避免 NameError
    test_bin: Optional[Path] = None
    runner_bin: Optional[Path] = None

    def run_batch(entries_to_run: List[ConfigEntry], batch_stages: StageSelection) -> bool:
        overall_ok = True
        ok_list: List[str] = []
        fail_list: List[str] = []
        fail_reasons: List[str] = []

        jobs = max(1, args.jobs)
        stop_early = False

        pool = ThreadPoolExecutor(max_workers=jobs)
        future_map: Dict[any, str] = {}
        try:
            future_map = {
                pool.submit(
                    run_for_config,
                    entry,
                    args,
                    batch_stages,
                    idx,
                    None if batch_stages.only_prepare() else test_bin,
                    None if batch_stages.only_prepare() else runner_bin,
                    STOP_EVENT,
                    cache_root,
                ): entry.name
                for idx, entry in enumerate(entries_to_run)
            }

            for future in as_completed(future_map):
                name = future_map[future]
                try:
                    future.result()
                    print(f"✅ 配置 {name} 完成")
                    ok_list.append(name)
                except subprocess.CalledProcessError as exc:
                    overall_ok = False
                    reason = f"命令失败: {' '.join(exc.cmd)} (exit {exc.returncode})"
                    print(f"❌ 配置 {name} 执行失败，{reason}")
                    fail_list.append(name)
                    fail_reasons.append(f"{name}: {reason}")
                    if not args.keep_going:
                        STOP_EVENT.set()
                        terminate_all_procs()
                        stop_early = True
                        break
                except Exception as exc:  # noqa: BLE001
                    overall_ok = False
                    reason = f"异常: {exc}"
                    print(f"❌ 配置 {name} 执行失败: {reason}")
                    fail_list.append(name)
                    fail_reasons.append(f"{name}: {reason}")
                    if not args.keep_going:
                        STOP_EVENT.set()
                        terminate_all_procs()
                        stop_early = True
                        break
        finally:
            if stop_early:
                for f in future_map:
                    if not f.done():
                        f.cancel()
                pool.shutdown(wait=False, cancel_futures=True)
            else:
                pool.shutdown(wait=True, cancel_futures=False)

            if STOP_EVENT.is_set():
                terminate_all_procs()

        if not overall_ok:
            if ok_list:
                print(f"成功: {len(ok_list)} -> {', '.join(ok_list)}")
            if fail_list:
                print(f"失败: {len(fail_list)} -> {', '.join(fail_list)}")
                if fail_reasons:
                    print("失败原因:")
                    for reason in fail_reasons:
                        print(f"  - {reason}")
        return overall_ok

    # ===== 预生成缓存（可选）=====
    if args.warm_cache_only or args.warm_cache_first:
        print("🔥 预生成/刷新缓存，仅执行生成阶段...", flush=True)
        STOP_EVENT.clear()
        warm_ok = run_batch(entries, StageSelection(generate=True, compare=False, runner=False))
        if not warm_ok:
            sys.exit(1)
        if args.warm_cache_only:
            print("\n🎉 生成阶段完成（未执行 compare / runner）")
            sys.exit(0)
        # 清理 fail-fast 信号，继续执行正式测试
        STOP_EVENT.clear()
        stages = stages.without_generate()
        if not stages.names():
            print("\n🎉 生成阶段完成")
            sys.exit(0)

    if stages.only_prepare():
        STOP_EVENT.clear()
        overall_success = run_batch(entries, stages)
        if overall_success:
            print("\n🎉 所有配置执行成功")
            sys.exit(0)
        print("\n⚠️ 存在失败配置，详情见上方输出")
        sys.exit(1)

    # 统一预构建测试/runner 二进制，后续 worker 直接执行以保留并行度
    build_env = os.environ.copy()
    shared_target = REPO_ROOT / "target"
    build_env["CARGO_TARGET_DIR"] = str(shared_target)

    build_targets = []
    if stages.compare:
        build_targets.append("测试")
    if stages.runner:
        build_targets.append("runner")
    if build_targets:
        print(f"🔨 预构建{' 与 '.join(build_targets)}二进制（解析可执行路径）...", flush=True)

    if stages.compare:
        test_bin = capture_test_artifact(
            cwd=WORKSPACE_ROOT,
            env=build_env,
            crate_name=TEST_CRATE,
            target_name=TEST_TARGET,
        )

    if stages.runner:
        runner_bin = capture_build_artifact(
            [
                "cargo",
                "build",
                BUILD_PROFILE,
                "-p",
                RUNNER_CRATE,
                "--bin",
                RUNNER_BIN,
                "--message-format=json",
            ],
            cwd=WORKSPACE_ROOT,
            env=build_env,
            target_name=RUNNER_BIN,
        )

    # ===== 正式回归 =====
    STOP_EVENT.clear()
    overall_success = run_batch(entries, stages)

    if overall_success:
        print("\n🎉 所有配置执行成功")
        sys.exit(0)

    print("\n⚠️ 存在失败配置，详情见上方输出")
    sys.exit(1)


if __name__ == "__main__":
    main()
