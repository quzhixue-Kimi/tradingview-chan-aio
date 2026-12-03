# API 指南

## 导入

```rust
// 快速上手
use chan_core::prelude::*;

// 或按需导入
use chan_core::config::ChanConfig;
use chan_core::engine::ChanEngine;
use chan_core::multi_chan::{CMultiChan, CMultiChanBuilder};
use chan_core::BarData;
use chan_core::common::CFreq;
```

## 频率 (CFreq)

```rust
use chan_core::common::CFreq;

let f1 = CFreq::parse("1m")?;       // 1 分钟
let f5 = CFreq::parse("5m")?;       // 5 分钟
let f15 = CFreq::parse("15m")?;     // 15 分钟
let all = CFreq::from_str_list("1m,5m,15m")?;
```

## 单周期 API (ChanEngine)

### 创建与初始化

```rust
let mut engine = ChanEngine::new(ChanConfig::default());
```

### 推进 K 线

```rust
engine.push_bar(CFreq::parse("1m")?, &bar)?;
```

### 读取结果

```rust
let ctx = engine.context();             // &AnalysisContext

// 结构数量
ctx.kline_units_len()                   // K 线单元数
ctx.bis.len()                           // 笔数
ctx.segs.len()                          // 线段数
ctx.bzs.len()                           // 笔中枢数
ctx.szs.len()                           // 段中枢数

// 买卖点列表 (从旧到新)
engine.get_bsp_list()                   // 全部笔级主 BSP
engine.get_seg_bsp_list()               // 全部线段级主 BSP

// 最新买卖点 (单条)
engine.latest_bsp()
engine.latest_seg_bsp()

// 买卖点数量
engine.bi_bsp_count()
engine.seg_bsp_count()

// 关联一类买卖点
engine.get_relate_bsp1(&info)           // 笔级 2/3 类 BSP 的关联 T1/T1P
engine.get_seg_relate_bsp1(&info)       // 线段级 2/3 类 BSP 的关联 T1/T1P

```

`get_bsp_list()` / `get_seg_bsp_list()` 返回全部主 BSP，顺序为旧到新。`latest_bsp()` / `latest_seg_bsp()` 返回最新单条主 BSP。

`BspInfo.element` 和 `BspInfo.relate_bsp1_element` 是原始字段；`info.bi_idx()` / `info.seg_idx()` / `info.element_idx()` / `info.relate_bsp1_idx()` 是语义化读取方法。

### 对象交叉查找

交叉访问统一通过 `ChanEngine` 按索引查询：

```rust
// KLU / KLC
engine.klu(klu_idx)
engine.klc(klc_idx)
engine.klu_klc(klu_idx)                // KLU 所属 KLC
engine.klc_klus(klc_idx)               // KLC 覆盖的 KLU 切片
engine.prev_klc(klc_idx)
engine.next_klc(klc_idx)

// BI
engine.bi(bi_idx)
engine.prev_bi(bi_idx)
engine.next_bi(bi_idx)                 // 下一笔
engine.bi_begin_klc(bi_idx)            // 起始 KLC
engine.bi_end_klc(bi_idx)              // 结束 KLC
engine.bi_begin_klu(bi_idx)            // 起始 KLU
engine.bi_end_klu(bi_idx)              // 结束 KLU
engine.bi_parent_seg(bi_idx)           // 所属线段
engine.bi_bsp(bi_idx)                  // 笔尾主 BSP

// SEG / SEGSEG
engine.seg(seg_idx)
engine.next_seg(seg_idx)
engine.seg_start_bi(seg_idx)           // 起始笔
engine.seg_end_bi(seg_idx)             // 结束笔
engine.seg_bi_list(seg_idx)            // 覆盖笔列表
engine.seg_zs_list(seg_idx)            // 挂接中枢列表
engine.seg_parent_seg(seg_idx)         // 所属上级线段
engine.seg_bsp(seg_idx)                // 线段尾主 BSP

engine.segseg(segseg_idx)
engine.next_segseg(segseg_idx)
engine.segseg_start_seg(segseg_idx)
engine.segseg_end_seg(segseg_idx)
engine.segseg_seg_list(segseg_idx)
engine.segseg_zs_list(segseg_idx)

// ZS / SEGZS
engine.zs(zs_idx)
engine.zs_begin_bi(zs_idx)             // 起始笔
engine.zs_end_bi(zs_idx)               // 结束笔
engine.zs_bi_in(zs_idx)                // 进入中枢的笔
engine.zs_bi_out(zs_idx)               // 离开中枢的笔
engine.zs_bi_list(zs_idx)              // 覆盖笔列表
engine.zs_sub_zs_list(zs_idx)          // 子中枢列表

engine.segzs(segzs_idx)
engine.segzs_begin_seg(segzs_idx)
engine.segzs_end_seg(segzs_idx)
engine.segzs_seg_in(segzs_idx)
engine.segzs_seg_out(segzs_idx)
engine.segzs_seg_list(segzs_idx)
engine.segzs_sub_zs_list(segzs_idx)

// BSP
engine.bsp_klu(&info)                  // BSP 所在 KLU
engine.bsp_bi(&info)                   // 笔级 BSP 所在笔
engine.bsp_seg(&info)                  // 线段级 BSP 所在线段
```

跨周期 KLU 关系通过 `CMultiChan` 查询：

```rust
multi.klu_parent(&child_freq, child_klu_idx, &parent_freq)     // 父级别 KLU
multi.klu_children(&parent_freq, parent_klu_idx, &child_freq)  // 次级别 KLU 列表
```

### 快照与恢复

```rust
let snapshot = engine.capture_snapshot();
engine.restore_snapshot(&snapshot);
```

