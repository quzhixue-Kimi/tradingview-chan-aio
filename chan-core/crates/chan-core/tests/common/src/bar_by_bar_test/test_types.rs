// 定义 bar-by-bar 对比使用的记录结构
// 测试类型定义
// 集中定义所有测试使用的数据结构和配置
#![allow(dead_code)]

use anyhow::Result;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{env, fs, io::Write};

// ======== 测试配置 ========

/// 默认逐 Bar 尾部比较数量。
pub const DEFAULT_COMPARE_TAIL_COUNT: usize = 6;

/// 测试配置：控制对比维度与数据保存行为
/// 字段：save_data/compare_* 开关、limit、tail_count、force_batch。
#[derive(Debug, Serialize, Deserialize)]
pub struct TestConfig {
    // 是否保存数据
    #[serde(default = "default_save_data")]
    pub save_data: bool,

    // 对比选项
    #[serde(default = "default_false")]
    pub compare_klc: bool,
    #[serde(default = "default_true")]
    pub compare_bi: bool,
    #[serde(default = "default_true")]
    pub compare_seg: bool,
    #[serde(default = "default_true")]
    pub compare_segseg: bool,
    #[serde(default = "default_false")]
    pub compare_zs: bool,
    #[serde(default = "default_false")]
    pub compare_bsp: bool,
    #[serde(default = "default_false")]
    pub compare_segzs: bool,
    #[serde(default = "default_false")]
    pub compare_segbsp: bool,

    // K线数量限制
    #[serde(default = "default_limit")]
    pub limit: usize,

    // 每种结构参与逐 Bar 对比的尾部元素数量
    #[serde(default = "default_tail_count")]
    pub tail_count: usize,

    // 强制批量模式：覆盖trigger_step，一次性运行完毕后比对最终数据
    #[serde(default = "default_false")]
    pub force_batch: bool,
}

// 默认值函数
fn default_save_data() -> bool {
    false
}

fn default_true() -> bool {
    true
}

fn default_false() -> bool {
    false
}

fn default_limit() -> usize {
    10000
}

fn default_tail_count() -> usize {
    DEFAULT_COMPARE_TAIL_COUNT
}

impl Default for TestConfig {
    fn default() -> Self {
        Self {
            save_data: default_save_data(),
            compare_klc: default_false(),
            compare_bi: default_true(),
            compare_seg: default_true(),
            compare_segseg: default_true(),
            compare_zs: default_false(),
            compare_bsp: default_false(),
            compare_segzs: default_false(),
            compare_segbsp: default_false(),
            limit: default_limit(),
            tail_count: default_tail_count(),
            force_batch: default_false(),
        }
    }
}

impl TestConfig {
    /// 验证配置约束，避免非法对比口径进入主流程。
    pub fn validate(&self) -> Result<()> {
        if self.tail_count == 0 {
            anyhow::bail!("tail_count 必须大于 0");
        }
        Ok(())
    }

