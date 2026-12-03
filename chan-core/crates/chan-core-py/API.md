# chan-core-py API Reference

Python bindings for the Chan Theory (缠论) multi-timeframe technical analysis engine.

```python
from chan_core_py import *
```

---

## Module-level function

### `freq_start_time(dt, freq) -> datetime`

Return the period start time containing the given datetime.

| Param | Type | Description |
|-------|------|-------------|
| `dt` | `datetime` | Any UTC datetime |
| `freq` | `CFreq` | Target frequency |

---

## `BarData`

Single K-line bar. Wraps `chan_core::pipeline::bar_generator::BarData`.

```python
BarData(dt: datetime, open: float, high: float, low: float, close: float, volume: float = 0.0)
```

| Property | Type | Access |
|----------|------|--------|
| `dt` | `datetime` | getter |
| `open` | `float` | getter |
| `high` | `float` | getter |
| `low` | `float` | getter |
| `close` | `float` | getter |
| `volume` | `float` | getter |

---

## `KLineUnit`

Internal K-line unit with index and optional metrics. Wraps `chan_core::domain::structs::KLineUnit`.

```python
KLineUnit(idx: int, freq: CFreq, timestamp_ms: int,
          open: float, high: float, low: float, close: float,
          volume: float = 0.0, autofix: bool = True)
```

| Property | Type | Access |
|----------|------|--------|
| `idx` | `int` | getter |
| `time` | `int` | getter (Unix ms timestamp) |
| `open` | `float` | getter |
| `high` | `float` | getter |
| `low` | `float` | getter |
| `close` | `float` | getter |
| `volume` | `float` | getter |

| Method | Returns | Description |
|--------|---------|-------------|
| `get_parent_klc_idx()` | `int` or `None` | Parent merged K-line index |

---

## `CFreq`

Frequency definition. Supports equality and hashing.

```python
CFreq(seconds: int)
```

| Property | Type | Access |
|----------|------|--------|
| `seconds` | `int` | getter |

| Static method | Returns | Description |
|---------------|---------|-------------|
| `CFreq.parse(s)` | `CFreq` | Parse shorthand: `"1m"`, `"3m"`, `"5m"`, `"15m"`, `"30m"`, `"1h"`/`"60m"`, `"4h"`, `"1d"`, `"1w"` |
| `CFreq.from_str_list(s)` | `list[CFreq]` | Comma-separated: `"1m,5m,30m"` |
| `CFreq.from_kl_type(s)` | `CFreq` | From KLineType name or shorthand |

`from_kl_type` accepts: `"Min1"`/`"1m"`, `"Min3"`/`"3m"`, `"Min5"`/`"5m"`, `"Min15"`/`"15m"`, `"Min30"`/`"30m"`, `"Min60"`/`"60m"`/`"1h"`, `"Hour4"`/`"4h"`, `"Day"`/`"1d"`.

---

## `BSPointType`

Enum of buy/sell point types. Supports equality and hashing.

| Class attribute | `.value()` | Description |
|-----------------|------------|-------------|
| `BSPointType.T1` | `"1"` | Type-1 (first kind) |
| `BSPointType.T1P` | `"1p"` | Type-1P |
| `BSPointType.T2` | `"2"` | Type-2 (second kind) |
| `BSPointType.T2S` | `"2s"` | Type-2S |
| `BSPointType.T3A` | `"3a"` | Type-3A (third kind, variant A) |
| `BSPointType.T3B` | `"3b"` | Type-3B (third kind, variant B) |
| `BSPointType.VARIANTS` | — | `list[BSPointType]` of all six |

| Method | Returns |
|--------|---------|
| `value()` | `str` — lowercase type string |

---

## `ChanConfig`

Full hierarchical configuration for the Chan analysis engine.

### Constructors & factories

```python
ChanConfig()                              # defaults
ChanConfig.default()                      # same

ChanConfig.from_path(path)               # from .toml / .yaml / .json file
ChanConfig.from_chan_configs_yaml(path, name)  # named config from multi-config YAML
ChanConfig.from_yaml(s)                  # from YAML string
ChanConfig.from_json(s)                  # from JSON string
ChanConfig.from_toml(s)                  # from TOML string
```

### Serialization

| Method | Returns | Description |
|--------|---------|-------------|
| `to_yaml()` | `str` | |
| `to_json()` | `str` | |
| `to_toml()` | `str` | |
| `to_dict()` | `dict` | Requires `pyyaml` |
| `save_to_path(path)` | — | Format from file extension |
| `validate()` | — | Raises `ValueError` on invalid |

