# 架构与数据模型

## 核心层次

```
CMultiChan (多周期调度)
 ├── MultiTimeframeAligner (周期对齐)
 │    └── BarGenerator (父级 K 线聚合)
 └── ChanEngine × N (单周期引擎)
      ├── AnalysisContext (结构事实容器)
      │    ├── klus: KLineUnit 序列
      │    ├── klcs: CKLine 序列
      │    ├── bis: CBi 序列
      │    ├── segs: CSeg<CBi> 序列
      │    ├── segs_seg: CSeg<CSeg<CBi>>
      │    ├── bzs: CZS<CBi> 笔中枢
      │    ├── szs: CZS<CSeg<CBi>> 段中枢
      │    └── metric_models: 指标模型
      ├── BiFinder (笔查找)
      ├── CSegListChan<CBi> (线段列表)
      ├── CSegListChan<CSeg<CBi>> (段线段列表)
      ├── ZSList<CBi> (笔中枢列表)
      ├── ZSList<CSeg<CBi>> (段中枢列表)
      ├── KLineProcessor (K 线合并与分型)
      └── CBSPointList (买卖点, 存于 AnalysisContext)
```

## 单周期数据流

```
KLineUnit (输入)
  → KLineProcessor::process_klu
    → 生成 CKLine (合并 K 线 + 分型)
    → 驱动 BiFinder::update_bi / try_add_virtual_bi
      → 生成 CBi (笔)
      → 驱动 cal_seg_and_zs
        → CSegListChan::update → CSeg<CBi> (线段)
        → ZSList::cal_bi_zs → CZS<CBi> (笔中枢)
        → CSegListChan::update → CSeg<CSeg<CBi>> (段线段)
        → ZSList::cal_bi_zs → CZS<CSeg<CBi>> (段中枢)
        → CBSPointList::cal (买卖点, 仅脏区增量重算)
```

所有结构结果统一写入 `AnalysisContext`，通过 `engine.context()` 读取。

## 多周期数据流

```
基础周期 BarData
  → MultiTimeframeAligner::on_bar
    → BarGenerator 聚合父级 K 线
    → 输出 Vec<AlignedBar> (父级在前, 子级在后)
  → CMultiChan::push_bar
    → 基础周期: ChanEngine::apply_bar
    → 父级周期: ChanEngine::apply_aligned_bar (自动快照)
```

## 数据模型

### K 线

| 类型 | 说明 |
|------|------|
| `KLineUnit` | 最细粒度 K 线单元, 含 idx/time/open/high/low/close/trade_info |
| `CKLine` | 经包含/合并处理后的合并 K 线, 含分型标记 |
| `BarData` | 多周期驱动的标准输入结构, 含 dt+OHLC+V |

### 形态结构

| 类型 | 参数 | 说明 |
|------|------|------|
| `CBi` | — | 笔 |
| `CSeg<T>` | `T=CBi \| CSeg<CBi>` | 线段 / 段线段 |
| `CZS<T>` | `T=CBi \| CSeg<CBi>` | 中枢 (笔中枢 / 段中枢) |
| `BspInfo` | — | 买卖点结果 |
| `CBSPointList<T>` | `T=CBi \| CSeg<CBi>` | 买卖点容器 |

### 指标

| 类型 | 说明 |
|------|------|
| `CMACD` | MACD (DEA/DIF/Bar) |
| `BollModel` | 布林带 |
| `RSI` | 相对强弱指标 |
| `KDJ` | 随机指标 |
| `CTrendModel` | TrendLine 趋势模型 |

### 快照

| 类型 | 说明 |
|------|------|
| `EngineSnapshot` | 引擎全状态快照 (K线+结构+指标+提交态) |
| `KLineSnapshot` | K 线快照 |
| `MetricSnapshot` | 指标快照 |
| `BspListSnapshot` | 买卖点快照 |

快照由 `ChanEngine::capture_snapshot()` / `restore_snapshot()` 使用。

## 关键源码路径

| 模块 | 路径 |
|------|------|
| 引擎核心 | `crates/chan-core/src/engine/core.rs` |
| Bar 应用 | `crates/chan-core/src/engine/apply.rs` |
| 引擎快照 | `crates/chan-core/src/engine/snapshot.rs` |
| K 线处理 | `crates/chan-core/src/pipeline/bi_finder/kline_processor.rs` |
| 笔查找 | `crates/chan-core/src/pipeline/bi_finder/bi_finder.rs` |
| 线段列表 | `crates/chan-core/src/pipeline/seg_finder/seg_list_chan.rs` |
| 中枢列表 | `crates/chan-core/src/pipeline/zs_finder/zs_list.rs` |
| 买卖点 | `crates/chan-core/src/pipeline/bsp_finder/bsp_list.rs` |
| 多周期对齐 | `crates/chan-core/src/multi_chan/aligner.rs` |
| 多周期管理 | `crates/chan-core/src/multi_chan/manager.rs` |
| 持久化 | `crates/chan-core/src/persist/` |
| 上下文 | `crates/chan-core/src/domain/structs/context.rs` |

## 设计原则

- **单一事实中心**: 所有结构状态通过 `AnalysisContext` 访问, 通过 `engine.context()` 获取只读引用
- **脏区增量:** 买卖点等派生结构仅重算受影响尾部, 不扫描全量历史
- **自动快照:** 非基础周期默认启用, 通过 `apply_aligned_bar` 维护提交态
