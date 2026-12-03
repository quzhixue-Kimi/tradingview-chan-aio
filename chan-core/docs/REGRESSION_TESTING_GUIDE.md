# 回归测试指南

## 1. 概述

chan-core 的回归测试体系旨在确保 **Rust 重写版本**的输出与 **Python 参考实现 (pychan/)** 保持严格一致。由于缠论分析管线涉及大量数值计算和复杂状态机，回归测试通过"给定相同输入，对比每个中间步骤输出"的方式，逐层锁定每个分析组件的行为正确性。

### 核心理念

> **逐 Bar 对比 (Bar-by-Bar)**: 每喂入一根 K 线后，立即对比 Rust 与 Python 在那一刻的各层状态，而不是等所有数据跑完再对比最终结果。这样可以在**第一根出现偏差的 K 线**就精确定位问题，而不是面对最终结果差异无从下手。

---

## 2. 回归测试架构

### 2.1 文件组织

```
crates/chan-core/
├── test_config.toml                          # 回归测试配置
├── tests/
│   ├── common/src/                           # 共享测试设施库
│   │   ├── api.rs                            # 聚合导出
│   │   ├── bar_by_bar_test/
│   │   │   ├── mod.rs                        # 模块根
│   │   │   ├── test_types.rs                 # 数据结构与 TestConfig
│   │   │   ├── data_loaders.rs               # CSV 数据加载
│   │   │   ├── comparators.rs                # 组件逐项比对逻辑
│   │   │   ├── reporters.rs                  # 结果表格输出/CSV保存
│   │   │   └── test_utils.rs                 # 路径解析、时间转换
│   │   └── time.rs                           # 时间工具
│   └── regression/
│       ├── integration_bar_by_bar_test.rs    # 【主回归】逐Bar对比测试 (1091行)
│       └── multi_snapshot_real_data.rs       # 多周期快照对齐测试
└── test_data/                                # Python 基线数据 (CSV)
    ├── klu_1m.csv                            # 原始 K 线输入
    ├── python_bar_to_klc_state_1m.csv        # 逐Bar K线合并状态
    ├── python_bar_to_bi_state_1m.csv         # 逐Bar 笔状态
    ├── python_bar_to_seg_state_1m.csv        # 逐Bar 线段状态
    ├── python_bar_to_zs_state_1m.csv         # 逐Bar 中枢状态
    ├── python_bar_to_bsp_state_1m.csv        # 逐Bar 买卖点状态
    ├── python_bar_to_segseg_state_1m.csv     # 逐Bar 线段的线段状态
    ├── python_bar_to_segzs_state_1m.csv      # 逐Bar 线段中枢状态
    ├── python_bar_to_segbsp_state_1m.csv     # 逐Bar 线段买卖点状态
    ├── python_bar_to_metric_state_1m.csv     # 逐Bar 指标状态
    ├── python_bi_1m.csv                      # 批量模式-最终笔
    ├── python_seg_1m.csv                     # 批量模式-最终线段
    ├── python_zs_1m.csv                      # 批量模式-最终中枢
    ├── python_bsp_1m.csv                     # 批量模式-最终买卖点
    ├── python_klc_1m.csv                     # 批量模式-最终K线合并
    ├── python_segseg_1m.csv                  # 批量模式-最终线段的线段
    └── python_segbsp_1m.csv                  # 批量模式-最终线段买卖点
```

### 2.2 核心模块职责

| 模块 | 文件 | 行数 | 职责 |
|------|------|------|------|
| 主测试入口 | `integration_bar_by_bar_test.rs` | 1091 | 编排测试流程、进度条、结果汇总 |
| 数据类型 | `test_types.rs` | 573 | `TestConfig`、所有状态行/尾部记录定义 |
| 数据加载 | `data_loaders.rs` | ~1400+ | CSV 读取、JSON 尾部解析、按需加载 |
| 比对逻辑 | `comparators.rs` | ~1500+ | 逐字段精确比对 KLC/Bi/Seg/ZS/BSP 等 |
| 报告输出 | `reporters.rs` | ~1850 | 表格渲染、CSV 保存、差异统计 |
| 工具函数 | `test_utils.rs` | 828 | 路径解析、日期解析、辅助函数 |
| 快照测试 | `multi_snapshot_real_data.rs` | 376 | 多周期 Auto-Snapshot 一致性验证 |

