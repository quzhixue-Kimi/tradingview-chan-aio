// 回归测试：逐条对比 Rust 与 Python 固化输出
//! 线段重构逐Bar集成测试
//! 通过逐Bar与Python实现比对测试，验证缠论各个组件功能
//! 注意：本测试已全面改用CSV格式数据，不再采用Parquet格式
//!
//! 使用CSV格式的步骤：
//! 1. 首先需要将现有的Parquet文件转换为CSV文件
//! 2. 可以使用 script/parquet_to_csv.py 脚本进行转换:
//!    ```bash
//!    python script/parquet_to_csv.py test_data/klu_1m.parquet
//!    python script/parquet_to_csv.py test_data/python_bar_to_klc_state_1m.parquet
//!    python script/parquet_to_csv.py test_data/python_bar_to_bi_state_1m.parquet
//!    # ... 类似地转换其他所需的文件
//!    ```
//! 3. 转换完成后，可以使用同样的方式运行测试，测试将自动优先使用CSV格式数据

use ::chan_core as chan_core_public;
use chan_core::{CFreq, ChanConfig, ChanEngine, ChanEngineInternalExt, KLineType, KLineUnit};
use indicatif::{ProgressBar, ProgressStyle};
use std::path::Path;

#[allow(unused_imports)]
mod chan_core {
    pub use super::chan_core_public::common;
    pub use super::chan_core_public::common::*;
    pub use super::chan_core_public::config;
    pub use super::chan_core_public::config::*;
    pub use super::chan_core_public::domain;
    pub use super::chan_core_public::domain::*;
    pub use super::chan_core_public::engine::ChanEngine;
    pub use super::chan_core_public::internal::engine::*;
    pub use super::chan_core_public::internal::persist::*;
    pub use super::chan_core_public::internal::pipeline;
    pub use super::chan_core_public::internal::pipeline::bar_generator;
    pub use super::chan_core_public::internal::pipeline::bar_generator::BarData;
    pub use super::chan_core_public::internal::pipeline::*;
    pub use super::chan_core_public::multi_chan::*;
    pub use super::chan_core_public::prelude;
}

// 直接把共享测试模块编入当前 integration test，避免外部测试支持 crate 依赖链不稳定。
#[path = "../common/src/api.rs"]
mod api;
#[path = "../common/src/bar_by_bar_test/mod.rs"]
mod bar_by_bar_test;
#[path = "../common/src/time.rs"]
mod time;

// 导入统一测试 helper
use crate::api as test_api;
use test_api::comparators::{
    ComponentComparison, compare_bi, compare_bsp, compare_klc, compare_klc_state, compare_metrics,
    compare_seg, compare_segbsp, compare_segseg, compare_segzs, compare_zs,
    validate_bi_bsp_relations, validate_seg_bsp_relations,
};
use test_api::data_loaders::*;
use test_api::reporters::{
    ComparisonResult, print_bsp_details_table, print_comparison_table, print_segbsp_details_table,
    save_results_to_csv,
};
use test_api::test_types::{BiStateRow, BiTailRecord, SegStateRecord, SegTailRecord, TestConfig};
use test_api::test_utils::*;

/// 收集本地仓库 `test_data/` 中当前测试真正需要的基线文件。
/// 仅用于“未显式注入 CHAN_TEST_DATA_DIR”的本地裸跑场景，避免把不完整仓库样本误判成失败。
fn collect_missing_local_baselines(test_config: &TestConfig, test_data_root: &Path) -> Vec<String> {
    let required_files = if test_config.force_batch {
        vec![
            ("K线输入", "klu_1m.csv", true),
            ("最终K线组合", "python_klc_1m.csv", test_config.compare_klc),
            ("最终笔", "python_bi_1m.csv", test_config.compare_bi),
            ("最终线段", "python_seg_1m.csv", test_config.compare_seg),
            ("最终中枢", "python_zs_1m.csv", test_config.compare_zs),
            ("最终买卖点", "python_bsp_1m.csv", test_config.compare_bsp),
            (
                "最终线段线段",
                "python_segseg_1m.csv",
                test_config.compare_segseg,
            ),
            (
                "最终线段买卖点",
                "python_segbsp_1m.csv",
                test_config.compare_segbsp,
            ),
        ]
    } else {
        vec![
            ("K线输入", "klu_1m.csv", true),
            ("K线组合状态", "python_bar_to_klc_state_1m.csv", true),
            (
                "笔状态",
                "python_bar_to_bi_state_1m.csv",
                test_config.compare_bi,
            ),
            (
                "线段状态",
                "python_bar_to_seg_state_1m.csv",
                test_config.compare_seg,
            ),
            (
                "中枢状态",
                "python_bar_to_zs_state_1m.csv",
                test_config.compare_zs,
            ),
            (
                "买卖点状态",
                "python_bar_to_bsp_state_1m.csv",
                test_config.compare_bsp,
            ),
            (
                "线段线段状态",
                "python_bar_to_segseg_state_1m.csv",
                test_config.compare_segseg,
            ),
            (
                "线段中枢状态",
                "python_bar_to_segzs_state_1m.csv",
                test_config.compare_segzs,
            ),
            (
                "线段买卖点状态",
                "python_bar_to_segbsp_state_1m.csv",
                test_config.compare_segbsp,
            ),
        ]
    };

    required_files
        .into_iter()
        .filter_map(|(label, file_name, enabled)| {
            let path = test_data_root.join(file_name);
            if enabled && !path.exists() {
                Some(format!("{}: {}", label, path.display()))
            } else {
                None
            }
        })
        .collect()
}

