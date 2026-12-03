"""Run engineering acceptance against the fixed Appleman reference."""
from pathlib import Path
from contextlib import contextmanager
import hashlib
import io
import csv
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import tarfile

WORK = Path(__file__).resolve().parent.parent
ROOT = next(p for p in WORK.parents if (p / "configs/standards.json").is_file())
CORE = WORK
FIXTURE = ROOT / "data/fixtures/chan-core-tg26048/klu_1m_first10000.csv"


@contextmanager
def reference_core():
    """Reconstruct the fixed reference only for the duration of acceptance."""
    sys.path.insert(0, str(ROOT / "scripts"))
    from research import digest, inventory
    recipe = json.loads((WORK / "local/reference.json").read_text())
    cache = ROOT / "data/cache/chan-core-reference"
    cache.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="check-", dir=cache) as temporary:
        reference = Path(temporary) / "core"
        reference.mkdir()
        # Resolve the immutable original Git tree, never the integrated vendor
        # being tested. This also works without the local Telegram attachments.
        archive = subprocess.check_output([
            "git", "-C", str(ROOT), "archive",
            f"{recipe['git_commit']}:{recipe['git_path']}"
        ])
        with tarfile.open(fileobj=io.BytesIO(archive)) as source:
            for member in source.getmembers():
                target = reference / member.name
                if not target.resolve().is_relative_to(reference.resolve()):
                    raise ValueError(f"Unsafe reference archive member: {member.name}")
                if member.isdir():
                    target.mkdir(parents=True, exist_ok=True)
                elif member.isfile():
                    target.parent.mkdir(parents=True, exist_ok=True)
                    target.write_bytes(source.extractfile(member).read())
                    target.chmod(member.mode & 0o777)
                else:
                    raise ValueError(f"Unsupported reference archive member: {member.name}")
        assert digest(inventory(reference)) == recipe["source_sha256"], "Original Appleman reference fingerprint mismatch"
        # Restore the unchanged CLI sources omitted by the importer's bin rule.
        manifest = reference / "crates/chan-tools/Cargo.toml"
        cargo = manifest.read_text()
        for name, expected_hash in sorted(recipe["cli_sha256"].items()):
            source = WORK / "crates/chan-tools/src/cli" / name
            assert hashlib.sha256(source.read_bytes()).hexdigest() == expected_hash
            target = reference / "crates/chan-tools/src/cli" / name
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(source, target)
            cargo += f'\n[[bin]]\nname = "{Path(name).stem}"\npath = "src/cli/{name}"\n'
        manifest.write_text(cargo)
        shutil.copy2(WORK / "local/parity_probe.rs", reference / "crates/chan-core/tests/appleman_parity_probe.rs")
        yield reference


def run(args, env, cwd=CORE, expected=0):
    result = subprocess.run(args, cwd=cwd, env=env, text=True, capture_output=True)
    print(result.stdout, end="")
    if result.returncode != expected:
        print(result.stderr, file=sys.stderr)
        raise RuntimeError(f"Unexpected exit {result.returncode}: {args}")
    return result.stdout + result.stderr


def baseline_value(value):
    # A disabled extreme flag is new schema metadata, not a structural change.
    # True flags are deliberately retained so compatibility failures stay visible.
    if isinstance(value, dict):
        return {k: baseline_value(v) for k, v in value.items()
                if not (k == "is_extreme" and v is False)}
    if isinstance(value, list):
        return [baseline_value(v) for v in value]
    return value