---

## 3. 测试配置系统

### 3.1 配置文件 (`test_config.toml`)

```toml
save_data = false           # 是否将 Rust 输出保存为 CSV
compare_klc = true          # 比较 K 线合并 (KLC)
compare_bi = true           # 比较笔 (Bi)
compare_seg = true          # 比较线段 (Seg)
compare_segseg = true       # 比较线段的线段 (SegSeg)
compare_zs = true           # 比较中枢 (ZS)
compare_bsp = true          # 比较买卖点 (BSP)
compare_segzs = true        # 比较线段中枢 (SegZS)
compare_segbsp = true       # 比较线段买卖点 (SegBSP)
limit = 10000               # K 线数量限制 (0 = 无限制)
tail_count = 6              # 每种结构参与逐Bar对比的尾部元素数量
force_batch = false         # 强制批量模式 (跳过逐Bar, 仅比对最终结果)
base_path = "../chan-core"  # 测试数据基础路径
```

### 3.2 配置加载优先级

1. **环境变量 `CHAN_TEST_CONFIG`** — 指定 TOML 配置文件路径
2. **环境变量逐一覆盖** — `COMPARE_BI`、`LIMIT`、`TAIL_COUNT` 等可直接通过环境变量设置 (`true`/`1` 表示启用)
3. **本地 `test_config.toml`** — 仓库内的默认配置文件
4. **程序默认值** — 硬编码的 `TestConfig::default()`

### 3.3 配置约束

- `tail_count` 必须 > 0
- 基线 CSV 文件若配置启用但本地缺失，测试会**立即失败 (fail-fast)**，避免静默跳过导致误判通过
- `force_batch = true` 时检查的 CSV 文件列表与逐 Bar 模式不同（见下表）

---

## 4. 两种测试模式

### 4.1 逐 Bar 模式 (默认)

**工作流程：**

```
加载 K 线数据 (klu_1m.csv)
    │
    ▼
根据配置按需加载 Python 状态数据
    │
    ▼
逐根 K 线循环:
    ├── 构造 KLineUnit
    ├── analyzer.on_bar(&klu)         # Rust 引擎处理
    ├── compare_klc_state()           # 对比 KLC 尾部状态
    ├── compare_bi()                  # 对比 Bi 尾部状态
    ├── compare_seg()                 # 对比 Seg 尾部状态
    ├── compare_zs()                  # 对比 ZS 尾部状态
    ├── compare_bsp()                 # 对比 BSP 尾部状态
    ├── compare_segseg()              # 对比 SegSeg 尾部状态
    ├── compare_segzs()               # 对比 SegZS 尾部状态
    ├── compare_segbsp()              # 对比 SegBSP 尾部状态
    ├── compare_metrics()             # 对比指标状态
    └── 收集 ComparisonResult
    │
    ▼
输出统计表格 ──▶ 买卖点详细分析 ──▶ 可选保存 CSV
```

**关键特征：**
- 每根 K 线处理后只对比**尾部 (tail)** 数据，默认对比最后 6 个元素
- 任意组件不匹配不会立即中止，而是收集所有差异后统一报告
- 提供进度条 (`indicatif`) 实时显示进度和预计剩余时间

**Python 基线文件要求 (逐Bar模式):**

| 配置开关 | 需要文件 |
|----------|----------|
| 必选 | `klu_1m.csv` |
| 必选 | `python_bar_to_klc_state_1m.csv` |
| `compare_bi` | `python_bar_to_bi_state_1m.csv` |
| `compare_seg` | `python_bar_to_seg_state_1m.csv` |
| `compare_zs` | `python_bar_to_zs_state_1m.csv` |
| `compare_bsp` | `python_bar_to_bsp_state_1m.csv` |
| `compare_segseg` | `python_bar_to_segseg_state_1m.csv` |
| `compare_segzs` | `python_bar_to_segzs_state_1m.csv` |
| `compare_segbsp` | `python_bar_to_segbsp_state_1m.csv` |