/// 批量模式测试：一次性处理所有数据，然后比对最终结果
fn run_batch_mode_test(
    analyzer: &mut ChanEngine,
    kl_input_data: &[test_api::test_types::KluInputRow],
    test_config: &TestConfig,
) -> Result<(), Box<dyn std::error::Error>> {
    println!("🚀 批量模式：一次性处理所有K线数据...");

    let pb = ProgressBar::new(kl_input_data.len() as u64);
    pb.set_style(ProgressStyle::default_bar().template(
        "{spinner:.green} [{elapsed_precise}] [{bar:40.cyan/blue}] {pos}/{len} ({eta}) [{per_sec}]",
    )?);

    // 一次性处理所有K线数据
    for input_row in kl_input_data {
        let current_klu_vec_idx = analyzer.context().kline_units_len();
        let klu = KLineUnit::new(
            current_klu_vec_idx,
            CFreq::from_kl_type(KLineType::Min1),
            input_row
                .time
                .timestamp_nanos_opt()
                .expect("Invalid timestamp"),
            input_row.open,
            input_row.high,
            input_row.low,
            input_row.close,
            None,
            true,
        )?;

        analyzer.on_bar(&klu)?;
        pb.inc(1);
    }

    pb.finish_with_message("批量处理完成");

    println!("📊 开始最终数据比对...");

    // 加载Python最终结果数据
    println!("加载Python最终结果数据...");
    let python_klc_data = if test_config.compare_klc {
        load_final_klc_data()?
    } else {
        Vec::new()
    };
    let python_bi_data = if test_config.compare_bi {
        load_final_bi_data()?
    } else {
        Vec::new()
    };
    let python_seg_data = if test_config.compare_seg {
        load_final_seg_data()?
    } else {
        Vec::new()
    };
    let python_zs_data = if test_config.compare_zs {
        load_final_zs_data()?
    } else {
        Vec::new()
    };
    let python_bsp_data = if test_config.compare_bsp {
        load_final_bsp_data()?
    } else {
        Vec::new()
    };
    let python_segseg_data = if test_config.compare_segseg {
        load_final_seg_seg_data()?
    } else {
        Vec::new()
    };
    let python_segbsp_data = if test_config.compare_segbsp {
        load_final_segbsp_data()?
    } else {
        Vec::new()
    };

    // 比对最终结果 - 使用现有的state比较函数进行详细比对
    let mut has_error = false;
    let mut has_mismatch = false;
    let final_bar_idx = kl_input_data.len() - 1; // 最后一个bar的索引

    // 创建ComparisonResult来收集统计数据，用于生成统计报表
    let mut final_comparison_result = ComparisonResult {
        kl_index: final_bar_idx,
        klc_comparison: None,
        bi_comparison: None,
        seg_comparison: None,
        zs_comparison: None,
        bsp_comparison: None,
        segseg_comparison: None,
        segzs_comparison: None,
        segbsp_comparison: None,
        metric_comparison: None,
    };

    if test_config.compare_klc {
        match compare_klc(analyzer.context(), final_bar_idx, &python_klc_data) {
            Ok(result) => {
                if !result.matches {
                    println!(
                        "❌ 最终K线合并数据比对失败: Rust {} 条, Python {} 条",
                        result.actual_count, result.expected_count
                    );
                    has_error = true;
                }
                // 保存到ComparisonResult
                final_comparison_result.klc_comparison = Some(result);
            }
            Err(e) => {
                println!("❌ 最终K线合并数据比对出错: {}", e);
                has_error = true;
            }
        }
    }

    if test_config.compare_bi {
        if !python_bi_data.is_empty() {
            let tail = python_bi_data
                .iter()
                .rev()
                .take(test_config.tail_count)
                .map(|bi| BiTailRecord {
                    idx: bi.idx,
                    dir: bi.dir.clone(),
                    high: bi.high,
                    low: bi.low,
                    start_klc_idx: bi.start_klc_idx,
                    end_klc_idx: bi.end_klc_idx,
                    is_sure: bi.is_sure.clone(),
                    seg_idx: None,
                    parent_seg_idx: bi.parent_seg_idx,
                    next_idx: bi.next_idx,
                    pre_idx: bi.pre_idx,
                    bsp_types: bi.bsp_types.clone(),
                    sure_end_cnt: bi.sure_end_cnt.unwrap_or(0),
                })
                .collect();
            let final_bi_state = BiStateRow {
                input_bar_id: final_bar_idx,
                input_bar_time: "final".to_string(),
                bi_count: python_bi_data.len(),
                tail,
            };

            match compare_bi(analyzer.context(), final_bar_idx, &final_bi_state) {
                Ok(result) => {
                    if !result.matches {
                        println!(
                            "❌ 最终笔数据比对失败: Rust {} 条, Python {} 条",
                            result.actual_count, result.expected_count
                        );
                        has_error = true;
                    }
                    // 保存到ComparisonResult
                    final_comparison_result.bi_comparison = Some(result);
                }
                Err(e) => {
                    println!("❌ 最终笔数据比对出错: {}", e);
                    has_error = true;
                }
            }
        } else {
            // Python没有笔数据，检查Rust是否也没有
            if !analyzer.context().bis.is_empty() {
                println!(
                    "❌ 最终笔数据比对失败: Rust有 {} 条笔，但Python没有",
                    analyzer.context().bis.len()
                );
                has_error = true;
            }
        }
    }

    if test_config.compare_seg {
        if !python_seg_data.is_empty() {
            let tail = python_seg_data
                .iter()
                .rev()
                .take(test_config.tail_count)
                .map(|seg| SegTailRecord {
                    idx: seg.seg_idx,
                    dir: seg.direction.clone(),
                    high: seg.high,
                    low: seg.low,
                    start_bi_idx: seg.start_bi_idx,
                    end_bi_idx: seg.end_bi_idx,
                    is_sure: seg.is_sure.clone(),
                    start_k_idx: seg.start_k_idx,
                    end_k_idx: seg.end_k_idx,
                    seg_idx: seg.seg_seg_idx,
                    parent_seg_idx: seg.parent_seg_idx,
                    zs_lst_count: seg.zs_lst_count,
                    next_idx: seg.next_idx,
                    pre_idx: seg.pre_idx,
                    eigen_dir: seg.eigen_dir.clone(),
                    eigen_lv: seg.eigen_lv.clone(),
                    eigen_ele0: seg.eigen_ele0.clone(),
                    eigen_ele1: seg.eigen_ele1.clone(),
                    eigen_ele1_gap: seg.eigen_ele1_gap,
                    eigen_ele2: seg.eigen_ele2.clone(),
                    eigen_lst: seg.eigen_lst.clone(),
                    eigen_last_evidence_idx: seg.eigen_last_evidence_idx.map(|v| v.to_string()),
                })
                .collect();
            let final_seg_state = SegStateRecord {
                input_bar_id: final_bar_idx,
                input_bar_time: "final".to_string(),
                seg_count: python_seg_data.len(),
                tail,
            };

            match compare_seg(analyzer.context(), final_bar_idx, &final_seg_state) {
                Ok(result) => {
                    if !result.matches {
                        println!(
                            "❌ 最终线段数据比对失败: Rust {} 条, Python {} 条",
                            result.actual_count, result.expected_count
                        );
                        has_error = true;
                    }
                    // 保存到ComparisonResult
                    final_comparison_result.seg_comparison = Some(result);
                }
                Err(e) => {
                    println!("❌ 最终线段数据比对出错: {}", e);
                    has_error = true;
                }
            }
        } else {
            // Python没有线段数据，检查Rust是否也没有
            if !analyzer.context().segs.is_empty() {
                println!(
                    "❌ 最终线段数据比对失败: Rust有 {} 条线段，但Python没有",
                    analyzer.context().segs.len()
                );
                has_error = true;
            }
        }
    }

    // 其他比对项保持简单的数量比对，避免过于复杂
    if test_config.compare_zs {
        let rust_zs_count = analyzer.context().bzs.len();
        let python_zs_count = python_zs_data.len();
        let zs_matches = rust_zs_count == python_zs_count;
        if !zs_matches {
            println!(
                "❌ 最终中枢数据数量不匹配: Rust {} 条, Python {} 条",
                rust_zs_count, python_zs_count
            );
            has_error = true;
        }
        // 保存到ComparisonResult
        final_comparison_result.zs_comparison = Some(ComponentComparison {
            matches: zs_matches,
            actual_count: rust_zs_count,
            expected_count: python_zs_count,
        });
    }

    if test_config.compare_bsp {
        if let Err(e) = validate_bi_bsp_relations(analyzer, final_bar_idx) {
            println!("❌ 最终笔级买卖点关联校验失败: {}", e);
            has_error = true;
        }

        let rust_bsp_count = analyzer.bi_bsp_count();
        let python_bsp_count = python_bsp_data.len();
        let bsp_matches = rust_bsp_count == python_bsp_count;
        if !bsp_matches {
            println!(
                "❌ 最终买卖点数据数量不匹配: Rust {} 条, Python {} 条",
                rust_bsp_count, python_bsp_count
            );
            has_error = true;
        }
        // 保存到ComparisonResult
        final_comparison_result.bsp_comparison = Some(ComponentComparison {
            matches: bsp_matches,
            actual_count: rust_bsp_count,
            expected_count: python_bsp_count,
        });
    }

    if test_config.compare_segseg {
        let rust_segseg_count = analyzer.context().segs_seg.len();
        let python_segseg_count = python_segseg_data.len();
        let segseg_matches = rust_segseg_count == python_segseg_count;
        if !segseg_matches {
            println!(
                "❌ 最终线段线段数据数量不匹配: Rust {} 条, Python {} 条",
                rust_segseg_count, python_segseg_count
            );
            has_error = true;
        }
        // 保存到ComparisonResult
        final_comparison_result.segseg_comparison = Some(ComponentComparison {
            matches: segseg_matches,
            actual_count: rust_segseg_count,
            expected_count: python_segseg_count,
        });
    }

    if test_config.compare_segbsp {
        if let Err(e) = validate_seg_bsp_relations(analyzer, final_bar_idx) {
            println!("❌ 最终线段级买卖点关联校验失败: {}", e);
            has_error = true;
        }

        let rust_segbsp_count = analyzer.seg_bsp_count();
        let python_segbsp_count = python_segbsp_data.len();
        let segbsp_matches = rust_segbsp_count == python_segbsp_count;
        if !segbsp_matches {
            println!(
                "❌ 最终线段买卖点数据数量不匹配: Rust {} 条, Python {} 条",
                rust_segbsp_count, python_segbsp_count
            );
            has_error = true;
        }
        // 保存到ComparisonResult
        final_comparison_result.segbsp_comparison = Some(ComponentComparison {
            matches: segbsp_matches,
            actual_count: rust_segbsp_count,
            expected_count: python_segbsp_count,
        });
    }

    // 显示统计报表 - 与逐bar模式相同的报表格式
    println!("\n=== 批量模式统计报表 ===");
    let comparison_results = vec![final_comparison_result];
    match print_comparison_table(&comparison_results) {
        Ok(_) => {}
        Err(e) => println!("生成批量模式对比表格时出错: {:?}", e),
    }

    // 显示详细的买卖点分析表格
    if test_config.compare_bsp {
        println!("\n=== 笔级买卖点详细分析 ===");
        match print_bsp_details_table(analyzer) {
            Ok(true) => {}
            Ok(false) => {
                has_mismatch = true;
            }
            Err(e) => {
                println!("生成笔级买卖点详细表格时出错: {:?}", e);
                has_error = true;
            }
        }
    }

    if test_config.compare_segbsp {
        println!("\n=== 线段级买卖点详细分析 ===");
        match print_segbsp_details_table(analyzer) {
            Ok(true) => {}
            Ok(false) => {
                has_mismatch = true;
            }
            Err(e) => {
                println!("生成线段级买卖点详细表格时出错: {:?}", e);
                has_error = true;
            }
        }
    }

    // 如果需要，保存结果到CSV
    if test_config.save_data {
        save_results_to_csv(analyzer)?;
    }

    if has_error {
        panic!("批量模式测试中发现错误，详情见上方信息");
    }

    if has_mismatch {
        panic!("批量模式测试完成：存在数据差异，详见上方表格输出");
    }

    println!("🎉 批量模式测试全部完成!");
    Ok(())
}