### Bi (笔) config

| Property | Type | Setter | Values |
|----------|------|--------|--------|
| `bi_algo` | `str` | `set_bi_algo` | `"normal"`, `"fx"` |
| `is_strict` | `bool` | `set_is_strict` | |
| `gap_as_kl` | `bool` | `set_gap_as_kl` | |
| `bi_end_is_peak` | `bool` | `set_bi_end_is_peak` | |
| `bi_allow_sub_peak` | `bool` | `set_bi_allow_sub_peak` | |
| `bi_fx_check` | `str` | *(read-only)* | |

### Seg (线段) config

| Property | Type | Setter | Values |
|----------|------|--------|--------|
| `seg_algo` | `str` | `set_seg_algo` | `"chan"`, `"1+1"`, `"break"` |
| `left_seg_method` | `str` | `set_left_seg_method` | `"all"`, `"peak"` |

### ZS (中枢) config

| Property | Type | Setter | Values |
|----------|------|--------|--------|
| `zs_algo` | `str` | `set_zs_algo` | `"normal"`, `"over_seg"`, `"auto"` |
| `zs_combine_mode` | `str` | `set_zs_combine_mode` | `"zs"`, `"peak"` |
| `need_combine` | `bool` | `set_need_combine` | |
| `one_bi_zs` | `bool` | `set_one_bi_zs` | |

### Global config

| Property | Type | Setter |
|----------|------|--------|
| `trigger_step` | `bool` | `set_trigger_step` |
| `skip_step` | `int` | `set_skip_step` |
| `kl_data_check` | `bool` | `set_kl_data_check` |
| `print_warning` | `bool` | `set_print_warning` |
| `max_kl_misalign_cnt` | `int` | *(read-only)* |
| `max_kl_inconsistent_cnt` | `int` | *(read-only)* |
| `auto_skip_illegal_sub_lv` | `bool` | *(read-only)* |

### Indicator config

| Property | Type | Setter | Default |
|----------|------|--------|---------|
| `macd_fast` | `int` | `set_macd_fast` | 12 |
| `macd_slow` | `int` | `set_macd_slow` | 26 |
| `macd_signal` | `int` | `set_macd_signal` | 9 |
| `boll_period` | `int` | `set_boll_period` | |
| `boll_std_dev` | `float` | `set_boll_std_dev` | |
| `rsi_period` | `int` | `set_rsi_period` | |

### BSP (买卖点) config — properties

| Property | Type | Description |
|----------|------|-------------|
| `divergence_rate` | `float` | Divergence threshold (read-only) |
| `min_zs_cnt` | `int` | Min zhongshu count (read-only) |
| `bsp1_only_multibi_zs` | `bool` | BSP1 requires multi-bi zhongshu (read-only) |
| `macd_algo` | `str` | `"Peak"`, `"Slope"`, or `"Area"` (read-only) |
| `max_bs2_rate` | `float` | Max BS2 pullback rate (read-only) |
| `has_bi_buy_target_types` | `bool` | Whether bi buy targets non-empty |
| `has_seg_buy_target_types` | `bool` | Whether seg buy targets non-empty |

### BSP config — setter methods (apply to both bi & seg levels)

| Method | Description |
|--------|-------------|
| `set_divergence_rate(v)` | Set bi+seg buy & sell divergence rate |
| `set_min_zs_cnt(v)` | Set bi+seg buy & sell min zhongshu count |
| `set_bsp1_only_multibi_zs(v)` | Set bi+seg buy & sell BSP1 multi-bi requirement |
| `set_max_bs2_rate(v)` | Set bi+seg max BS2 pullback rate |
| `set_macd_algo(s)` | Set bi+seg buy & sell MACD algorithm (`"Peak"`, `"Slope"`, `"Area"`) |
| `set_bsp2_follow_1(v)` | Set bi+seg T2 follows T1 direction |
| `set_bsp3_follow_1(v)` | Set bi+seg T3 follows T1 direction |
| `set_bs1_peak(v)` | Set bi+seg BS1 peak requirement |

### BSP target type methods

| Method | Description |
|--------|-------------|
| `add_bi_buy_target_type("1")` | Add type to bi-level buy targets |
| `add_bi_sell_target_type("2")` | Add type to bi-level sell targets |
| `add_seg_buy_target_type("1")` | Add type to seg-level buy targets |
| `add_seg_sell_target_type("2")` | Add type to seg-level sell targets |

Accepted type strings: `"1"`, `"1p"`, `"2"`, `"2s"`, `"3a"`, `"3b"`.