### 4.2 批量模式 (force_batch = true)

**工作流程：**

```
加载 K 线数据 ──▶ 一次性喂入全部数据 ──▶ 加载 Python 最终结果
    │                                              │
    ▼                                              ▼
analyzer.on_bar() × N 次              python_bi_1m.csv
                                  python_seg_1m.csv
                                  python_zs_1m.csv
                                  python_bsp_1m.csv
                                            │
                                            ▼
                                    对比最终计数 + 尾部属性
```

**关键特征：**
- 绕过了 `trigger_step` (步进触发机制)，一次性处理完所有数据
- 只对比最终状态的**数量**和各组件的**最后一个元素**的属性
- 对比力度较粗，用于快速验证整体一致性

**Python 基线文件要求 (批量模式):**

| 配置开关 | 需要文件 |
|----------|----------|
| 必选 | `klu_1m.csv` |
| `compare_klc` | `python_klc_1m.csv` |
| `compare_bi` | `python_bi_1m.csv` |
| `compare_seg` | `python_seg_1m.csv` |
| `compare_zs` | `python_zs_1m.csv` |
| `compare_bsp` | `python_bsp_1m.csv` |
| `compare_segseg` | `python_segseg_1m.csv` |
| `compare_segbsp` | `python_segbsp_1m.csv` |

---

## 5. 比对机制详解

### 5.1 比对数据结构

每个比对都返回 `ComponentComparison`:

```rust
pub struct ComponentComparison {
    pub matches: bool,          // 是否完全匹配
    pub actual_count: usize,    // Rust 实际数量
    pub expected_count: usize,  // Python 期望数量
}
```

差异信息通过 `Result::Err(String)` 返回详细描述。

### 5.2 各组件比对维度

#### K线合并 (KLC)

| 维度 | 对比内容 | 容差 |
|------|----------|------|
| 数量 | `ctx.klcs.len()` vs Python count | 严格相等 |
| 索引 | `klc.idx` | 严格相等 |
| 高低点 | `klc.high`, `klc.low` | ±0.001 |
| 方向 | UP/DOWN/COMBINE/INCLUDED | 严格相等 |
| 分型 | TOP/BOTTOM/NONE | 严格相等 |
| 包含K线数 | `klu_end_idx - klu_start_idx + 1` | 严格相等 |
| 时间窗口 | 起止时间戳 (纳秒) | 严格相等 |

#### 笔 (Bi)

| 维度 | 对比内容 |
|------|----------|
| 数量 | `ctx.bis_len()` vs Python count |
| 索引 | `bi.idx` |
| 方向 | Up/Down |
| 高低点 | `bi.high(ctx)`, `bi.low(ctx)` |
| 起止KLC | `bi.begin_klc_idx`, `bi.end_klc_idx` |
| 确定性 | `bi.is_sure` |
| 归属线段 | `bi.seg_idx` |
| 父线段 | `bi.parent_seg_idx` |
| 确定结束次数 | `bi.sure_end.len()` |
| next_idx | `bi.next_idx()` |

#### 线段 (Seg)

| 维度 | 对比内容 |
|------|----------|
| 数量 | `ctx.segs.len()` vs Python count |
| 索引/方向 | `seg.id`, `seg.dir` |
| 高低点 | `seg.high(ctx)`, `seg.low(ctx)` |
| 起止笔 | `seg.start_element_id`, `seg.end_element_id` |
| 确定性 | `seg.is_sure` |
| 中枢列表计数 | `seg.zs_lst.len()` |
| 特征序列 (Eigen) | dir、lv、ele[0-2]、gap、lst、last_evidence_idx |
| 父/子关系 | `parent_seg_idx`, `next_idx` |

