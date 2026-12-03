# 配置指南

## 层次结构

```
ChanConfig
 ├── bi_config: BiConfig            — 笔配置
 ├── seg_config: CSegConfig         — 线段配置
 ├── zs_config: ZSConfig            — 中枢配置
 ├── bs_point_config: BSPointConfig — 笔级买卖点
 ├── seg_bs_point_config: BSPointConfig — 段级买卖点
 ├── global_config: GlobalConfig    — 全局
 └── indicators: IndicatorConfigs   — 指标参数
```

## 各配置字段

### GlobalConfig

```rust
GlobalConfig {
    trigger_step: bool,              // 逐步计算 (影响虚笔)
    skip_step: usize,                // 跳过步数
    kl_data_check: bool,             // OHLC 合法性校验
    max_kl_misalign_cnt: usize,      // K 线错位阈值
    max_kl_inconsistent_cnt: usize,  // K 线不一致阈值
    auto_skip_illegal_sub_lv: bool,  // 自动跳过非法子级别
    mean_metrics: Vec<usize>,        // 均值指标窗口
    trend_metrics: Vec<usize>,       // 趋势指标窗口
}
```

### BiConfig

```rust
BiConfig {
    bi_algo: BiAlgo,          // Normal | Fx
    is_strict: bool,          // 严格模式
    bi_fx_check: FxCheckMethod, // 分型检查方法
    gap_as_kl: bool,          // 缺口当作 K 线
    bi_end_is_peak: bool,     // 笔结束点必须是峰值
    bi_allow_sub_peak: bool,  // 允许次级峰值
}
```

### CSegConfig

```rust
CSegConfig {
    seg_algo: SegAlgo,                // Chan | OneOne("1+1") | Break
    left_seg_method: LeftSegMethod,   // All | Peak
}
```

### ZSConfig

```rust
ZSConfig {
    need_combine: bool,             // 是否合并中枢
    zs_combine_mode: ZSCombineMode, // zs | peak
    one_bi_zs: bool,                // 单笔中枢
    zs_algo: ZSAlgo,                // normal | over_seg | auto
}
```

### BSPointConfig

```rust
BSPointConfig {
    b_conf: CPointConfig,  // 买点配置
    s_conf: CPointConfig,  // 卖点配置
}
```

`CPointConfig` 包含 `divergence_rate`, `min_zs_cnt`, `max_bs2_rate`, `target_types`, `macd_algo` 等。

### IndicatorConfigs

```rust
IndicatorConfigs {
    macd: MACDConfig { fast: 12, slow: 26, signal: 9 },
    boll: BollConfig { period: 20, std_dev: 2.0 },
    rsi: RsiConfig { period: 14 },
    kdj: KDJConfig { period: 9 },       // 序列化为 "n"
}
```

MACD 要求 `fast < slow` 且均 > 0。

## 构造配置

```rust
// 默认配置
let cfg = ChanConfig::default();

// 按需修改
let mut cfg = ChanConfig::default();
cfg.bi_config.bi_algo = BiAlgo::Fx;
cfg.seg_config.seg_algo = SegAlgo::OneOne;
cfg.global_config.trigger_step = false;
cfg.indicators.macd.fast = 6;
cfg.indicators.macd.slow = 13;
```

## 序列化

```rust
use chan_core::config::{
    ConfigLoader, ConfigSaver,
    DefaultConfigLoader, DefaultConfigSaver,
    ConfigFormat,
};

// 加载
let cfg = DefaultConfigLoader::load_from_path("chan_config.toml")?;
let cfg = DefaultConfigLoader::load_from_str("...", ConfigFormat::Json)?;

// 保存
let toml_str = cfg.save_to_str(ConfigFormat::Toml)?;
cfg.save_to_path("out.yaml")?;          // 按扩展名决定格式

// YAML 多配置集 (ChanCoreConfig)
let cfg = ChanConfig::default();
cfg.save_to_chan_configs_yaml("configs.yaml", "my_config")?;
let loaded = ChanConfig::from_chan_configs_yaml("configs.yaml", "my_config")?;
```

## 校验

```rust
cfg.validate()?;  // 级联校验所有子配置
```

常见校验错误:
- MACD fast ≥ slow
- 指标 period = 0
- 买卖点阈值越界

## 配置集 (config_sets/)

仓库提供 165 套 YAML 预设配置, 分三组:
- `config_sets/core/` — 128 套核心组合
- `config_sets/zs/` — 30 套中枢变体
- `config_sets/bsp/` — 7 套买卖点变体

清单见 `config_sets/manifest.json`。