/// 加载测试配置，直接从test_config.toml文件读取
fn load_test_config() -> TestConfig {
    let test_config_path =
        std::env::var("CHAN_TEST_CONFIG").unwrap_or_else(|_| "test_config.toml".to_string());

    // 从文件加载配置
    if Path::new(&test_config_path).exists() {
        match TestConfig::from_toml_file(&test_config_path) {
            Ok(config) => {
                config.validate().expect("测试配置非法");
                println!("✅ 测试配置加载成功: {}", test_config_path);
                config
            }
            Err(e) => {
                println!("❌ 配置读取失败: {}", e);
                println!("使用默认配置");
                TestConfig::default()
            }
        }
    } else {
        println!("⚠️  配置文件不存在: {}", test_config_path);
        match TestConfig::create_default_config_file(&test_config_path) {
            Ok(_) => {
                println!("✅ 已创建默认配置文件: {}", test_config_path);
            }
            Err(e) => println!("❌ 创建配置文件失败: {}", e),
        }
        TestConfig::default()
    }
}

/// 运行逐Bar对比测试
fn run_bar_by_bar_test(test_config: &TestConfig) -> Result<(), Box<dyn std::error::Error>> {
    // 1. 加载测试数据
    let (
        mut kl_input_data,
        klc_state_data,
        bi_state_data,
        seg_state_data,
        zs_state_data,
        bsp_state_data,
        segseg_state_data,
        segzs_state_data,
        segbsp_state_data,
        metric_state_data,
    ) = load_test_data(test_config)?;

    // 限制K线数量 (limit=0表示无限制)
    if test_config.limit > 0 && kl_input_data.len() > test_config.limit {
        println!(
            "应用K线数量限制: {} -> {}",
            kl_input_data.len(),
            test_config.limit
        );
        kl_input_data.truncate(test_config.limit);
    } else if test_config.limit == 0 {
        println!("K线数量: {} (无限制)", kl_input_data.len());
    } else {
        println!(
            "K线数量: {} (限制: {})",
            kl_input_data.len(),
            test_config.limit
        );
    }

    // 验证K线数据
    if kl_input_data.is_empty() {
        panic!("❌ 测试失败: K线输入数据为空！无法进行测试。");
    }

    // 验证数据一致性：如果Python有大量分析结果，但我们没有足够的K线数据，应该报错
    if !bi_state_data.is_empty() && kl_input_data.len() < 100 {
        panic!(
            "❌ 测试失败: K线数据过少({})，但Python状态数据显示有{}条笔状态数据，数据不一致！",
            kl_input_data.len(),
            bi_state_data.len()
        );
    }

    // 2. 配置缠论引擎 - 直接加载YAML配置
    println!("配置缠论引擎...");
    let yaml_config_path = get_data_path("../test_data/chan_config.yaml");

    println!("Python生成的YAML配置: {:?}", yaml_config_path);

    let mut config = match ChanConfig::from_path_or_default_sample(&yaml_config_path) {
        Ok(cfg) => {
            println!("✅ 配置加载成功");
            cfg
        }
        Err(e) => {
            panic!("配置加载失败: {:?}", e);
        }
    };

    // 如果启用强制批量模式，覆盖trigger_step
    if test_config.force_batch {
        println!("🔄 强制批量模式启用，覆盖 trigger_step = false");
        config.global_config.trigger_step = false;
    }

    println!("  trigger_step: {}", config.global_config.trigger_step);
    println!("  print_err_time: {}", config.global_config.print_err_time);
    println!(
        "  笔级 divergence_rate: {:.2}",
        config.bs_point_config.b_conf.divergence_rate
    );
    println!(
        "  笔级 bsp1_only_multibi_zs: {}",
        config.bs_point_config.b_conf.bsp1_only_multibi_zs
    );
    println!(
        "  笔级 macd_algo: {:?}",
        config.bs_point_config.b_conf.macd_algo
    );
    println!(
        "  线段级 macd_algo: {:?}",
        config.seg_bs_point_config.b_conf.macd_algo
    );

    // 3. 打印买卖点配置详情

    // 4. 设置引擎和进度条
    let mut analyzer = ChanEngine::new(config);

    if test_config.force_batch {
        // 批量模式：一次性处理所有数据，然后比对最终结果
        return run_batch_mode_test(&mut analyzer, &kl_input_data, test_config);
    }

    println!("开始逐K线处理对比测试...");
    let pb = ProgressBar::new(kl_input_data.len() as u64);
    pb.set_style(ProgressStyle::default_bar().template(
        "{spinner:.green} [{elapsed_precise}] [{bar:40.cyan/blue}] {pos}/{len} ({eta}) [{per_sec}]",
    )?);

    // 5. 逐条处理数据并比较
    let mut comparison_results = Vec::new();
    let mut has_fatal_error = false;
    let mut has_mismatch = false;

    for (i, input_row) in kl_input_data.iter().enumerate() {
        // 创建并处理当前K线
        let current_klu_vec_idx = analyzer.context().kline_units_len();
        let klu = KLineUnit::new(
            current_klu_vec_idx,
            CFreq::from_kl_type(KLineType::Min1),
            input_row
                .time
                .timestamp_nanos_opt()
                .expect("Invalid timestamp"),
            input_row.open,
            input_row.high,
            input_row.low,
            input_row.close,
            None,
            true,
        )?;

        analyzer.on_bar(&klu)?;
        let ctx = analyzer.context();

        // 创建当前K线的比较结果
        let mut comparison_result = ComparisonResult {
            kl_index: i,
            klc_comparison: None,
            bi_comparison: None,
            seg_comparison: None,
            zs_comparison: None,
            bsp_comparison: None,
            segseg_comparison: None,
            segzs_comparison: None,
            segbsp_comparison: None,
            metric_comparison: None,
        };

        // 对比笔
        if test_config.compare_klc && !klc_state_data.is_empty() && i < klc_state_data.len() {
            let klc_truth = &klc_state_data[i];
            match compare_klc_state(ctx, i, klc_truth) {
                Ok(result) => {
                    if !result.matches {
                        has_mismatch = true;
                    }
                    comparison_result.klc_comparison = Some(result);
                }
                Err(e) => {
                    println!("❌ KLC比较失败: {}", e);
                    has_fatal_error = true;
                }
            }
        }

        // 对比笔
        if test_config.compare_bi && !bi_state_data.is_empty() && i < bi_state_data.len() {
            let bi_truth = &bi_state_data[i];
            match compare_bi(ctx, i, bi_truth) {
                Ok(result) => {
                    if !result.matches {
                        has_mismatch = true;
                    }
                    comparison_result.bi_comparison = Some(result);
                }
                Err(e) => {
                    println!("❌ 笔比较失败: {}", e);
                    has_fatal_error = true;
                }
            }
        }

        // 对比线段
        if test_config.compare_seg && !seg_state_data.is_empty() && i < seg_state_data.len() {
            let seg_truth = &seg_state_data[i];
            match compare_seg(ctx, i, seg_truth) {
                Ok(result) => {
                    if !result.matches {
                        has_mismatch = true;
                    }
                    comparison_result.seg_comparison = Some(result);
                }
                Err(e) => {
                    println!("❌ 线段比较失败: {}", e);
                    has_fatal_error = true;
                }
            }
        }

        // 对比中枢
        if test_config.compare_zs && !zs_state_data.is_empty() && i < zs_state_data.len() {
            let zs_truth = &zs_state_data[i];
            match compare_zs(&analyzer, i, zs_truth) {
                Ok(result) => {
                    if !result.matches {
                        has_mismatch = true;
                    }
                    comparison_result.zs_comparison = Some(result);
                }
                Err(e) => {
                    println!("❌ 中枢比较失败: {}", e);
                    has_fatal_error = true;
                }
            }
        }

        // 对比买卖点
        if test_config.compare_bsp && !bsp_state_data.is_empty() && i < bsp_state_data.len() {
            let bsp_truth = &bsp_state_data[i];
            match compare_bsp(&analyzer, i, bsp_truth) {
                Ok(result) => {
                    if !result.matches {
                        has_mismatch = true;
                    }
                    comparison_result.bsp_comparison = Some(result);
                }
                Err(e) => {
                    println!("❌ 买卖点比较失败: {}", e);
                    has_fatal_error = true;
                }
            }
        }

        // 对比线段线段
        if test_config.compare_segseg
            && !segseg_state_data.is_empty()
            && i < segseg_state_data.len()
        {
            let segseg_truth = &segseg_state_data[i];
            match compare_segseg(ctx, i, segseg_truth) {
                Ok(result) => {
                    if !result.matches {
                        has_mismatch = true;
                    }
                    comparison_result.segseg_comparison = Some(result);
                }
                Err(e) => {
                    println!("❌ 线段线段比较失败: {}", e);
                    has_fatal_error = true;
                }
            }
        }

        // 对比线段中枢
        if test_config.compare_segzs && !segzs_state_data.is_empty() && i < segzs_state_data.len() {
            let segzs_truth = &segzs_state_data[i];
            match compare_segzs(&analyzer, i, segzs_truth) {
                Ok(result) => {
                    if !result.matches {
                        has_mismatch = true;
                    }
                    comparison_result.segzs_comparison = Some(result);
                }
                Err(e) => {
                    println!("❌ 线段中枢比较失败: {}", e);
                    has_fatal_error = true;
                }
            }
        }

        // 对比线段买卖点
        if test_config.compare_segbsp
            && !segbsp_state_data.is_empty()
            && i < segbsp_state_data.len()
        {
            let segbsp_truth = &segbsp_state_data[i];
            match compare_segbsp(&analyzer, i, segbsp_truth) {
                Ok(result) => {
                    if !result.matches {
                        has_mismatch = true;
                    }
                    comparison_result.segbsp_comparison = Some(result);
                }
                Err(e) => {
                    println!("❌ 线段买卖点比较失败: {}", e);
                    has_fatal_error = true;
                }
            }
        }

        // 对比指标（若提供 Python 基线）
        if !metric_state_data.is_empty() && i < metric_state_data.len() {
            let metric_truth = &metric_state_data[i];
            match compare_metrics(ctx, i, metric_truth) {
                Ok(result) => {
                    if !result.matches {
                        has_mismatch = true;
                    }
                    comparison_result.metric_comparison = Some(result);
                }
                Err(e) => {
                    println!("❌ 指标比较失败: {}", e);
                    has_fatal_error = true;
                }
            }
        }

        comparison_results.push(comparison_result);
        pb.inc(1);
    }

    pb.finish_with_message("测试完成");

    // trigger_step=false 时，Python 在全部处理完后统一补算线段/中枢/买卖点
    // 为保持对齐，这里在逐Bar循环结束后再补算一次
    if !analyzer.need_cal_step_by_step() {
        analyzer.cal_seg_and_zs()?;
    }

    if test_config.compare_bsp
        && let Err(e) = validate_bi_bsp_relations(&analyzer, kl_input_data.len() - 1)
    {
        println!("❌ 笔级买卖点关联校验失败: {}", e);
        has_fatal_error = true;
    }

    if test_config.compare_segbsp
        && let Err(e) = validate_seg_bsp_relations(&analyzer, kl_input_data.len() - 1)
    {
        println!("❌ 线段级买卖点关联校验失败: {}", e);
        has_fatal_error = true;
    }

    // 6. 显示对比表格
    match print_comparison_table(&comparison_results) {
        Ok(_) => {}
        Err(e) => println!("生成对比表格时出错: {:?}", e),
    }

    // 6.1 显示详细的买卖点分析表格
    if test_config.compare_bsp {
        println!("\n=== 笔级买卖点详细分析 ===");
        match print_bsp_details_table(&analyzer) {
            Ok(true) => {}
            Ok(false) => {
                has_mismatch = true;
            }
            Err(e) => {
                println!("生成笔级买卖点详细表格时出错: {:?}", e);
                has_fatal_error = true;
            }
        }
    }

    if test_config.compare_segbsp {
        println!("\n=== 线段级买卖点详细分析 ===");
        match print_segbsp_details_table(&analyzer) {
            Ok(true) => {}
            Ok(false) => {
                has_mismatch = true;
            }
            Err(e) => {
                println!("生成线段级买卖点详细表格时出错: {:?}", e);
                has_fatal_error = true;
            }
        }
    }

    // 7. 如果需要，保存结果到CSV
    if test_config.save_data {
        save_results_to_csv(&analyzer)?;
    }

    // 如果有致命错误，测试失败
    if has_fatal_error {
        panic!("测试中发现致命错误，详情见上方错误信息");
    }

    if has_mismatch {
        panic!("测试完成：存在数据差异，详见上方表格输出");
    }

    println!("测试全部完成!");
    Ok(())
}