#### 中枢 (ZS)

| 维度 | 对比内容 |
|------|----------|
| 数量 | `ctx.bzs.len()` vs Python count |
| 列表元数据 | `last_sure_pos`, `last_seg_idx`, `free_item_lst.len()` |
| 方向 | Up/Down |
| 区间 | high/low/ZG(gg)/ZD(dd) |
| 起止笔 | `begin_element_id`, `end_element_id` |
| 进出笔 | `bi_in_id`, `bi_out_id` |
| 元素列表 | `element_list` 的成员和顺序 |
| 确定性 | `is_sure` |
| 单笔中枢 | `is_one_bi_zs(ctx)` |
| 子中枢数量 | `sub_zs_lst.len()` |

#### 买卖点 (BSP)

| 维度 | 对比内容 |
|------|----------|
| 数量 | pychan 主 BSP 结果表信息数 |
| 列表元数据 | `last_sure_pos`, `last_sure_seg_idx` |
| 元素索引 | `info.element_idx()`；笔级等价 `info.bi_idx()`，线段级等价 `info.seg_idx()` |
| 买卖方向 | `info.is_buy` |
| 类型集合 | 去冗余后的类型标签 (T1P/T2/T2S/T3A/T3B 等) |
| BSP1关联 | `info.relate_bsp1_idx()` |

#### 指标 (Metrics)

| 维度 | 对比内容 |
|------|----------|
| 模型数量 | `metric_models.models.len()` |
| MACD | `macd.len()` |
| BOLL | `boll.values().len()` |
| RSI | `rsi.len()` |
| KDJ | `kdj.len()` |
| Trend | `trend.arr.len()` |

### 5.3 尾部对比策略

不对比全部元素，只对比**尾部 (tail)** 的 N 个元素（默认 N=6），原因：

1. **性能** — 逐 Bar 对比全部元素会导致 O(n²) 的复杂度
2. **稳定性** — 缠论分析中，历史已完成的状态通常是稳定的，差异最容易出现在**最新生成**的尾部元素
3. **增量性** — 尾部元素直接受到当前 K 线的影响，最能反映处理逻辑的变化

尾部标签命名规则：
- `offset=0` → "最后一个XX"
- `offset=1` → "倒数第二个XX"
- `offset=N` → "倒数第N+1个XX"

---

## 6. 数据流全景

```
┌─────────────────────────────────────────────────────────────┐
│                    Python 参考实现                            │
│                    (pychan/)                                  │
│                                                              │
│  klu_1m.csv ──▶ Python ChanEngine ──▶ 导出逐Bar状态 CSV     │
│                                                              │
│  输出文件:                                                    │
│  ├── python_bar_to_{klc,bi,seg,zs,bsp,...}_state_1m.csv     │
│  └── python_{bi,seg,zs,bsp,klc,...}_1m.csv  (最终结果)      │
└─────────────────────────────────────────────────────────────┘
                           │
                           │ 作为基线 (Ground Truth)
                           ▼
┌─────────────────────────────────────────────────────────────┐
│                    Rust 回归测试                              │
│                                                              │
│  klu_1m.csv ──▶ ChanEngine::on_bar() ──▶ AnalysisContext    │
│        │                                        │            │
│        │                                        ▼            │
│        │                              比对 (Comparators)     │
│        │                                        │            │
│        │                          ┌─────────────┼───────┐   │
│        │                          ▼             ▼       ▼   │
│        │                      KLC匹配?     Bi匹配?  Seg匹配? │
│        │                          │             │       │   │
│        │                          └─────────────┼───────┘   │
│        │                                        ▼            │
│        │                              统计报表 (Reporters)    │
│        │                                                    │
│  ┌─────┴──────┐                                             │
│  │ progress bar│  逐Bar循环 (i=0..N)                         │
│  └────────────┘                                             │
└─────────────────────────────────────────────────────────────┘
```

---

## 7. 运行回归测试

### 7.1 基本命令