---

## `BspInfo`

Read-only buy/sell point snapshot. Wraps `chan_core::domain::structs::BspInfo`.

| Property | Type | Access |
|----------|------|--------|
| `element` | `int` | getter — Bi/Seg element index |
| `klu_idx` | `int` | getter — K-line unit index at BSP location |
| `is_buy` | `bool` | getter — `True` = buy, `False` = sell |
| `is_segbsp` | `bool` | getter — `True` if segment-level |
| `is_target` | `bool` | getter — `True` if matches target type filter |
| `types` | `list[str]` | getter — e.g. `["1", "2"]` |
| `relate_bsp1_element` | `int` or `None` | getter — related BSP1 element index |
| `features` | `dict[str, float]` | getter — ML feature map |
| `divergence_rate` | `float` | getter |

---

## `Bi`

Read-only stroke (笔). Includes both merged K-line indices and raw K-line unit indices.

| Property | Type | Access | Description |
|----------|------|--------|-------------|
| `idx` | `int` | getter | Stroke index |
| `begin_klc_idx` | `int` | getter | Start merged K-line index (klc_id) |
| `end_klc_idx` | `int` | getter | End merged K-line index (klc_id) |
| `begin_klu_idx` | `int` or `None` | getter | Start raw K-line unit index (klu_id) |
| `end_klu_idx` | `int` or `None` | getter | End raw K-line unit index (klu_id) |
| `direction` | `str` | getter | `"UP"` or `"DOWN"` |
| `is_sure` | `bool` | getter | Whether confirmed |

> `begin_klu_idx` / `end_klu_idx` are the peak-KLU positions within the begin/end merged K-line. Resolved lazily from the Rust `Element` trait; `None` if the endpoint is not yet formed.

---

## `Seg`

Read-only segment (线段). Used for both bi-level segments (`CSeg<CBi>`) and segment-level segments (`CSeg<CSeg<CBi>>` / SegSeg).

| Property | Type | Access | Description |
|----------|------|--------|-------------|
| `idx` | `int` | getter | Segment index |
| `begin_klc_idx` | `int` | getter | Start element index (Bi index for bi-level Seg; Seg index for SegSeg) |
| `end_klc_idx` | `int` | getter | End element index |
| `begin_klu_idx` | `int` or `None` | getter | Start raw K-line unit index |
| `end_klu_idx` | `int` or `None` | getter | End raw K-line unit index |
| `direction` | `str` | getter | `"UP"` or `"DOWN"` |
| `is_sure` | `bool` | getter | Whether confirmed |

> `begin_klu_idx` / `end_klu_idx` resolve transitively through the inner element chain to the actual K-line unit. Resolved eagerly at construction via `Element::get_begin_klu` / `get_end_klu`.

---

## `ZS`

Read-only zhongshu (中枢). klu_idx fields are stored directly on the Rust `CZS` struct.

| Property | Type | Access |
|----------|------|--------|
| `begin_klu_idx` | `int` | getter |
| `end_klu_idx` | `int` | getter |
| `low` | `float` | getter |
| `high` | `float` | getter |
| `mid` | `float` | getter — `(high + low) / 2` |
| `is_sure` | `bool` | getter |
| `direction` | `str` | getter — `"UP"` or `"DOWN"` |

---

## `AnalysisContext`

Eager snapshot of all analysis results for one timeframe. Returned by `EngineView.context`.

| Property | Type | Access |
|----------|------|--------|
| `klu_count` | `int` | getter |
| `klc_count` | `int` | getter |
| `bi_count` | `int` | getter |
| `seg_count` | `int` | getter |
| `zs_count` | `int` | getter (bi-level) |
| `segs_seg_count` | `int` | getter (segment-level segments) |
| `seg_zs_count` | `int` | getter (segment-level zhongshu) |
| `bis` | `list[Bi]` | getter — all strokes |
| `segs` | `list[Seg]` | getter — all bi-level segments |
| `segs_seg` | `list[Seg]` | getter — all segment-level segments (SegSeg) |
| `bzs` | `list[ZS]` | getter — all bi-level zhongshu |
| `szs` | `list[ZS]` | getter — all segment-level zhongshu |

---

## `EngineView`

Read-only snapshot of one timeframe within `CMultiChan`.

