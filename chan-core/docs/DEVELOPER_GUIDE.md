# 开发者指南

## 构建与测试

```bash
cargo check                     # 快速编译检查
cargo build --release           # 发布构建
cargo test -- --nocapture       # 全量测试
cargo test --quiet <test_name>  # 指定测试
```

## 源码结构

```
crates/
├── chan-core/                   # 核心库
│   └── src/
│       ├── common/              # 工具类型 (CFreq, ChanError, traits)
│       ├── config/              # 配置系统 (types, serde, validation)
│       ├── domain/structs/      # 领域模型 (K线, 笔, 线段, 中枢, BSP, 快照, 指标)
│       ├── engine/              # 引擎 (core, apply, snapshot, metrics)
│       ├── infra/               # 基础设施 (tracing)
│       ├── multi_chan/          # 多周期 (aligner, builder, manager)
│       ├── persist/             # 持久化 (state, serde)
│       └── pipeline/            # 分析流水线
│           ├── bar_generator/   # K 线合成
│           ├── bi_finder/       # 笔查找 + K 线处理
│           ├── seg_finder/      # 线段查找
│           ├── zs_finder/       # 中枢查找
│           └── bsp_finder/      # 买卖点查找
├── chan-tools/                  # CLI 工具
│   └── src/bin/
│       ├── single_chan_snapshot_runner.rs
│       ├── multi_chan_snapshot_runner.rs
│       ├── multi_snapshot_perf.rs
│       └── persist_restore_runner.rs
├── tests/                       # 测试
│   ├── common/                  # 共享设施
│   ├── engine/                  # 引擎测试
│   ├── multi/                   # 多周期测试
│   ├── persist/                 # 持久化测试
│   └── regression/              # 回归测试
└── examples/                    # 示例
    ├── getting_started.rs
    ├── multi_chan.rs
    ├── multi_chan_perf.rs
    ├── perf_test.rs
    ├── config_demo.rs
    ├── bar_generator_test.rs
    ├── qjt_count_runner.rs
    └── strategy_demo5.rs
```

## 修改指南

按要修改的层次定位源码:

| 目标 | 入口 |
|------|------|
| 笔判定 | `src/pipeline/bi_finder/` |
| 线段判定 | `src/pipeline/seg_finder/` |
| 中枢判定 | `src/pipeline/zs_finder/` |
| 买卖点 | `src/pipeline/bsp_finder/` |
| 多周期调度 | `src/multi_chan/` |
| 快照与恢复 | `src/engine/` + `src/persist/` |
| 配置 | `src/config/` |
| K 线合并 | `src/pipeline/bi_finder/kline_processor.rs` |

## 核心对象

- **`ChanEngine`** (`src/engine/core.rs`) — 单周期引擎, Barrel 推进与结构更新
- **`AnalysisContext`** (`src/domain/structs/context.rs`) — 结构事实容器, 保存 K 线/笔/线段/中枢/BSP
- **`CMultiChan`** (`src/multi_chan/manager.rs`) — 多周期运行时管理
- **`CMultiChanBuilder`** (`src/multi_chan/builder.rs`) — 多周期构建器
- **`MultiTimeframeAligner`** (`src/multi_chan/aligner.rs`) — 周期对齐

## 设计原则

- **规则优先收敛到正式主路径**, 不保留平行旧路径
- **判定层纯函数化**, 状态层保持最小必要原地写入
- 修改只能在主路径一侧, 不允许旁路
- 新增逻辑不得反向污染正式 BSP 语义
- 所有结构事实统一从 `engine.context()` 读取

## 验证入口

### 结构回归

```bash
cargo test --quiet segments_consistent_when_reprocessed
cargo test --quiet capture_and_restore_preserves_klu_and_klc_tail
```

### 全量引擎回归

```bash
cargo test --quiet engine::core::tests::
```

### 性能基线

```bash
/usr/bin/time -p ./target/release/examples/perf_test --input test_data/klu_1m.csv --limit 500000
```

### 多周期对齐测试

```bash
cargo test --quiet multi_timeframe_alignment
cargo test --quiet multi_chan_auto_snapshot_timing
cargo test --quiet restore_with_timeline_replay
```

## 调试工具

CLI 快照运行器:

```bash
cargo run --bin single_chan_snapshot_runner
cargo run --bin multi_chan_snapshot_runner
cargo run --bin persist_restore_runner
cargo run --bin multi_snapshot_perf
```

## 测试数据

- `test_data/klu_1m.csv` — 主样例数据
- `test_data/rust_bi_1m.csv` — 笔回归对比
- `test_data/rust_seg_1m.csv` — 线段回归对比
- `test_data/rust_zs_1m.csv` — 中枢回归对比
- `test_data/rust_bsp_1m.csv` — BSP 回归对比