/// 主测试函数 - 线段重构逐Bar集成测试
///
/// 加载预准备好的测试数据，运行Rust缠论分析引擎，并与Python参考实现的结果进行对比
///
/// 配置通过 test_config.toml 文件控制，包含以下选项：
/// - save_data: 是否保存测试结果数据
/// - compare_bi: 是否比较笔
/// - compare_seg: 是否比较线段  
/// - compare_segseg: 是否比较线段的线段
/// - compare_zs: 是否比较中枢
/// - compare_bsp: 是否比较买卖点
/// - compare_segzs: 是否比较线段中枢
/// - compare_segbsp: 是否比较线段买卖点
/// - limit: K线数量限制 (0表示无限制)
///
/// 使用方式:
/// ```bash
/// # 运行测试 (配置通过 test_config.toml 控制)
/// cargo test --test integration_bar_by_bar_test -- --nocapture
/// ```
///
/// 修改测试配置:
/// ```toml
/// # test_config.toml
/// save_data = false
/// compare_bi = true
/// compare_seg = true
/// compare_segseg = true
/// compare_zs = true
/// compare_bsp = true
/// compare_segzs = true
/// compare_segbsp = true
/// limit = 10000
/// ```
#[test]
fn test_bar_by_bar() {
    // 加载测试配置
    let test_config = load_test_config();

    // 打印测试配置
    println!("=== 缠论逐Bar对比测试 ===");

    println!("最终测试配置:");
    println!("  强制批量模式: {}", test_config.force_batch);
    println!("  尾部比较数量: {}", test_config.tail_count);
    println!("  保存数据: {}", test_config.save_data);
    println!("  比较笔: {}", test_config.compare_bi);
    println!("  比较线段: {}", test_config.compare_seg);
    println!("  比较线段线段: {}", test_config.compare_segseg);
    println!("  比较中枢: {}", test_config.compare_zs);
    println!("  比较买卖点: {}", test_config.compare_bsp);
    println!("  比较线段中枢: {}", test_config.compare_segzs);
    println!("  比较线段买卖点: {}", test_config.compare_segbsp);

    // 显示启用的比较项 (对应Go版本的输出格式)
    print!("启用的比较项: ");
    let mut enabled_items = Vec::new();
    if test_config.compare_bi {
        enabled_items.push("笔");
    }
    if test_config.compare_seg {
        enabled_items.push("线段");
    }
    if test_config.compare_segseg {
        enabled_items.push("线段线段");
    }
    if test_config.compare_zs {
        enabled_items.push("中枢");
    }
    if test_config.compare_bsp {
        enabled_items.push("买卖点");
    }
    if test_config.compare_segzs {
        enabled_items.push("线段中枢");
    }
    if test_config.compare_segbsp {
        enabled_items.push("线段买卖点");
    }

    if enabled_items.is_empty() {
        println!("无");
    } else {
        println!("{}", enabled_items.join(" "));
    }
    println!();
    println!(
        "  K线数量限制: {}",
        if test_config.limit == 0 {
            "无限制".to_string()
        } else {
            test_config.limit.to_string()
        }
    );

    let test_data_root = std::env::var_os("CHAN_TEST_DATA_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test_data"));
    let missing = collect_missing_local_baselines(&test_config, &test_data_root);
    assert!(missing.is_empty(), "Python baselines missing: {}", missing.join(" | "));

    // 运行测试逻辑
    match run_bar_by_bar_test(&test_config) {
        Ok(_) => {
            println!("集成测试执行成功!");
        }
        Err(e) => {
            panic!("集成测试失败: {:?}", e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::collect_missing_local_baselines;
    use crate::bar_by_bar_test::test_types::TestConfig;
    use std::fs;
    use tempfile::TempDir;

    fn write_file(dir: &TempDir, name: &str) {
        fs::write(dir.path().join(name), "stub").expect("测试文件写入失败");
    }

    #[test]
    fn local_batch_precheck_only_requires_batch_outputs() {
        let dir = TempDir::new().expect("临时目录创建失败");
        write_file(&dir, "klu_1m.csv");
        write_file(&dir, "python_bsp_1m.csv");

        let config = TestConfig {
            compare_bi: false,
            compare_seg: false,
            compare_zs: false,
            compare_bsp: true,
            compare_segseg: false,
            compare_segzs: false,
            compare_segbsp: false,
            force_batch: true,
            ..TestConfig::default()
        };

        let missing = collect_missing_local_baselines(&config, dir.path());
        assert!(
            missing.is_empty(),
            "批量模式只比较买卖点时不应额外要求逐 bar 状态文件，实际缺失: {:?}",
            missing
        );
    }

    #[test]
    fn local_bar_by_bar_precheck_does_not_require_seg_state_for_bsp() {
        let dir = TempDir::new().expect("临时目录创建失败");
        write_file(&dir, "klu_1m.csv");
        write_file(&dir, "python_bar_to_klc_state_1m.csv");
        write_file(&dir, "python_bar_to_bsp_state_1m.csv");

        let config = TestConfig {
            compare_bi: false,
            compare_seg: false,
            compare_zs: false,
            compare_bsp: true,
            compare_segseg: false,
            compare_segzs: false,
            compare_segbsp: false,
            force_batch: false,
            ..TestConfig::default()
        };

        let missing = collect_missing_local_baselines(&config, dir.path());
        assert!(
            missing.is_empty(),
            "逐 bar 模式只比较买卖点时不应额外要求线段状态文件，实际缺失: {:?}",
            missing
        );
    }
}