| Property | Type | Access |
|----------|------|--------|
| `freq` | `CFreq` | getter |
| `config` | `ChanConfig` | getter |
| `context` | `AnalysisContext` | getter — full analysis state |
| `klu_count` | `int` | getter — shortcut to `context.klu_count` |
| `klc_count` | `int` | getter — shortcut |
| `bi_count` | `int` | getter — shortcut |
| `seg_count` | `int` | getter — shortcut |
| `zs_count` | `int` | getter — shortcut |
| `bi_bsp_count` | `int` | getter |
| `seg_bsp_count` | `int` | getter |
| `segs_seg_count` | `int` | getter — shortcut |
| `seg_zs_count` | `int` | getter — shortcut |
| `bi_bsps` | `list[BspInfo]` | getter — all bi-level BSPs |
| `seg_bsps` | `list[BspInfo]` | getter — all seg-level BSPs |

---

## `BarGenerator`

Synthesizes higher-timeframe bars from lower-timeframe input.

```python
BarGenerator(base_freq: CFreq, target_freq: CFreq)
```

| Method | Returns | Description |
|--------|---------|-------------|
| `update(bar: BarData)` | `BarData` or `None` | Feed one base bar; returns completed target bar if ready |

---

## `ChanEngine`

Single-timeframe analysis engine.

```python
ChanEngine()           # default config
ChanEngine(config)     # with custom ChanConfig
```

### Data input

| Method | Description |
|--------|-------------|
| `on_bar(idx, freq, timestamp_ms, open, high, low, close, volume=0.0)` | Process raw OHLCV |
| `on_bar_data(idx, freq, bar)` | Process from `BarData` |
| `push_bar(freq, bar)` | Auto-index convenience wrapper |

### Post-processing

| Method | Description |
|--------|-------------|
| `cal_seg_and_zs()` | Run segment & zhongshu calculation |

### Count methods (return `int`)

| Method |
|--------|
| `klu_count()` |
| `klc_count()` |
| `bi_count()` |
| `seg_count()` |
| `bi_bsp_count()` |
| `seg_bsp_count()` |

### BSP info (getters)

| Property | Type | Order |
|----------|------|-------|
| `bi_bsp_infos` | `list[BspInfo]` | oldest first |
| `seg_bsp_infos` | `list[BspInfo]` | oldest first |
| `bi_bsp_infos_latest_first` | `list[BspInfo]` | newest first |
| `seg_bsp_infos_latest_first` | `list[BspInfo]` | newest first |

### BSP info (methods)

| Method | Returns |
|--------|---------|
| `latest_bi_bsp_info()` | `BspInfo` or `None` |
| `latest_seg_bsp_info()` | `BspInfo` or `None` |

### Component accessors (methods)

| Method | Returns |
|--------|---------|
| `get_bis()` | `list[Bi]` — all strokes |
| `get_segs()` | `list[Seg]` — all bi-level segments |
| `get_zs()` | `list[ZS]` — all bi-level zhongshu |
| `get_klu_metrics_dicts()` | `list[dict]` — KLU data with MACD/BOLL/RSI/KDJ/trend |
| `get_candle_dicts()` | `list[dict]` — KLU OHLCV only (no indicators) |

### `get_klu_metrics_dicts()` dict keys

```
{
    "idx": int, "ts": int, "open": float, "high": float, "low": float,
    "close": float, "volume": float,
    "macd":  {"dif": float, "dea": float, "macd": float},   # optional
    "boll":  {"up": float, "down": float, "mid": float},     # optional
    "rsi":   float,                                           # optional
    "kdj":   {"k": float, "d": float, "j": float},           # optional
    "trend": {"mean_5": float, "max_10": float, ...}        # optional
}
```

### `get_candle_dicts()` dict keys

```
{"idx": int, "ts": int, "open": float, "high": float, "low": float, "close": float, "volume": float}
```

---

## `CMultiChanBuilder`

Builder for `CMultiChan`. **Not chainable** — call methods sequentially on the same object.

```python
builder = CMultiChan.builder(base_freq)
# or
builder = CMultiChanBuilder(base_freq)
```

| Method | Description |
|--------|-------------|
| `with_shared_config(freqs, config)` | Add levels with a shared `ChanConfig` |
| `with_auto_snapshot(enabled)` | Enable/disable auto snapshot (default: on) |
| `build()` | Build and return `CMultiChan` |

---

## `CMultiChan`

Multi-timeframe analysis engine. Handles bar synthesis across timeframes automatically.

### Constructor (direct)

```python
CMultiChan(lv_list: list[CFreq],
           base_freq: CFreq = None,
           config: ChanConfig = None,
           configs: dict[str, ChanConfig] = None)
```

