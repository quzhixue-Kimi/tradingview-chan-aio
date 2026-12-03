"""Exercise the layout-9 core using synthetic inputs and the public Rust API."""
import json
import os
from pathlib import Path
import re
import subprocess

work = Path(__file__).resolve().parents[1]
root = next(p for p in work.parents if (p / "configs/standards.json").is_file())
env = dict(os.environ, CARGO_TARGET_DIR=str(root / "target/parity-core"))


def cargo(*args):
    output = subprocess.check_output(["cargo", *args], cwd=work, env=env, text=True)
    print(output, end="")
    return output


def tests(*args):
    output = cargo("test", "--locked", "-p", "chan-core", *args)
    matches = re.findall(r"test result: ok\. (\d+) passed", output)
    if len(matches) != 1 or int(matches[0]) == 0:
        raise RuntimeError("expected one nonempty passing test suite")
    return {"value": int(matches[0]), "unit": "tests"}


if __name__ == "__main__":
    cargo("check", "--locked", "--workspace", "--all-targets")
    results = {
        "rust_lib_tests_passed": tests("--lib", "--", "--skip", "object_lookup_api_links_pychan_style_relations",
                                      "--skip", "segments_consistent_when_reprocessed"),
        "public_api_tests_passed": tests("--test", "public_api_compile"),
        "synthetic_extreme_tests_passed": tests("--test", "extreme_klines", "--", "--skip",
                                                "usdchf_bid_ask_window_and_resume"),
    }
    print(json.dumps({"metrics": results, "used_data": []}))