def main():
    artifacts = Path(os.environ.get("CHAN_ARTIFACT_DIR") or os.environ.get("CHAN_CHECK_DIR") or tempfile.mkdtemp(prefix="chan-core-check-"))
    artifacts.mkdir(parents=True, exist_ok=True)
    manifest = json.loads((ROOT / "data/manifests/chan-core-tg26048-fixture-v1.json").read_text())
    assert hashlib.sha256(FIXTURE.read_bytes()).hexdigest() == manifest["sha256"]
    # The real-data library tests consume 8000 bars; the four parity cases each
    # consume the first 2500 of those bars. Report the actual input subset.
    from itertools import islice
    used_fixture = artifacts / "used_fixture.csv"
    with FIXTURE.open(newline="") as source, used_fixture.open("w", newline="") as dest:
        reader = csv.DictReader(source)
        writer = csv.DictWriter(dest, fieldnames=reader.fieldnames)
        writer.writeheader()
        used_rows = list(islice(reader, 8000))
        writer.writerows(used_rows)
    assert len(used_rows) == 8000
    env = dict(os.environ, CARGO_TARGET_DIR=str(ROOT / "data/cache/cargo-target/chan-core-integrated"),
               CHAN_TEST_DATA_DIR=str(FIXTURE.parent), CHAN_FIXTURE_CSV=str(used_fixture), CHAN_STAGE2_CONFIG=str(WORK / "local/appleman-stage2.toml"))
    import pyarrow.parquet as pq
    fx_manifest = json.loads((ROOT / "data/manifests/fx-pilot-v1-usdchf-2015-15m.json").read_text())
    fx_path = ROOT / fx_manifest["path"]
    assert hashlib.sha256(fx_path.read_bytes()).hexdigest() == fx_manifest["sha256"]
    fx_rows = pq.read_table(fx_path).to_pylist()
    fx_csv = artifacts / "usdchf_bid_ask.csv"
    columns = [f"{side}_{field}" for side in ("bid", "ask") for field in ("open", "high", "low", "close")]
    with fx_csv.open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["time", *columns])
        for row in fx_rows:
            writer.writerow([row["open_time"].strftime("%Y-%m-%d %H:%M:%S"), *[row[c] for c in columns]])
    extreme_metrics = artifacts / "extreme_metrics.json"
    env.update(CHAN_EXTREME_CSV=str(fx_csv), CHAN_EXTREME_METRICS=str(extreme_metrics))
    env.pop("CHAN_PARITY_PATH", None)
    run(["cargo", "check", "--locked", "--offline", "--workspace", "--all-targets"], env)
    tests = run(["cargo", "test", "--locked", "--offline", "--lib"], env)
    totals = re.search(r"test result: ok\. (\d+) passed; (\d+) failed", tests)
    assert totals and int(totals[2]) == 0
    run(["cargo", "test", "--locked", "--offline", "--test", "public_api_compile"], env)
    extreme_tests = run(["cargo", "test", "--locked", "--offline", "--test", "extreme_klines", "--", "--nocapture"], env)
    extreme_totals = re.search(r"test result: ok\. (\d+) passed; (\d+) failed", extreme_tests)
    assert extreme_totals and int(extreme_totals[2]) == 0
    measured = json.loads(extreme_metrics.read_text())
    assert len(measured) == 4 and all(row["bars"] == len(fx_rows) for row in measured)
    # Missing Python baselines must fail, with or without an explicit data directory.
    for explicit in (False, True):
        missing_env = dict(env)
        if not explicit:
            missing_env.pop("CHAN_TEST_DATA_DIR", None)
        command = ["cargo", "test", "--locked", "--offline", "--test", "integration_bar_by_bar_test", "test_bar_by_bar", "--", "--exact", "--nocapture"]
        result = run(command, missing_env, expected=101)
        assert "Python baselines missing" in result
    streams = []
    with reference_core() as reference:
        for label, core in [("reference", reference), ("patched", CORE)]:
            path = artifacts / f"{label}.jsonl"
            probe_env = dict(env, CHAN_PARITY_PATH=str(path))
            if label == "reference":
                probe_env["CARGO_TARGET_DIR"] = str(ROOT / "data/cache/cargo-target/chan-core-original")
            run(["cargo", "test", "--locked", "--offline", "--test", "appleman_parity_probe", "--", "--exact", "appleman_bar_by_bar_probe"], probe_env, cwd=core)
            streams.append(path)
    compared = 0
    with streams[0].open() as original, streams[1].open() as patched:
        from itertools import zip_longest
        for line_no, (a, b) in enumerate(zip_longest(original, patched), 1):
            assert a is not None and b is not None, f"different stream lengths at {line_no}"
            assert baseline_value(json.loads(a)) == baseline_value(json.loads(b)), f"Appleman snapshot mismatch at record {line_no}"
            compared += 1
    assert compared == 4 * 2500
    result = {"metrics": {
        "rust_lib_tests_passed": {"value": int(totals[1]), "unit": "tests"},
        "extreme_integration_tests_passed": {"value": int(extreme_totals[1]), "unit": "tests"},
        "appleman_snapshot_records_equal": {"value": compared, "unit": "bar-config records"},
        "missing_python_baseline_guards": {"value": 2, "unit": "checks"}
    }, "used_data": [{"dataset": manifest["id"], "path": str(used_fixture)},
                     {"dataset": fx_manifest["id"], "path": str(fx_path)}]}
    for row in measured:
        for name in ("extreme_klcs", "klcs", "bis", "segments", "bsps"):
            result["metrics"][f"usdchf_{row['side']}_ratio{int(row['ratio'])}_{name}"] = {"value": row[name], "unit": "count"}
    output = Path(os.environ.get("CHAN_RESULT_PATH", artifacts / "result.json"))
    output.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n")
    print(json.dumps(result, ensure_ascii=False))


if __name__ == "__main__":
    main()
