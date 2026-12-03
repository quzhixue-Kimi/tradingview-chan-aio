# chan-core-py 0.2.3 — maintained native binding

Derived from Appleman's Telegram message 23121 (not authored as a Qitongwei binding).
Core source is the project's maintained `chan-core`; no second algorithm implementation.
Apache-2.0; original donor archived in sandbox with its wheel retained as historical material.

## Validated platform and installation

Validated: CPython 3.14, macOS arm64; PyO3 0.30.1; maturin 1.16.0; release profile.
Other platforms/interpreters have not been certified. Old donor Windows cp312 wheel is not this release.
From repo root, after building the lab:

```sh
CARGO_TARGET_DIR="$PWD/data/cache/chan-core-python-target" .venv/bin/maturin build --release --locked --manifest-path sandbox/chan-core/work/crates/chan-core-py/Cargo.toml -i .venv/bin/python -o data/artifacts/chan-core-python-wheels
.venv/bin/python -m pip install --no-deps data/artifacts/chan-core-python-wheels/chan_core_py-0.2.3-cp314-cp314-macosx_11_0_arm64.whl
```

The root requirements-tools and shared lock pin the builder. The local wheel is tracked by source/lock/wheel hashes in acceptance records, not installed from PyPI.

## Simple explicit backend selection

```python
from chan_core_py import create_engine
from datetime import datetime, timezone
engine = create_engine('chan_core', freq_seconds=900)
# Or use the fixed Python engine; config is its OWN validated dictionary:
# engine = create_engine('chan_py', freq_seconds=900,
#                        python_source='/path/to/vendor/chan.py-main', config={})
engine.push_bar(datetime(2024, 1, 1, 0, 15, tzinfo=timezone.utc),
                1.1, 1.101, 1.099, 1.1005, 0.0)
print(engine.counts(), engine.bsps())
```

Pass volume explicitly in this shared interface: zero above means known zero, not missing volume.
Common time is the availability timestamp of a completed bar; align source data BEFORE feeding.
The facade supports single timeframe 1m/5m/15m/30m/1h. It never silently falls back.
Config dictionaries are NOT claimed identical across algorithms; Rust takes ChanConfig,
Python takes its own dict. Select before a run, not by transferring mutable state mid-run.
Python upstream uses top-level imports: source is explicit, conflicting imports are rejected,
search path is scoped to loading, UTC epoch is set explicitly, bytecode writes disabled on load.
Use separate processes for different fixed Python snapshots.

## Native API and performance

`ChanEngine`, `CMultiChan`, `BarGenerator`, configs and BSPs retain the donor API.
Native ChanConfig defaults are the actual core defaults (trigger_step may be False);
the research factory sets it True, and batch replay rejects explicit False.

- `engine.bis_range(start, stop)` returns OWNED read-only values, including begin/end price.
- `engine.klcs_range(start, stop)` separates merged and raw extremes, constituent bounds and FX.
- `engine.bi_metrics(idx)` queries core MACD/RSI measures without rebuilding Python objects.
- `get_bis/get_segs/get_zs`, metrics dictionaries and multi views remain full-copy diagnostics.
  Do not call full-history exporters on every bar in a large run.
- Range results remain unchanged after later engine mutation; they are not borrowed live views.

`replay_batch(timestamps_ms, opens, highs, lows, closes, volumes,
freq_seconds=60, config=None, capture_bsp=True)` accepts columns, validates all inputs,
then releases the GIL. A fresh non-Send Rust engine is created and destroyed inside the
released region. There is no unsafe Send assertion and no Python callback in the loop.
Input vectors copy once; this is NOT a zero-copy claim. Incremental engine objects remain thread-affine.

ReplayResult returns per-step structural counts, final bi values and BSP topology change frames
(`changed_at` plus `bsp_changes()`, including disappearance). This captures every topology transition,
not only final state. Frames contain the complete current BSP list when topology changes;
long histories can therefore use substantial memory. `capture_bsp=False` is a counts-only
performance path and must not be used to claim a candidate dataset was generated.
BSP feature values may change without topology: change frames are NOT every-bar feature snapshots.
Full chan-quant feature formula/API equivalence remains separate acceptance work.

Naive datetime, invalid OHLCV, repeated/nonincreasing time and noncontiguous incremental indices
raise exceptions. Autofix is disabled at the boundary. Batch frequency must be positive;
shared facade restricts its supported frequencies. Price values may be negative where the market permits.
Native BarData retains historical default volume=0 for compatibility; callers must supply known volume,
or use explicit missing-data handling before invoking volume-dependent computations.

## Validation and limits

Run root shared Python on `sandbox/chan-core/work/local/check_python.py`.
It builds and installs the wheel, runs contract tests, compares every batch step with
incremental Rust, checks multi timeframe use, compares facade diagnostics to fixed chan.py,
and measures counts-only batch versus a separate pure Rust executable (same synthetic input).
Existing core checks independently compare the maintained engine to its archived original.
These are structural/API tests, not financial replication or full Python algorithm equivalence.
Details and actual timings live in the generated L0007 report and acceptance JSON.

The source donor's API.md is historical API inventory; differences above and tests take precedence.

`ChanConfig.to_dict()` uses the standard-library JSON representation, including explicit string infinity used by the core serializer. No optional PyYAML install is required; `from_json` accepts that same representation.