```bash
# 运行主回归测试 (逐Bar模式)
cargo test --test integration_bar_by_bar_test -- --nocapture

# 静默模式 (仅看通过/失败)
cargo test --test integration_bar_by_bar_test

# 批量模式 (快速验证最终结果)
FORCE_BATCH=true cargo test --test integration_bar_by_bar_test -- --nocapture

# 限制 K 线数量加速测试
LIMIT=500 cargo test --test integration_bar_by_bar_test -- --nocapture

# 只比对笔和线段
COMPARE_ZS=false COMPARE_BSP=false cargo test --test integration_bar_by_bar_test -- --nocapture

# 多周期快照一致性 (默认被 #[ignore]，需显式启用)
cargo test --test multi_snapshot_real_data -- --ignored --nocapture
```

### 7.2 环境变量一览

| 变量 | 作用 | 示例 |
|------|------|------|
| `CHAN_TEST_CONFIG` | 指定 TOML 配置文件路径 | `my_config.toml` |
| `CHAN_TEST_DATA_DIR` | 指定测试数据根目录 | `/data/test_fixtures/` |
| `COMPARE_BI` | 是否比较笔 | `true` |
| `COMPARE_SEG` | 是否比较线段 | `true` |
| `COMPARE_ZS` | 是否比较中枢 | `true` |
| `COMPARE_BSP` | 是否比较买卖点 | `true` |
| `LIMIT` | K 线数量限制 | `5000` |
| `TAIL_COUNT` | 尾部比较数量 | `10` |
| `FORCE_BATCH` | 强制批量模式 | `true` |

### 7.3 Python 回归脚本

项目提供了完整的 Python 回归编排脚本 (`script/run_rust_regression.py`, 1137行)，功能包括：

- **一站式回归**: 自动生成 Python 基线数据 → 构建 Rust → 运行对比
- **增量缓存**: 仅当输入 K 线数据或 Python 代码变化时重新生成基线
- **Fail-fast**: 任一步骤失败立即报告

```bash
python script/run_rust_regression.py
```

---

## 8. 测试失败排查指南

### 8.1 典型输出

当测试发现问题时，输出类似：

```
❌ 最终笔数据比对失败: Rust 247 条, Python 248 条
❌ 测试失败: Bar 1543 最后一个笔: next_idx 不匹配: Rust=None, Python=155
❌ 测试失败: Bar 2847 倒数第二个中枢: is_sure 不匹配: Rust=False, Python=True
```

### 8.2 排查策略

1. **确定首次出现差异的 Bar 位置** — 逐 Bar 模式下，查看第一个出现不匹配的行
2. **检查配置是否一致** — 确保 Rust 和 Python 使用相同的 `config.yaml`
3. **检查触发机制** — `trigger_step` 的差异会导致中间状态不同：
   - `trigger_step=true`: 每根 K 线触发线段/中枢/买卖点重算
   - `trigger_step=false`: 所有 K 线处理完后再统一计算
4. **数量差异优先排查** — 如果 Rust 和 Python 的元素数量不同，说明有笔/线段被吞掉或多余生成，重点检查判定逻辑
5. **浮动误差** — 高低点比较有 ±0.001 的容差，超出此范围的差异通常是计算逻辑问题而非浮点误差

### 8.3 常见问题

| 现象 | 可能原因 |
|------|----------|
| 笔数量不一致 | K 线合并逻辑差异、分型判定差异 |
| 线段数量不一致 | 笔判定逻辑差异传递、特征序列计算偏差 |
| 中枢区间差异 | 笔高低点计算差异、元素列表包含关系处理不同 |
| 买卖点类型差异 | MACD 背离判定阈值差异、BSP1 确认逻辑差异 |
| is_sure 状态不同 | 完成笔/线段的确认条件在两种语言实现中不一致 |
| 空白差异 | Python 生成了某些元素但 Rust 没有 (或反之)，检查边界条件 |

---

## 9. 多周期快照回归测试