## 多周期 API

### CMultiChanBuilder

```rust
let freqs = CFreq::from_str_list("1m,5m,15m,30m")?;
let base = freqs.iter().min_by_key(|f| f.to_seconds()).copied().unwrap();

let multi = CMultiChan::builder(base)
    .with_level(CFreq::parse("5m")?, config_5m)    // 单周期配置
    .with_shared_config(freqs.iter().copied(), ChanConfig::default())  // 批量同名配置
    .enable_auto_snapshot(true)                     // 启用自动快照 (默认)
    .with_trigger_step(true)                        // 覆盖 trigger_step
    .with_timeline_stride(1440)                     // 时间线步长 (基础 bar 数)
    .build()?;
```

### CMultiChan

```rust
// 推进
multi.push_bar(&bar)?;

// 读取视图
let view = multi.view(CFreq::parse("5m")?).expect("5m engine exists");
for view in multi.iter_views() {
    println!("{}", view.freq());
    println!("{}", view.context().kline_units_len());
    println!("{:?}", view.config());
    println!("{:?}", view.engine().bi_bsp_count());
}

// 引擎访问
multi.get_engine_by_freq(&freq)               // Option<&ChanEngine>
multi.get_freqs()                             // &[CFreq] (从小到大)
multi.base_freq()                             // CFreq
```

### EngineView

```rust
view.freq()                  // CFreq
view.context()               // &AnalysisContext
view.config()                // &ChanConfig
view.engine()                // &ChanEngine
```

## 持久化 API

### 序列化

```rust
// 到 Vec<u8>
let bytes: Vec<u8> = multi.persist_state_to_bytes()?;

// 到 writer
multi.persist_state(&mut writer)?;
```

### 恢复

```rust
// 恢复到持久化尾部
let restored = CMultiChan::restore_state(reader, None)?;

// 恢复到指定 bar_id
let restored = CMultiChan::restore_state(reader, Some(target_bar_id))?;

// 按时间戳恢复
let (restored, anchor_ts) = CMultiChan::restore_state_at_ts(reader, target_ts)?;

// 按时间戳恢复并回放
let restored = CMultiChan::restore_state_with_replay_ts(
    reader,
    target_ts,
    replay_bars,
)?;
```

## 数据结构

### BarData

```rust
let bar = BarData::new(dt, open, high, low, close, volume);
// dt: DateTime<Utc>
// open/high/low/close/volume: f64
```

## 运行示例

```bash
cargo run --example getting_started
cargo run --example multi_chan
cargo run --example multi_chan_perf --release
cargo run --example config_demo
cargo run --example perf_test -- --input test_data/klu_1m.csv --limit 500000
```

## 附录：兼容与内部入口

这些 API 虽然当前可以访问，但是不建议业务代码使用。

### 兼容与底层入口

```rust
engine.add_single_klu(&klu)?;          // KLineUnit 推进入口别名
engine.add_bar(freq, &bar)?;           // BarData 推进入口别名

multi.trigger_load(&bar)?;
multi.trigger_load_bar(&bar)?;
multi.get_kl_data(&freq)               // Option<&ChanEngine>
multi.get_kl_data_mut(&freq)           // Option<&mut ChanEngine>
multi.lv_list()                        // &[CFreq]

CMultiChanBuilder::new(base)
    .with_levels_from_config(freqs, config)
    .with_auto_snapshot(true)
    .build()?;
```

### 底层推进与派生

```rust
use chan_core::internal::engine::ChanEngineInternalExt;
use chan_core::domain::KLineUnit;

engine.on_bar(&klu)?;
engine.apply_bar(&freq, &bar)?;
engine.apply_aligned_bar(&freq, &bar, is_final)?;
engine.cal_seg_and_zs()?;
engine.refresh_local_bi_level_structures_from_current_bis(false)?;
```

### 调试与状态访问

```rust
use chan_core::internal::engine::ChanEngineInternalExt;

engine.context_mut()
engine.need_cal_step_by_step()
engine.last_sure_seg_start_bi_idx()
engine.last_sure_segseg_start_bi_idx()
engine.kline_processor_state()
engine.latest_bi_bsp_source_index()
engine.bi_bsp_last_stable_klu_index()
engine.bsp_last_sure_pos()
engine.seg_bsp_last_sure_pos()

multi.get_engine(index)                       // Option<&ChanEngine>
multi.get_engine_mut_by_freq(&freq)           // Option<&mut ChanEngine>
multi.set_auto_snapshot_enabled(false);
multi.set_timeline_stride(0)?;
multi.timeline_stride()
multi.rollback_uncommitted();
multi.rollback_unsure();
```

### BSP 兼容读法

```rust
use chan_core::internal::engine::ChanEngineInternalExt;

engine.bi_bsp_infos()                         // Vec<BspInfo>
engine.seg_bsp_infos()                        // Vec<BspInfo>
engine.latest_bi_bsp_info()                   // Option<BspInfo>
engine.latest_seg_bsp_info()                  // Option<BspInfo>
engine.bi_bsp_related_bsp1_info(&info)        // Option<BspInfo>
engine.seg_bsp_related_bsp1_info(&info)       // Option<BspInfo>
```

### 对齐器内部类型

```rust
use chan_core::internal::multi_chan::{AlignedBar, MultiTimeframeAligner};

let freqs = CFreq::from_str_list("1m,5m,15m")?;
let base = freqs.iter().min_by_key(|f| f.to_seconds()).copied().unwrap();
let mut aligner = MultiTimeframeAligner::new(freqs, Some(base))?;

let aligned: Vec<AlignedBar> = aligner.on_bar(&bar)?;
```