    /// 从环境变量加载配置
    #[allow(dead_code)]
    pub fn from_env() -> Self {
        Self {
            save_data: env::var("SAVE_DATA")
                .map(|v| v == "1" || v.to_lowercase() == "true")
                .unwrap_or(false),
            compare_klc: env::var("COMPARE_KLC")
                .map(|v| v == "1" || v.to_lowercase() == "true")
                .unwrap_or(false),
            compare_bi: env::var("COMPARE_BI")
                .map(|v| v == "1" || v.to_lowercase() == "true")
                .unwrap_or(true),
            compare_seg: env::var("COMPARE_SEG")
                .map(|v| v == "1" || v.to_lowercase() == "true")
                .unwrap_or(true),
            compare_segseg: env::var("COMPARE_SEGSEG")
                .map(|v| v == "1" || v.to_lowercase() == "true")
                .unwrap_or(true),
            compare_zs: env::var("COMPARE_ZS")
                .map(|v| v == "1" || v.to_lowercase() == "true")
                .unwrap_or(false),
            compare_bsp: env::var("COMPARE_BSP")
                .map(|v| v == "1" || v.to_lowercase() == "true")
                .unwrap_or(false),
            compare_segzs: env::var("COMPARE_SEGZS")
                .map(|v| v == "1" || v.to_lowercase() == "true")
                .unwrap_or(false),
            compare_segbsp: env::var("COMPARE_SEGBSP")
                .map(|v| v == "1" || v.to_lowercase() == "true")
                .unwrap_or(false),
            limit: env::var("LIMIT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(10000),
            tail_count: env::var("TAIL_COUNT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(default_tail_count()),
            force_batch: env::var("FORCE_BATCH")
                .map(|v| v == "1" || v.to_lowercase() == "true")
                .unwrap_or(false),
        }
    }

    /// 从TOML文件加载配置
    #[allow(dead_code)]
    pub fn from_toml_file(path: &str) -> Result<Self> {
        let content = fs::read_to_string(path)?;
        let config = toml::from_str(&content)?;
        Ok(config)
    }

    /// 创建默认配置文件
    #[allow(dead_code)]
    pub fn create_default_config_file(path: &str) -> Result<()> {
        let default_config = Self {
            save_data: false,
            compare_klc: false,
            compare_bi: true,
            compare_seg: true,
            compare_segseg: true,
            compare_zs: false,
            compare_bsp: false,
            compare_segzs: false,
            compare_segbsp: false,
            limit: 10000,
            tail_count: DEFAULT_COMPARE_TAIL_COUNT,
            force_batch: false,
        };

        let toml_content = toml::to_string_pretty(&default_config)?;
        let mut file = fs::File::create(path)?;
        file.write_all(toml_content.as_bytes())?;

        Ok(())
    }
}

// ======== 测试数据结构 ========
// 这些结构体被测试模块使用，保留核心字段

/// 输入 K 线行（原始 CSV）
/// 字段：time/open/high/low/close/volume。
#[derive(Debug, Clone)]
pub struct KluInputRow {
    pub time: DateTime<Utc>,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: Option<f64>,
}

/// KLC 状态行（逐 bar）
/// 字段：输入 bar 信息 + 当前 KLC 数量与尾部 KLC 列表。
#[derive(Debug, Clone)]
pub struct KlcStateRow {
    pub input_bar_id: usize,
    pub input_bar_time: String,
    pub klc_count: usize,
    pub tail: Vec<KlcTailRecord>,
}

/// 逐 Bar KLC 尾部记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KlcTailRecord {
    pub idx: usize,
    pub start_dt: String,
    pub end_dt: String,
    pub high: f64,
    pub low: f64,
    pub dir: String,
    pub fx: String,
    pub klu_count: usize,
}

/// 逐 Bar 笔尾部记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BiTailRecord {
    pub idx: usize,
    pub dir: String,
    pub high: f64,
    pub low: f64,
    pub start_klc_idx: usize,
    pub end_klc_idx: usize,
    pub is_sure: String,
    pub seg_idx: Option<usize>,
    pub parent_seg_idx: Option<usize>,
    pub next_idx: Option<usize>,
    pub pre_idx: Option<usize>,
    pub bsp_types: Option<String>,
    pub sure_end_cnt: usize,
}

/// 笔状态行（逐 bar）
/// 字段：当前笔计数与尾部笔列表。
#[derive(Debug, Clone)]
pub struct BiStateRow {
    pub input_bar_id: usize,
    pub input_bar_time: String,
    pub bi_count: usize,
    pub tail: Vec<BiTailRecord>,
}

/// 逐 Bar 线段尾部记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SegTailRecord {
    pub idx: usize,
    pub dir: String,
    pub high: f64,
    pub low: f64,
    pub start_bi_idx: usize,
    pub end_bi_idx: usize,
    pub is_sure: String,
    pub start_k_idx: Option<usize>,
    pub end_k_idx: Option<usize>,
    pub seg_idx: Option<usize>,
    pub parent_seg_idx: Option<usize>,
    pub zs_lst_count: usize,
    pub next_idx: Option<usize>,
    pub pre_idx: Option<usize>,
    pub eigen_dir: Option<String>,
    pub eigen_lv: Option<String>,
    pub eigen_ele0: Option<String>,
    pub eigen_ele1: Option<String>,
    pub eigen_ele1_gap: Option<bool>,
    pub eigen_ele2: Option<String>,
    pub eigen_lst: Option<String>,
    pub eigen_last_evidence_idx: Option<String>,
}

/// 线段状态行（逐 bar）
/// 字段：线段数量与尾部线段列表。
#[derive(Debug, Clone)]
pub struct SegStateRecord {
    pub input_bar_id: usize,
    pub input_bar_time: String,
    pub seg_count: usize,
    pub tail: Vec<SegTailRecord>,
}

/// 逐 Bar 中枢尾部记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZsTailRecord {
    pub idx: usize,
    pub dir: String,
    pub high: f64,
    pub low: f64,
    pub gg: f64,
    pub dd: f64,
    pub begin_bi_idx: usize,
    pub end_bi_idx: usize,
    pub is_end: String,
    pub first_bi_idx: Option<usize>,
    pub last_bi_idx: Option<usize>,
    pub bi_count: usize,
    pub bi_idx_list: Option<String>,
    pub bi_in_idx: Option<usize>,
    pub bi_out_idx: Option<usize>,
    pub is_sure: String,
    pub is_one_bi: bool,
    pub sub_zs_cnt: usize,
}