`multi_snapshot_real_data.rs` 是一个独立于 bar-by-bar 的回归测试，验证**多周期 Auto-Snapshot 机制**在真实数据上的正确性。

### 测试原理

```
baseline (auto_snapshot = false)      snapshot (auto_snapshot = true)
        │                                       │
        ├── push_bar() × N                      ├── push_bar() × N
        │                                       │
        ▼                                       ▼
   全量计算模式                           增量快照模式
        │                                       │
        └────────── compare ────────────────────┘
                   (每5000根K线)
```

**核心断言：** 启用 auto_snapshot 后，引擎的输出必须与非快照的全量计算模式**完全一致**。

### 对比维度

- 基础 K 线序列 (时间、OHLC)
- K 线合并 (索引、方向、分型)
- 笔 (索引、方向、起止 KLC)
- 线段 (ID、起止笔、方向、中枢列表)
- 线段的线段 (ID、元素列表)
- 中枢/线段中枢 (is_sure、区间、元素列表)
- 买卖点 (笔级 + 线段级，各买卖点的元素、方向、类型集合、BSP1 关联)
- 指标模型 (MACD/BOLL/RSI/KDJ/Trend 签名)

默认被 `#[ignore]` 标记，因为完整跑完多周期全量数据非常耗时。

---

## 10. 添加新的回归测试

### 10.1 新增组件比对

如果要为新的分析组件添加逐 Bar 回归比对，按以下步骤：

1. **在 `test_types.rs` 中**定义新组件的状态行和尾部记录结构体，添加 `Serialize/Deserialize`
2. **在 `test_config.toml` 中**（及相应 `TestConfig` 字段）添加开关
3. **在 `data_loaders.rs` 中**添加 CSV 加载和提取函数
4. **在 `comparators.rs` 中**添加 `compare_xxx()` 函数和单条比对函数
5. **在 `integration_bar_by_bar_test.rs` 中**的循环中添加调用，更新 `ComparisonResult`

### 10.2 新增测试数据

```bash
# 获取新的 Python 基线 (例如新周期的 K 线)
python pychan/export_states.py --freq 5m --output python_bar_to_bi_state_5m.csv

# 将文件放入 test_data/ 目录
mv python_bar_to_bi_state_5m.csv test_data/
```

---

## 11. 性能特征

| 场景 | K线数 | 配置 | 耗时 (估算) |
|------|-------|------|------------|
| 快速冒烟 | 500 | 仅 Bi+Seg | < 5s |
| 标准回归 | 10,000 | 全组件 | ~60s |
| 全量回归 | 无限制 | 全组件 | > 10min |
| 多周期快照 | 全量 | 4 周期 | > 30min |

逐 Bar 模式因每根 K 线都要序列化/反序列化 Python 状态 JSON 并逐字段比对，比只跑引擎慢约 3-5 倍。

---

## 12. 附录: CSV 基线文件格式

### 逐Bar状态文件通用格式

每行包含以下字段（以笔状态为例）：

```
input_bar_id,input_bar_time,bi_count,bi_tail_json
```

其中 `bi_tail_json` 是 JSON 数组，包含尾部 Bi 记录：
```json
[
  {
    "idx": 152,
    "dir": "UP",
    "high": 1.23456,
    "low": 1.12000,
    "start_klc_idx": 10,
    "end_klc_idx": 25,
    "is_sure": "True",
    "seg_idx": 5,
    "parent_seg_idx": null,
    "next_idx": 153,
    "pre_idx": 151,
    "bsp_types": "2,3b",
    "sure_end_cnt": 3
  }
]
```

### 批量模式最终结果文件格式

以笔为例 (`python_bi_1m.csv`)：
```
idx,start_klc_idx,end_klc_idx,high,low,dir,is_sure,seg_idx,parent_seg_idx,next_idx,pre_idx,bsp_types,sure_end_cnt
0,0,5,1.12345,1.10000,UP,True,0,,1,,,0
1,5,12,1.13000,1.10500,DOWN,True,0,,2,0,"2",1
```