| Param | Description |
|-------|-------------|
| `lv_list` | Frequencies, low→high |
| `base_freq` | Base freq for synthesis (default: smallest in lv_list) |
| `config` | Shared config for all levels |
| `configs` | Per-frequency config dict: `{"1m": cfg1, "5m": cfg2}` |

### Static methods

| Method | Returns |
|--------|---------|
| `CMultiChan.builder(base_freq)` | `CMultiChanBuilder` |

### Data input

| Method | Description |
|--------|-------------|
| `push_bar(bar: BarData)` | Push one base-freq bar; auto-synthesize higher timeframes |

### View access

| Method | Returns | Description |
|--------|---------|-------------|
| `view(freq)` | `EngineView` or `None` | Snapshot for one frequency |
| `iter_views()` | `list[EngineView]` | Snapshots for all frequencies |

### Properties (getters)

| Property | Type |
|----------|------|
| `freqs` | `list[CFreq]` |
| `base_freq` | `CFreq` |

### Per-frequency count methods (raise `ValueError` if freq not found)

| Method | Returns |
|--------|---------|
| `klu_count_for(freq)` | `int` |
| `klc_count_for(freq)` | `int` |
| `bi_count_for(freq)` | `int` |
| `seg_count_for(freq)` | `int` |
| `zs_count_for(freq)` | `int` |
| `bi_bsp_count_for(freq)` | `int` |
| `seg_bsp_count_for(freq)` | `int` |

### Per-frequency dict method

| Method | Returns |
|--------|---------|
| `stats_for(freq)` | `dict[str, int]` — keys: `klu_count`, `klc_count`, `bi_count`, `seg_count`, `zs_count`, `bi_bsp_count`, `seg_bsp_count`, `segs_seg_count`, `seg_zs_count` |

### Per-frequency component accessors

| Method | Returns |
|--------|---------|
| `bi_bsp_infos_for(freq)` | `list[BspInfo]` |
| `seg_bsp_infos_for(freq)` | `list[BspInfo]` |
| `get_bis_for(freq)` | `list[Bi]` |
| `get_segs_for(freq)` | `list[Seg]` |
| `get_zs_for(freq)` | `list[ZS]` |
| `get_klu_metrics_dicts_for(freq)` | `list[dict]` — same format as `ChanEngine.get_klu_metrics_dicts()` |
| `get_candle_dicts_for(freq)` | `list[dict]` — same format as `ChanEngine.get_candle_dicts()` |

---

## Usage patterns

### Single timeframe with `ChanEngine`

```python
from chan_core_py import *
from datetime import datetime, timezone

config = ChanConfig.default()
engine = ChanEngine(config)
freq = CFreq.parse("1m")

for i, bar in enumerate(bars):
    ts_ms = int(bar.dt.timestamp() * 1000)
    engine.on_bar(i, freq, ts_ms, bar.open, bar.high, bar.low, bar.close, bar.volume)

for bi in engine.get_bis():
    print(f"Bi[{bi.idx}] klu: {bi.begin_klu_idx} → {bi.end_klu_idx}")

for info in engine.bi_bsp_infos:
    print(f"BSP klu_idx={info.klu_idx} is_buy={info.is_buy} types={info.types}")
```

### Multi-timeframe with `CMultiChan`

```python
freqs = CFreq.from_str_list("1m,5m,15m")
base = freqs[0]

builder = CMultiChan.builder(base)
builder.with_shared_config(freqs, ChanConfig.default())
multi = builder.build()

for bar in base_freq_bars:
    multi.push_bar(bar)

for view in multi.iter_views():
    ctx = view.context
    print(f"\n{view.freq}: KLU={ctx.klu_count}, BI={ctx.bi_count}, SEG={ctx.seg_count}")

    for bi in ctx.bis:
        print(f"  Bi[{bi.idx}] dir={bi.direction} klu=[{bi.begin_klu_idx}, {bi.end_klu_idx}]")

    for seg in ctx.segs:
        print(f"  Seg[{seg.idx}] dir={seg.direction} klu=[{seg.begin_klu_idx}, {seg.end_klu_idx}]")

    for segseg in ctx.segs_seg:
        print(f"  SegSeg[{segseg.idx}] dir={segseg.direction} klu=[{segseg.begin_klu_idx}, {segseg.end_klu_idx}]")
```

### Bar synthesis with `BarGenerator`

```python
bar_gen = BarGenerator(CFreq.parse("1m"), CFreq.parse("5m"))
for bar in one_minute_bars:
    result = bar_gen.update(bar)
    if result:
        print(f"5m: O={result.open} H={result.high} L={result.low} C={result.close}")
```
