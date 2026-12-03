# chan-core

chan-core 是基于 Vespa314 的 `chan.py` 编写的 Rust 缠论引擎，用于逐根计算笔、线段、中枢和买卖点。笔、线段和中枢等概念源于缠中说禅的缠论。

## 来源与贡献者

| 时间 | 贡献者 | 留下的工作与原始记录 |
| --- | --- | --- |
| 2023 年 4 月已有公开记录 | **vespa（Vespa314）** | 将缠论中的笔、段、中枢和买卖点实现为 `chan.py`。他在群内发布快速指南，用 `bi_end_is_peak` 解释笔端点如何由配置决定。今天核对 Rust 逐根行为时，本项目仍用固定版本的 Python 实现作参考。[Python 项目](https://github.com/Vespa314/chan.py) · [快速指南原帖](https://t.me/zen_python/5) · [端点说明](https://t.me/zen_python/24) |
| 2024 年 10 月至 2026 年 5 月 7 日 | **Xiaojun Gao** | 2024 年已用 Rust 实现并与 Python 逐项比对。2025 年 12 月，他报告同一输入在 Python 批量与逐根模式下，笔序列相同，线段却在第 22572 笔处分叉。次年 5 月发布 `chan-core-2026-final-main.zip`，其中两个工作区成员是 `chan-core` 和 `chan-tools`。他说明的小周期驱动机制，是每来一根 1 分钟 K 线便回滚并重算尚在形成的大周期状态。当时他明确说 Python 绑定需另做。[Rust 对照起点](https://t.me/zen_python/10226) · [分叉记录](https://t.me/zen_python/18283) · [首发源码](https://t.me/zen_python/22564) · [绑定说明](https://t.me/zen_python/22575) · [快照原理](https://t.me/zen_python/22581) |
| 2026 年 5 月 9 日 | **appleman** | 把 Rust 库封装成可供 Python 安装和调用的包，并分享 `chan-core-py.zip` 及示例。这份附件是当前 `crates/chan-core-py` 绑定的来源。[作者说明](https://t.me/zen_python/23117) · [绑定附件](https://t.me/zen_python/23121) |
| 2026 年 5 月 19 日 | **appleman、祁同伟（群显示名「同伟 祁」）** | appleman 提供了买卖点对不上、笔指标取值范围、二三类点找不到关联一类点三个问题。祁同伟发布审计说明、合成用例和可替换的核心 crate。两人当日对第一个问题的解释仍有分歧。现版沿用了这份补丁中的隐藏 T1/T1P 锚点导出功能。[问题与修复包](https://t.me/zen_python/24501) · [三个问题](https://t.me/zen_python/24502) · [appleman 复核](https://t.me/zen_python/24503) · [祁同伟的用例](https://t.me/zen_python/24518) |
| 2026 年 5 月 27 日 | **ma jia、appleman** | 针对一根巨幅 K 线把后续许多小 K 线都包含进去的问题，ma jia 提出给极端单 K 单独的成笔规则。appleman 试验后明确致谢，整理并分享《大K线独立成笔改动方案》，说明自己将波幅比阈值设为 100。项目后来按六阶段方案移植到 Rust，Stage 2 预设保留了这个取值。[ma jia 的建议](https://t.me/zen_python/25515) · [试验反馈与致谢](https://t.me/zen_python/25563) · [方案附件](https://t.me/zen_python/25573) · [阈值](https://t.me/zen_python/25575) |
| 2026 年 6 月 1–3 日 | **Wong Jack、vespa** | Wong Jack 在 Python 上游构造了逐根与批量输出不一致的复现包，并在复测中报告 `CSeg` 缺少 `is_used_to_be_sure`。vespa 指出笔和段都需要保留这个属性，在 `fix_260601` 分支继续修复并反馈结果。这段对话记录了「曾经确认」语义在 Python 一侧的来历。[复现包](https://t.me/zen_python/25881) · [复测结果](https://t.me/zen_python/25886) · [vespa 的说明](https://t.me/zen_python/25891) · [分支修复反馈](https://t.me/zen_python/25988) |
| 2026 年 6 月 5 日 | **appleman** | 6 月 2 日说明准备把修复移至 Rust，6 月 5 日以「rust版本个别bug修复版本」发布 `chan-core-2026-final-main (2).zip`。这份修订包是当前版本的基础。[移植计划](https://t.me/zen_python/25926) · [修订说明](https://t.me/zen_python/26047) · [底座附件](https://t.me/zen_python/26048) |
| 2026 年 11 月 | **meow** | 在 6 月修订版上实现大 K 线六阶段处理和 Stage 2 预设，移植并完善带隐藏一类锚点的批量导出，扩展 Python 接口和逐根回滚能力，建立版本重建与对照验收流程；修复 `bsps()`、线段确认和完整快照恢复。[维护版新增功能](#维护版新增功能) |

## 维护版新增功能

相对于 `chan-core-2026-final`，meow 在维护版中完成了以下工作。

- **大 K 线与 Stage 2 预设。** 将 ma jia 的极端单 K 成笔思路和 appleman 整理的六阶段方案移植到 Rust，覆盖包含合并、成笔跨度、T1P、特征序列和分型检查。Stage 2 将波幅比阈值设为 100，允许极端端点以最小跨度 1 尝试成笔，仍需满足分型与峰值条件。[Stage 2 配置](local/appleman-stage2.toml) · [极端 K 线测试](crates/chan-core/tests/extreme_klines.rs)
- **笔级和段级的隐藏 T1/T1P 锚点导出。** 在原有 `get_relate_bsp1()` 单点回查之外，移植祁同伟的带锚点导出接口，并补齐同一元素同时保存目标点和隐藏锚点时的处理。调用方可以一次取回二、三类买卖点和它们引用的一类点，用 `is_target` 区分两者。[导出接口](crates/chan-core/src/engine/core.rs) · [关联回归测试](crates/chan-core/src/pipeline/bsp_finder/bsp_list.rs)
- **Python 接口与回放。** 基于 appleman 的 PyO3 绑定增加统一入口，可显式选择 Python 或 Rust 后端。调用方可以逐根推送，也可以用 `replay_batch()` 批量回放并取得买卖点集合变化。维护版还扩展了中枢成员、线段特征序列和趋势线字段导出，并支持单次更新失败后回滚、重试。[绑定与回放接口](crates/chan-core-py/README.md) · [原生接口实现](crates/chan-core-py/src/lib.rs)
- **版本重建与验收。** 保存固定底座和累计补丁，可从历史源码重建并逐文件核对维护版。对引擎行为另做逐根对照，检查线段端点、确认位和买卖点集合，并验证回滚后重试与快照恢复。[底座指纹](local/reference.json) · [快照回归测试](crates/chan-core/src/engine/snapshot.rs)

## 修复记录

- **0.2.2**　Rust 绑定已返回 `1`、`1p` 等买卖点类型。Python 接口直接使用这些值，单类型和复合类型均可正常读取。[接口测试](crates/chan-core-py/tests/test_binding.py)
- **0.2.3**　笔延伸成虚笔时保留先前的确认状态；线段出现缺口时，将反向分型的证据纳入判定。完整快照也保存已确认的买卖点和关联锚点。用 2022 年首周 BTCUSDT、ETHUSDT 各 672 根 15 分钟柱与 Python 逐根对照，线段状态有差异的柱数分别由 28、8 降为 0。快照布局升至 9，升级旧快照需要重放行情。[线段确认回归测试](crates/chan-core/src/engine/snapshot.rs)

## 快速开始

```bash
# 构建
cargo build --release

# 运行测试
cargo test

# 示例
cargo run --example getting_started
cargo run --example multi_chan
cargo run --example multi_chan_perf --release
```

## 快速示例

```rust
use chan_core::prelude::*;
use chrono::TimeZone;

fn main() -> anyhow::Result<()> {
    // 单周期引擎
    let mut engine = ChanEngine::new(ChanConfig::default());
    let dt = chrono::Utc.with_ymd_and_hms(2024, 10, 1, 9, 30, 0).unwrap();
    let bar = BarData::new(dt, 1.0, 1.1, 0.9, 1.05, 0.0);
    engine.push_bar(CFreq::parse("1m")?, &bar)?;
    println!("KLU: {}", engine.context().kline_units_len());

    // 多周期引擎
    let freqs = CFreq::from_str_list("1m,5m,15m")?;
    let mut multi = CMultiChan::builder(freqs[0])
        .with_shared_config(freqs.iter().copied(), ChanConfig::default())
        .build()?;
    multi.push_bar(&bar)?;
    for view in multi.iter_views() {
        println!("{} -> KLU: {}", view.freq(), view.context().kline_units_len());
    }
    Ok(())
}
```

## 核心能力

| 层级 | 描述 |
|------|------|
| K 线处理 | 合并 K 线(包含), 分型, 缺口处理 |
| 笔(Bi) | Normal / Fx 算法, 虚笔逐步计算 |
| 线段(Seg) | 缠论特征序列 / 1+1 / Break 算法 |
| 中枢(ZS) | 笔中枢 / 段中枢, 延伸与合并 |
| 买卖点(BSP) | 1/2/3 类买卖点, 笔级 + 段级 |
| 多周期 | 单周期驱动多父级, 自动对齐与快照 |
| 持久化 | 全状态快照, 时间线回放, 断点续算 |

## 数据格式

CSV 样例数据位于 `test_data/klu_1m.csv`，列约定:

```
time,open,high,low,close,idx
```

时间格式 `YYYY-MM-DD HH:MM:SS`。

## 环境

- Rust 1.85+ (edition 2024)
- Apache 2.0 许可

## 文档

- [API 指南](docs/API_GUIDE.md) — 公开 API 参考
- [架构与数据模型](docs/ARCHITECTURE.md) — 内部架构与数据流
- [配置指南](docs/CONFIGURATION_GUIDE.md) — 配置系统
- [开发者指南](docs/DEVELOPER_GUIDE.md) — 贡献与调试