/// 中枢状态行（逐 bar）
/// 字段：中枢数量、列表元数据与尾部中枢列表。
#[derive(Debug, Clone)]
pub struct ZSStateRecord {
    pub input_bar_id: usize,
    pub input_bar_time: String,
    pub zs_count: usize,
    pub last_sure_pos: Option<i64>,
    pub last_seg_idx: Option<i64>,
    pub free_item_len: Option<usize>,
    pub tail: Vec<ZsTailRecord>,
}

/// 逐 Bar 买卖点尾部记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BspTailRecord {
    pub element_idx: usize,
    pub is_buy: bool,
    pub types: Option<String>,
    pub relate_bsp1_idx: Option<usize>,
}

/// 买卖点状态行（逐 bar）
/// 字段：买卖点数量、列表元数据与尾部买卖点列表。
#[derive(Debug, Clone)]
pub struct BSPStateRecord {
    pub input_bar_id: usize,
    pub input_bar_time: String,
    pub last_sure_pos: i64,
    pub last_sure_seg_idx: Option<i64>,
    pub bsp_count: usize,
    pub tail: Vec<BspTailRecord>,
    pub relation_non1_count: usize,
    pub relation_resolved_count: usize,
    pub relation_missing_count: usize,
    pub relation_signature: String,
}

/// 逐 Bar 线段的线段尾部记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SegSegTailRecord {
    pub idx: usize,
    pub dir: String,
    pub high: f64,
    pub low: f64,
    pub start_seg_idx: usize,
    pub end_seg_idx: usize,
    pub is_sure: String,
    pub parent_seg_idx: Option<usize>,
    pub zs_lst_count: usize,
    pub next_idx: Option<usize>,
    pub eigen_dir: Option<String>,
    pub eigen_lv: Option<String>,
    pub eigen_ele0: Option<String>,
    pub eigen_ele1: Option<String>,
    pub eigen_ele1_gap: Option<bool>,
    pub eigen_ele2: Option<String>,
    pub eigen_lst: Option<String>,
    pub eigen_last_evidence_idx: Option<String>,
}

/// 线段的线段状态行（逐 bar）
/// 字段：数量与尾部线段的线段列表。
#[derive(Debug, Clone)]
pub struct SegSegStateRecord {
    pub input_bar_id: usize,
    pub input_bar_time: String,
    pub segseg_count: usize,
    pub tail: Vec<SegSegTailRecord>,
}

/// 逐 Bar 线段中枢尾部记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SegZsTailRecord {
    pub idx: usize,
    pub zg: f64,
    pub zd: f64,
    pub gg: f64,
    pub dd: f64,
    pub begin_idx: usize,
    pub end_idx: usize,
    pub is_end: bool,
    pub dir: String,
    pub first_seg_idx: Option<usize>,
    pub last_seg_idx: Option<usize>,
    pub seg_count: usize,
    pub seg_idx_list: Option<String>,
    pub seg_in_idx: Option<usize>,
    pub seg_out_idx: Option<usize>,
    pub is_sure: bool,
    pub is_one_seg: bool,
    pub sub_zs_cnt: usize,
}

/// 线段中枢状态行（逐 bar）
/// 字段：数量、列表元数据与尾部线段中枢列表。
#[derive(Debug, Clone)]
pub struct SegZSStateRecord {
    pub input_bar_id: usize,
    pub input_bar_time: String,
    pub segzs_count: usize,
    pub segzs_last_sure_pos: Option<i64>,
    pub segzs_last_seg_idx: Option<i64>,
    pub segzs_free_item_len: Option<usize>,
    pub tail: Vec<SegZsTailRecord>,
}

/// 逐 Bar 线段买卖点尾部记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SegBspTailRecord {
    pub element_idx: usize,
    pub is_buy: bool,
    pub types: Option<String>,
    pub relate_bsp1_idx: Option<usize>,
}

/// 线段买卖点状态行（逐 bar）
/// 字段：数量、列表元数据与尾部线段买卖点列表。
#[derive(Debug, Clone)]
pub struct SegBSPStateRecord {
    pub input_bar_id: usize,
    pub input_bar_time: String,
    pub last_sure_pos: i64,
    pub last_sure_seg_idx: Option<i64>,
    pub segbsp_count: usize,
    pub tail: Vec<SegBspTailRecord>,
    pub relation_non1_count: usize,
    pub relation_resolved_count: usize,
    pub relation_missing_count: usize,
    pub relation_signature: String,
}

/// 指标状态行（逐 bar）
/// 字段：MACD/BOLL/RSI/KDJ/趋势等指标值。
#[derive(Debug, Clone)]
pub struct MetricStateRecord {
    pub input_bar_id: usize,
    pub input_bar_time: String,
    pub metric_models_len: Option<usize>,
    pub macd_len: Option<usize>,
    pub boll_len: Option<usize>,
    pub rsi_len: Option<usize>,
    pub kdj_len: Option<usize>,
    pub trend_len: Option<usize>,
}

/// 最终笔结果（批量对比）
/// 字段：笔数量与最后一笔关键信息。
#[derive(Debug, Clone)]
pub struct FinalBiData {
    pub idx: usize,
    pub start_klc_idx: usize,
    pub end_klc_idx: usize,
    pub high: f64,
    pub low: f64,
    pub dir: String,
    pub start_dt: Option<DateTime<Utc>>,
    pub end_dt: Option<DateTime<Utc>>,
    pub is_sure: String,
    pub seg_idx: Option<usize>,
    pub parent_seg_idx: Option<usize>,
    pub next_idx: Option<usize>,
    pub pre_idx: Option<usize>,
    pub bsp_types: Option<String>,
    pub sure_end_cnt: Option<usize>,
}

/// 最终线段结果（批量对比）
/// 字段：线段数量与最后一段关键信息。
#[derive(Debug, Clone)]
pub struct FinalSegData {
    pub seg_idx: usize,
    pub start_bi_idx: usize,
    pub end_bi_idx: usize,
    pub direction: String,
    pub high: f64,
    pub low: f64,
    pub is_sure: String,
    pub start_k_idx: Option<usize>,
    pub end_k_idx: Option<usize>,
    pub reason: String,
    pub zs_lst_count: usize,
    pub seg_seg_idx: Option<usize>,
    pub parent_seg_idx: Option<usize>,
    pub next_idx: Option<usize>,
    pub pre_idx: Option<usize>,
    pub eigen_dir: Option<String>,
    pub eigen_lv: Option<String>,
    pub eigen_ele0: Option<String>,
    pub eigen_ele1: Option<String>,
    pub eigen_ele1_gap: Option<bool>,
    pub eigen_ele2: Option<String>,
    pub eigen_lst: Option<String>,
    pub eigen_last_evidence_idx: Option<usize>,
}

/// 最终中枢结果（批量对比）
/// 字段：中枢数量与最后一中枢关键信息。
#[derive(Debug, Clone)]
pub struct FinalZSData {
    pub zs_idx: i64,
    pub zg: f64,
    pub zd: f64,
    pub gg: f64,
    pub dd: f64,
    pub direction: Option<String>,
    pub is_end: bool,
    pub begin_idx: Option<usize>,
    pub end_idx: Option<usize>,
    pub bi_count: usize,
    pub first_bi_idx: Option<usize>,
    pub last_bi_idx: Option<usize>,
    pub bi_idx_list: Option<String>,
    pub bi_in_idx: Option<usize>,
    pub bi_out_idx: Option<usize>,
    pub is_sure: Option<bool>,
    pub is_one_bi_zs: Option<bool>,
    pub sub_zs_cnt: Option<usize>,
}

/// 最终买卖点结果（批量对比）
/// 字段：数量、类型、关联与特征。
#[derive(Debug, Clone)]
pub struct FinalBSPData {
    pub bi_idx: usize,
    pub is_buy: bool,
    pub bsp_types: Vec<String>,
    pub relate_bsp1_bi_idx: Option<usize>,
    pub features: Option<String>,
    pub k_idx: Option<usize>,
    pub is_segbsp: Option<bool>,
}

/// 最终线段的线段结果（批量对比）
/// 字段：数量与最后一段关键信息。
#[derive(Debug, Clone)]
pub struct FinalSegSegData {
    pub seg_seg_idx: usize,
    pub start_seg_idx: usize,
    pub end_seg_idx: usize,
    pub direction: String,
    pub high: f64,
    pub low: f64,
    pub is_sure: String,
}

/// 最终线段中枢结果（批量对比）
/// 字段：数量与最后一中枢关键信息。
#[derive(Debug, Clone)]
pub struct FinalSegZSData {
    pub segzs_idx: i64,
    pub zg: f64,
    pub zd: f64,
    pub gg: f64,
    pub dd: f64,
    pub direction: Option<String>,
    pub is_end: bool,
    pub begin_idx: Option<usize>,
    pub end_idx: Option<usize>,
    pub seg_count: usize,
    pub first_seg_idx: Option<usize>,
    pub last_seg_idx: Option<usize>,
}

/// 最终线段买卖点结果（批量对比）
/// 字段：数量、类型与关联信息。
#[derive(Debug, Clone)]
pub struct FinalSegBSPData {
    pub seg_idx: usize,
    pub is_buy: bool,
    pub bsp_types: Vec<String>,
    pub relate_bsp1_seg_idx: Option<usize>,
}
