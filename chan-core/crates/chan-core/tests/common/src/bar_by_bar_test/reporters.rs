// 输出 bar-by-bar 对比报告与表格
// 报告器
// 集成结果打印和保存功能，简化集成测试的输出处理

use super::comparators::ComponentComparison;
use super::data_loaders::*;
use super::test_types::TestConfig;
use super::test_utils::get_data_path;
use ::chan_core as chan_core_public;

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

use chan_core::{
    AnalysisContext, BSPointType, CBi, CEigen, ChanEngine, ChanEngineInternalExt, Direction,
    Element, FxType, KLineCombineDir,
};
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs::File;
use std::io::Write;
use tabled::settings::{Alignment, Modify, Style, object::Columns};
use tabled::{Table, Tabled};

// 定义比较结果结构体，避免依赖外部模块
#[derive(Debug, Clone)]
pub struct ComparisonResult {
    #[allow(dead_code)]
    /// 对应 bar 索引
    pub kl_index: usize,
    /// KLC 比较结果
    pub klc_comparison: Option<ComponentComparison>,
    /// 笔比较结果
    pub bi_comparison: Option<ComponentComparison>,
    /// 线段比较结果
    pub seg_comparison: Option<ComponentComparison>,
    /// 中枢比较结果
    pub zs_comparison: Option<ComponentComparison>,
    /// 买卖点比较结果
    pub bsp_comparison: Option<ComponentComparison>,
    /// 线段的线段比较结果
    pub segseg_comparison: Option<ComponentComparison>,
    /// 线段中枢比较结果
    pub segzs_comparison: Option<ComponentComparison>,
    /// 线段买卖点比较结果
    pub segbsp_comparison: Option<ComponentComparison>,
    /// 指标比较结果
    pub metric_comparison: Option<ComponentComparison>,
}

// 定义表格数据结构
#[derive(Tabled)]
struct ComparisonRow {
    #[tabled(rename = "📊 比对项")]
    metric: String,
    #[tabled(rename = "🐍 Python")]
    python: String,
    #[tabled(rename = "🦀 Rust")]
    rust: String,
    #[tabled(rename = "📈 状态")]
    status: String,
}

#[derive(Tabled)]
#[allow(dead_code)]
struct BspDetailRow {
    #[tabled(rename = "🏷️ 类型")]
    bsp_type: String,
    #[tabled(rename = "🐍 Python (总/买/卖)")]
    python: String,
    #[tabled(rename = "🦀 Rust (总/买/卖)")]
    rust: String,
    #[tabled(rename = "📊 匹配状态")]
    match_status: String,
}

/// 统一买卖点类型标签格式
fn normalize_bsp_label(raw: &str) -> String {
    match raw.to_lowercase().as_str() {
        "1" | "t1" => "T1".to_string(),
        "1p" | "t1p" => "T1P".to_string(),
        "2" | "t2" => "T2".to_string(),
        "2s" | "t2s" => "T2S".to_string(),
        "3a" | "t3a" => "T3A".to_string(),
        "3b" | "t3b" => "T3B".to_string(),
        other => other.to_uppercase(),
    }
}

// ======== 对比表格显示 ========

/// 打印Python和Rust结果的对比表格
#[allow(dead_code)]
pub fn print_comparison_table(
    comparison_results: &[ComparisonResult],
) -> Result<(), Box<dyn std::error::Error>> {
    println!("=== 最终数据比对结果报告 ===");

    if comparison_results.is_empty() {
        println!("没有收集到比较结果数据");
        return Ok(());
    }

    // 获取最后一个K线的比较结果作为最终统计
    let final_result = comparison_results.last().unwrap();

    let mut rows = Vec::new();
    let mut summary_stats: HashMap<String, usize> = HashMap::new();

    // 处理各种组件类型的比较结果
    if let Some(ref klc_result) = final_result.klc_comparison {
        let status = if klc_result.matches {
            "✅ 匹配"
        } else {
            "❌ 不匹配"
        };

        rows.push(ComparisonRow {
            metric: "K线合并".to_string(),
            python: format!("{}", klc_result.expected_count),
            rust: format!("{}", klc_result.actual_count),
            status: status.to_string(),
        });

        *summary_stats.entry("klc_total".to_string()).or_insert(0) += 1;
        if klc_result.matches {
            *summary_stats.entry("klc_match".to_string()).or_insert(0) += 1;
        }
    }

    if let Some(ref bi_result) = final_result.bi_comparison {
        let status = if bi_result.matches {
            "✅ 匹配"
        } else {
            "❌ 不匹配"
        };

        rows.push(ComparisonRow {
            metric: "笔".to_string(),
            python: format!("{}", bi_result.expected_count),
            rust: format!("{}", bi_result.actual_count),
            status: status.to_string(),
        });

        *summary_stats.entry("bi_total".to_string()).or_insert(0) += 1;
        if bi_result.matches {
            *summary_stats.entry("bi_match".to_string()).or_insert(0) += 1;
        }
    }

    if let Some(ref seg_result) = final_result.seg_comparison {
        let status = if seg_result.matches {
            "✅ 匹配"
        } else {
            "❌ 不匹配"
        };

        rows.push(ComparisonRow {
            metric: "线段".to_string(),
            python: format!("{}", seg_result.expected_count),
            rust: format!("{}", seg_result.actual_count),
            status: status.to_string(),
        });

        *summary_stats.entry("seg_total".to_string()).or_insert(0) += 1;
        if seg_result.matches {
            *summary_stats.entry("seg_match".to_string()).or_insert(0) += 1;
        }
    }

    if let Some(ref segseg_result) = final_result.segseg_comparison {
        let status = if segseg_result.matches {
            "✅ 匹配"
        } else {
            "❌ 不匹配"
        };

        rows.push(ComparisonRow {
            metric: "线段线段".to_string(),
            python: format!("{}", segseg_result.expected_count),
            rust: format!("{}", segseg_result.actual_count),
            status: status.to_string(),
        });

        *summary_stats.entry("segseg_total".to_string()).or_insert(0) += 1;
        if segseg_result.matches {
            *summary_stats.entry("segseg_match".to_string()).or_insert(0) += 1;
        }
    }

    if let Some(ref zs_result) = final_result.zs_comparison {
        let status = if zs_result.matches {
            "✅ 匹配"
        } else {
            "❌ 不匹配"
        };

        rows.push(ComparisonRow {
            metric: "中枢".to_string(),
            python: format!("{}", zs_result.expected_count),
            rust: format!("{}", zs_result.actual_count),
            status: status.to_string(),
        });

        *summary_stats.entry("zs_total".to_string()).or_insert(0) += 1;
        if zs_result.matches {
            *summary_stats.entry("zs_match".to_string()).or_insert(0) += 1;
        }
    }

    if let Some(ref bsp_result) = final_result.bsp_comparison {
        let status = if bsp_result.matches {
            "✅ 匹配"
        } else {
            "❌ 不匹配"
        };

        rows.push(ComparisonRow {
            metric: "买卖点".to_string(),
            python: format!("{}", bsp_result.expected_count),
            rust: format!("{}", bsp_result.actual_count),
            status: status.to_string(),
        });

        *summary_stats.entry("bsp_total".to_string()).or_insert(0) += 1;
        if bsp_result.matches {
            *summary_stats.entry("bsp_match".to_string()).or_insert(0) += 1;
        }
    }

    if let Some(ref segzs_result) = final_result.segzs_comparison {
        let status = if segzs_result.matches {
            "✅ 匹配"
        } else {
            "❌ 不匹配"
        };

        rows.push(ComparisonRow {
            metric: "线段中枢".to_string(),
            python: format!("{}", segzs_result.expected_count),
            rust: format!("{}", segzs_result.actual_count),
            status: status.to_string(),
        });

        *summary_stats.entry("segzs_total".to_string()).or_insert(0) += 1;
        if segzs_result.matches {
            *summary_stats.entry("segzs_match".to_string()).or_insert(0) += 1;
        }
    }

    if let Some(ref segbsp_result) = final_result.segbsp_comparison {
        let status = if segbsp_result.matches {
            "✅ 匹配"
        } else {
            "❌ 不匹配"
        };

        rows.push(ComparisonRow {
            metric: "线段买卖点".to_string(),
            python: format!("{}", segbsp_result.expected_count),
            rust: format!("{}", segbsp_result.actual_count),
            status: status.to_string(),
        });

        *summary_stats.entry("segbsp_total".to_string()).or_insert(0) += 1;
        if segbsp_result.matches {
            *summary_stats.entry("segbsp_match".to_string()).or_insert(0) += 1;
        }
    }

    if let Some(ref metric_result) = final_result.metric_comparison {
        let status = if metric_result.matches {
            "✅ 匹配"
        } else {
            "❌ 不匹配"
        };
        rows.push(ComparisonRow {
            metric: "指标".to_string(),
            python: format!("{}", metric_result.expected_count),
            rust: format!("{}", metric_result.actual_count),
            status: status.to_string(),
        });
        *summary_stats.entry("metric_total".to_string()).or_insert(0) += 1;
        if metric_result.matches {
            *summary_stats.entry("metric_match".to_string()).or_insert(0) += 1;
        }
    }

    // 生成表格 - 使用圆角样式
    if !rows.is_empty() {
        let mut table = Table::new(rows);
        table.with(Style::rounded());
        table.with(Modify::new(Columns::single(0)).with(Alignment::left()));
        table.with(Modify::new(Columns::single(1)).with(Alignment::right()));
        table.with(Modify::new(Columns::single(2)).with(Alignment::right()));
        table.with(Modify::new(Columns::single(3)).with(Alignment::center()));

        println!("详细对比结果:");
        println!("{}", table);
    } else {
        println!("没有生成比较结果表格");
    }

    Ok(())
}

/// 打印买卖点详细对比表格
#[allow(dead_code)]
pub fn print_bsp_details_table(analyzer: &ChanEngine) -> Result<bool, Box<dyn std::error::Error>> {
    // 加载Python买卖点数据
    let python_bsp_data = match load_final_bsp_data() {
        Ok(data) => data,
        Err(_) => {
            tracing::error!("无法加载Python买卖点数据");
            return Ok(true);
        }
    };

    // 统计Python买卖点
    let mut python_stats = std::collections::HashMap::new();
    let mut python_multi_type_count = 0;
    let mut python_multi_type_combinations: std::collections::HashMap<String, i32> =
        std::collections::HashMap::new();

    for bsp in &python_bsp_data {
        if !bsp.bsp_types.is_empty() {
            if bsp.bsp_types.len() > 1 {
                python_multi_type_count += 1;
                let mut sorted_types = bsp.bsp_types.clone();
                sorted_types.sort();
                let combination_key = format!("[{}]", sorted_types.join(", "));
                *python_multi_type_combinations
                    .entry(combination_key)
                    .or_insert(0) += 1;
            }

            for type_label in &bsp.bsp_types {
                let entry = python_stats.entry(type_label.clone()).or_insert((0, 0, 0));
                entry.0 += 1;
                if bsp.is_buy {
                    entry.1 += 1;
                } else {
                    entry.2 += 1;
                }
            }
        }
    }

    // 统计Rust买卖点
    let rust_infos = analyzer.bi_bsp_infos();
    let mut rust_stats = std::collections::HashMap::new();
    let mut rust_multi_type_combinations: std::collections::HashMap<String, i32> =
        std::collections::HashMap::new();

    for info in &rust_infos {
        let is_buy = info.is_buy;
        let mut type_labels: Vec<String> = info
            .types
            .iter()
            .map(|t| normalize_bsp_label(t.value()))
            .collect();

        if type_labels.is_empty() {
            continue;
        }

        if type_labels.len() > 1 {
            type_labels.sort();
            let combination_key = format!("[{}]", type_labels.join(", "));
            *rust_multi_type_combinations
                .entry(combination_key)
                .or_insert(0) += 1;
        }

        for type_label in type_labels {
            let entry = rust_stats.entry(type_label).or_insert((0, 0, 0));
            entry.0 += 1;
            if is_buy {
                entry.1 += 1;
            } else {
                entry.2 += 1;
            }
        }
    }

    // 创建表格数据
    let mut rows = Vec::new();
    let mut all_match = true;

    // 按类型顺序显示
    let types = vec!["T1", "T1P", "T2", "T2S", "T3A", "T3B"];

    for bsp_type in types {
        let python_stat = python_stats.get(bsp_type).unwrap_or(&(0, 0, 0));
        let rust_stat = rust_stats.get(bsp_type).unwrap_or(&(0, 0, 0));

        let python_display = format!("{} ({}/{})", python_stat.0, python_stat.1, python_stat.2);
        let rust_display = format!("{} ({}/{})", rust_stat.0, rust_stat.1, rust_stat.2);

        // 判断匹配状态
        let match_status = if python_stat == rust_stat {
            "✅ 匹配".to_string()
        } else if python_stat.0 == 0 && rust_stat.0 == 0 {
            "➖ 无数据".to_string()
        } else {
            let diff = if python_stat.0 != rust_stat.0 {
                format!(
                    "总数差异: {}",
                    (python_stat.0 as i32 - rust_stat.0 as i32).abs()
                )
            } else if python_stat.1 != rust_stat.1 {
                format!(
                    "买点差异: {}",
                    (python_stat.1 as i32 - rust_stat.1 as i32).abs()
                )
            } else {
                let msg = format!(
                    "卖点差异: {}",
                    (python_stat.2 as i32 - rust_stat.2 as i32).abs()
                );
                msg
            };
            all_match = false;
            format!("⚠️  {}", diff)
        };

        rows.push(BspDetailRow {
            bsp_type: bsp_type.to_string(),
            python: python_display,
            rust: rust_display,
            match_status,
        });
    }

    // 计算总计
    let python_total_count: usize = python_stats.values().map(|stat| stat.0).sum();
    let python_buy_count: usize = python_stats.values().map(|stat| stat.1).sum();
    let python_sell_count: usize = python_stats.values().map(|stat| stat.2).sum();

    let rust_total_count: usize = rust_stats.values().map(|stat| stat.0).sum();
    let rust_buy_count: usize = rust_stats.values().map(|stat| stat.1).sum();
    let rust_sell_count: usize = rust_stats.values().map(|stat| stat.2).sum();

    // 添加总计行
    let python_total_display = format!(
        "{} ({}/{})",
        python_total_count, python_buy_count, python_sell_count
    );
    let rust_total_display = format!(
        "{} ({}/{})",
        rust_total_count, rust_buy_count, rust_sell_count
    );

    let total_match_status = if python_total_count == rust_total_count
        && python_buy_count == rust_buy_count
        && python_sell_count == rust_sell_count
    {
        "✅ 匹配".to_string()
    } else {
        all_match = false;
        let total_diff = (python_total_count as i32 - rust_total_count as i32).abs();
        let buy_diff = (python_buy_count as i32 - rust_buy_count as i32).abs();
        let sell_diff = (python_sell_count as i32 - rust_sell_count as i32).abs();
        format!(
            "⚠️  总差异: {} (买:{}, 卖:{})",
            total_diff, buy_diff, sell_diff
        )
    };

    rows.push(BspDetailRow {
        bsp_type: "总计".to_string(),
        python: python_total_display,
        rust: rust_total_display,
        match_status: total_match_status,
    });

    // 多类型买卖点统计
    let multi_type_count = rust_infos
        .iter()
        .filter(|info| info.types.len() > 1)
        .count();

    let multi_match_status = if python_multi_type_count == multi_type_count {
        "✅ 匹配".to_string()
    } else {
        let diff = (python_multi_type_count as i32 - multi_type_count as i32).abs();
        all_match = false;
        format!("⚠️  差异: {}", diff)
    };

    rows.push(BspDetailRow {
        bsp_type: "多类型点".to_string(),
        python: format!("{:>12}", python_multi_type_count),
        rust: format!("{:>12}", multi_type_count),
        match_status: multi_match_status,
    });

    // 显示多类型买卖点组合详情
    if !python_multi_type_combinations.is_empty() || !rust_multi_type_combinations.is_empty() {
        let mut all_combinations = std::collections::HashSet::new();
        all_combinations.extend(python_multi_type_combinations.keys().cloned());
        all_combinations.extend(rust_multi_type_combinations.keys().cloned());

        let mut sorted_combinations: Vec<String> = all_combinations.into_iter().collect();
        sorted_combinations.sort_by(|a, b| {
            let a_priority = if a.contains("T2") && a.contains("T3B") && !a.contains("T2S") {
                1
            } else if a.contains("T2S") && a.contains("T3B") {
                2
            } else {
                3
            };
            let b_priority = if b.contains("T2") && b.contains("T3B") && !b.contains("T2S") {
                1
            } else if b.contains("T2S") && b.contains("T3B") {
                2
            } else {
                3
            };

            a_priority.cmp(&b_priority).then_with(|| a.cmp(b))
        });

        if !sorted_combinations.is_empty() {
            rows.push(BspDetailRow {
                bsp_type: "组合详情".to_string(),
                python: "".to_string(),
                rust: "".to_string(),
                match_status: "".to_string(),
            });
        }

        for combination in sorted_combinations {
            let python_count = python_multi_type_combinations
                .get(&combination)
                .unwrap_or(&0);
            let rust_count = rust_multi_type_combinations.get(&combination).unwrap_or(&0);

            let display_combo = if combination.len() > 15 {
                format!("{}...", &combination[..12])
            } else {
                combination.clone()
            };

            let combo_match_status = if python_count == rust_count {
                "✅ 匹配".to_string()
            } else {
                let diff = (*python_count - *rust_count).abs();
                all_match = false;
                format!("⚠️  {}", diff)
            };

            rows.push(BspDetailRow {
                bsp_type: format!("  {}", display_combo),
                python: format!("{:>12}", python_count),
                rust: format!("{:>12}", rust_count),
                match_status: combo_match_status,
            });
        }
    }

    // 创建并显示表格
    let mut table = Table::new(rows);
    table.with(Style::rounded());
    table.with(Modify::new(Columns::single(0)).with(Alignment::left()));
    table.with(Modify::new(Columns::single(1)).with(Alignment::right()));
    table.with(Modify::new(Columns::single(2)).with(Alignment::right()));
    table.with(Modify::new(Columns::single(3)).with(Alignment::center()));

    println!("{}", table);

    Ok(all_match)
}

/// 打印线段买卖点详细对比表格
#[allow(dead_code)]
pub fn print_segbsp_details_table(
    analyzer: &ChanEngine,
) -> Result<bool, Box<dyn std::error::Error>> {
    // 加载Python线段买卖点数据
    let python_segbsp_data = match load_final_segbsp_data() {
        Ok(data) => data,
        Err(_) => {
            tracing::error!("无法加载Python线段买卖点数据");
            return Ok(true);
        }
    };

    // 统计Python线段买卖点
    let mut python_stats = std::collections::HashMap::new();
    let mut python_multi_type_count = 0;
    let mut python_multi_type_combinations: std::collections::HashMap<String, i32> =
        std::collections::HashMap::new();

    for bsp in &python_segbsp_data {
        if !bsp.bsp_types.is_empty() {
            if bsp.bsp_types.len() > 1 {
                python_multi_type_count += 1;
                let mut sorted_types = bsp.bsp_types.clone();
                sorted_types.sort();
                let combination_key = format!("[{}]", sorted_types.join(", "));
                *python_multi_type_combinations
                    .entry(combination_key)
                    .or_insert(0) += 1;
            }

            for type_label in &bsp.bsp_types {
                let entry = python_stats.entry(type_label.clone()).or_insert((0, 0, 0));
                entry.0 += 1;
                if bsp.is_buy {
                    entry.1 += 1;
                } else {
                    entry.2 += 1;
                }
            }
        }
    }

    // 统计Rust线段买卖点
    let rust_infos = analyzer.seg_bsp_infos();
    let mut rust_stats = std::collections::HashMap::new();
    let mut rust_multi_type_combinations: std::collections::HashMap<String, i32> =
        std::collections::HashMap::new();

    for info in &rust_infos {
        let is_buy = info.is_buy;
        let mut type_labels: Vec<String> = info
            .types
            .iter()
            .map(|t| normalize_bsp_label(t.value()))
            .collect();

        if type_labels.is_empty() {
            continue;
        }

        if type_labels.len() > 1 {
            type_labels.sort();
            let combination_key = format!("[{}]", type_labels.join(", "));
            *rust_multi_type_combinations
                .entry(combination_key)
                .or_insert(0) += 1;
        }

        for type_label in type_labels {
            let entry = rust_stats.entry(type_label).or_insert((0, 0, 0));
            entry.0 += 1;
            if is_buy {
                entry.1 += 1;
            } else {
                entry.2 += 1;
            }
        }
    }

    // 创建表格数据
    let mut rows = Vec::new();
    let mut all_match = true;

    // 按类型顺序显示
    let types = vec!["T1", "T1P", "T2", "T2S", "T3A", "T3B"];

    for bsp_type in types {
        let python_stat = python_stats.get(bsp_type).unwrap_or(&(0, 0, 0));
        let rust_stat = rust_stats.get(bsp_type).unwrap_or(&(0, 0, 0));

        let python_display = format!("{} ({}/{})", python_stat.0, python_stat.1, python_stat.2);
        let rust_display = format!("{} ({}/{})", rust_stat.0, rust_stat.1, rust_stat.2);

        // 判断匹配状态
        let match_status = if python_stat == rust_stat {
            "✅ 匹配".to_string()
        } else if python_stat.0 == 0 && rust_stat.0 == 0 {
            "➖ 无数据".to_string()
        } else {
            let diff = if python_stat.0 != rust_stat.0 {
                format!(
                    "总数差异: {}",
                    (python_stat.0 as i32 - rust_stat.0 as i32).abs()
                )
            } else if python_stat.1 != rust_stat.1 {
                format!(
                    "买点差异: {}",
                    (python_stat.1 as i32 - rust_stat.1 as i32).abs()
                )
            } else {
                let msg = format!(
                    "卖点差异: {}",
                    (python_stat.2 as i32 - rust_stat.2 as i32).abs()
                );
                msg
            };
            all_match = false;
            format!("⚠️  {}", diff)
        };

        rows.push(BspDetailRow {
            bsp_type: bsp_type.to_string(),
            python: python_display,
            rust: rust_display,
            match_status,
        });
    }

    // 计算总计
    let python_total_count: usize = python_stats.values().map(|stat| stat.0).sum();
    let python_buy_count: usize = python_stats.values().map(|stat| stat.1).sum();
    let python_sell_count: usize = python_stats.values().map(|stat| stat.2).sum();

    let rust_total_count: usize = rust_stats.values().map(|stat| stat.0).sum();
    let rust_buy_count: usize = rust_stats.values().map(|stat| stat.1).sum();
    let rust_sell_count: usize = rust_stats.values().map(|stat| stat.2).sum();

    // 添加总计行
    let python_total_display = format!(
        "{} ({}/{})",
        python_total_count, python_buy_count, python_sell_count
    );
    let rust_total_display = format!(
        "{} ({}/{})",
        rust_total_count, rust_buy_count, rust_sell_count
    );

    let total_match_status = if python_total_count == rust_total_count
        && python_buy_count == rust_buy_count
        && python_sell_count == rust_sell_count
    {
        "✅ 匹配".to_string()
    } else {
        all_match = false;
        let total_diff = (python_total_count as i32 - rust_total_count as i32).abs();
        let buy_diff = (python_buy_count as i32 - rust_buy_count as i32).abs();
        let sell_diff = (python_sell_count as i32 - rust_sell_count as i32).abs();
        format!(
            "⚠️  总差异: {} (买:{}, 卖:{})",
            total_diff, buy_diff, sell_diff
        )
    };

    rows.push(BspDetailRow {
        bsp_type: "总计".to_string(),
        python: python_total_display,
        rust: rust_total_display,
        match_status: total_match_status,
    });

    // 多类型买卖点统计
    let multi_type_count = rust_infos
        .iter()
        .filter(|info| info.types.len() > 1)
        .count();

    let multi_match_status = if python_multi_type_count == multi_type_count {
        "✅ 匹配".to_string()
    } else {
        let diff = (python_multi_type_count as i32 - multi_type_count as i32).abs();
        all_match = false;
        format!("⚠️  差异: {}", diff)
    };

    rows.push(BspDetailRow {
        bsp_type: "多类型点".to_string(),
        python: format!("{:>12}", python_multi_type_count),
        rust: format!("{:>12}", multi_type_count),
        match_status: multi_match_status,
    });

    // 显示多类型买卖点组合详情
    if !python_multi_type_combinations.is_empty() || !rust_multi_type_combinations.is_empty() {
        let mut all_combinations = std::collections::HashSet::new();
        all_combinations.extend(python_multi_type_combinations.keys().cloned());
        all_combinations.extend(rust_multi_type_combinations.keys().cloned());

        let mut sorted_combinations: Vec<String> = all_combinations.into_iter().collect();
        sorted_combinations.sort_by(|a, b| {
            let a_priority = if a.contains("T2") && a.contains("T3B") && !a.contains("T2S") {
                1
            } else if a.contains("T2S") && a.contains("T3B") {
                2
            } else {
                3
            };
            let b_priority = if b.contains("T2") && b.contains("T3B") && !b.contains("T2S") {
                1
            } else if b.contains("T2S") && b.contains("T3B") {
                2
            } else {
                3
            };

            a_priority.cmp(&b_priority).then_with(|| a.cmp(b))
        });

        if !sorted_combinations.is_empty() {
            rows.push(BspDetailRow {
                bsp_type: "组合详情".to_string(),
                python: "".to_string(),
                rust: "".to_string(),
                match_status: "".to_string(),
            });
        }

        for combination in sorted_combinations {
            let python_count = python_multi_type_combinations
                .get(&combination)
                .unwrap_or(&0);
            let rust_count = rust_multi_type_combinations.get(&combination).unwrap_or(&0);

            let display_combo = if combination.len() > 15 {
                format!("{}...", &combination[..12])
            } else {
                combination.clone()
            };

            let combo_match_status = if python_count == rust_count {
                "✅ 匹配".to_string()
            } else {
                let diff = (*python_count - *rust_count).abs();
                all_match = false;
                format!("⚠️  {}", diff)
            };

            rows.push(BspDetailRow {
                bsp_type: format!("  {}", display_combo),
                python: format!("{:>12}", python_count),
                rust: format!("{:>12}", rust_count),
                match_status: combo_match_status,
            });
        }
    }

    // 创建并显示表格
    let mut table = Table::new(rows);
    table.with(Style::rounded());
    table.with(Modify::new(Columns::single(0)).with(Alignment::left()));
    table.with(Modify::new(Columns::single(1)).with(Alignment::right()));
    table.with(Modify::new(Columns::single(2)).with(Alignment::right()));
    table.with(Modify::new(Columns::single(3)).with(Alignment::center()));

    println!("{}", table);

    Ok(all_match)
}

// ======== 统计信息打印 ========

/// 打印最终统计信息
#[allow(dead_code)]
pub fn print_final_stats(analyzer: &ChanEngine, test_config: &TestConfig) {
    let ctx = analyzer.context();

    // 统计信息统一使用"Rust分析结果统计"前缀
    tracing::info!("Rust分析结果统计:");

    if test_config.compare_bi {
        tracing::info!("笔数量: {}", ctx.bis.len());
    }

    if test_config.compare_seg {
        tracing::info!("线段数量: {}", ctx.segs.len());
    }

    if test_config.compare_zs {
        tracing::info!("中枢数量: {}", ctx.bzs.len());
    }

    if test_config.compare_bsp {
        tracing::info!("买卖点数量: {}", analyzer.bi_bsp_count());
    }

    if test_config.compare_segseg {
        tracing::info!("线段的线段数量: {}", ctx.segs_seg.len());
    }

    if test_config.compare_segzs {
        tracing::info!("线段中枢数量: {}", ctx.szs.len());
    }

    if test_config.compare_segbsp {
        tracing::info!("线段买卖点数量: {}", analyzer.seg_bsp_count());
    }

    if test_config.compare_bsp {
        // 获取Rust的买卖点总数
        let rust_bsp_count = analyzer.bi_bsp_count();

        // 设置环境变量，供最终数据统计使用
        unsafe {
            env::set_var("RUST_BSP_COUNT", rust_bsp_count.to_string());
        }

        //println!("买卖点数量: {}", rust_bsp_count);

        // 添加Rust买卖点详细统计
        tracing::info!("买卖点详细统计:");

        // 记录总买卖点数量和多类型买卖点数量
        let mut total_buy = 0;
        let mut total_sell = 0;
        let mut multi_type_points = HashSet::new();
        let mut multi_type_combinations = std::collections::HashMap::new();
        let mut type_stats = HashMap::new();

        let rust_infos = analyzer.bi_bsp_infos();
        for info in &rust_infos {
            if info.types.len() > 1 {
                multi_type_points.insert(info.element);
                let mut sorted_types: Vec<String> =
                    info.types.iter().map(|t| format!("{:?}", t)).collect();
                sorted_types.sort();
                let combination_key = format!("[{}]", sorted_types.join(", "));
                *multi_type_combinations.entry(combination_key).or_insert(0) += 1;
            }

            for bs_type in info.types.iter() {
                let entry = type_stats.entry(bs_type).or_insert((0, 0));
                if info.is_buy {
                    entry.0 += 1;
                    total_buy += 1;
                } else {
                    entry.1 += 1;
                    total_sell += 1;
                }
            }
        }

        for bs_type in BSPointType::VARIANTS {
            let (buy_count, sell_count) = type_stats.get(&bs_type).copied().unwrap_or((0, 0));
            if buy_count + sell_count == 0 {
                continue;
            }
            tracing::info!(
                "  {:?}: 总数={}, 买={}, 卖={}",
                bs_type,
                buy_count + sell_count,
                buy_count,
                sell_count
            );
        }

        // 【新增】显示多类型买卖点组合
        if !multi_type_combinations.is_empty() {
            tracing::info!("  多类型买卖点组合:");

            // 对组合进行排序，优先显示特定组合
            let mut combo_pairs: Vec<(&String, &usize)> = multi_type_combinations.iter().collect();
            combo_pairs.sort_by(|a, b| {
                let a_str = a.0.as_str();
                let b_str = b.0.as_str();

                // 优先检查是否包含特定组合，按照用户要求的格式
                let a_priority = if a_str.contains("T2") && a_str.contains("T3B") {
                    1
                } else if a_str.contains("T2S") && a_str.contains("T3B") {
                    2
                } else {
                    3
                };
                let b_priority = if b_str.contains("T2") && b_str.contains("T3B") {
                    1
                } else if b_str.contains("T2S") && b_str.contains("T3B") {
                    2
                } else {
                    3
                };

                a_priority.cmp(&b_priority)
            });

            // 按照用户要求的格式显示：[T2, T3B]: 3807
            for (combination, count) in combo_pairs {
                tracing::info!("    {}: {}", combination, count);
            }

            let total_multi_count: usize = multi_type_combinations.values().sum();
            tracing::info!("  多类型买卖点组合总数: {}", total_multi_count);
        }

        // 添加多类型买卖点统计
        tracing::info!("  多类型买卖点: {}", multi_type_points.len());

        // 添加总买卖点统计（去重后的实际买卖点数量）
        let actual_total = rust_infos.len();
        tracing::info!(
            "  总计: 买点={}, 卖点={}, 总数={}",
            total_buy,
            total_sell,
            actual_total
        );
    }

    if test_config.compare_segbsp {
        // 获取Rust的买卖点总数
        let rust_bsp_count = analyzer.seg_bsp_count();

        // 设置环境变量，供最终数据统计使用
        unsafe {
            env::set_var("RUST_BSP_COUNT", rust_bsp_count.to_string());
        }

        tracing::info!("线段买卖点数量: {}", rust_bsp_count);

        // 添加Rust买卖点详细统计
        tracing::info!("线段买卖点详细统计:");

        // 记录总买卖点数量和多类型买卖点数量
        let mut total_buy = 0;
        let mut total_sell = 0;
        let mut multi_type_points = HashSet::new();
        let mut multi_type_combinations = std::collections::HashMap::new();
        let mut type_stats = HashMap::new();

        let seg_infos = analyzer.seg_bsp_infos();
        for info in &seg_infos {
            if info.types.len() > 1 {
                multi_type_points.insert(info.element);
                let mut sorted_types: Vec<String> =
                    info.types.iter().map(|t| format!("{:?}", t)).collect();
                sorted_types.sort();
                let combination_key = format!("[{}]", sorted_types.join(", "));
                *multi_type_combinations.entry(combination_key).or_insert(0) += 1;
            }

            for bs_type in info.types.iter() {
                let entry = type_stats.entry(bs_type).or_insert((0, 0));
                if info.is_buy {
                    entry.0 += 1;
                    total_buy += 1;
                } else {
                    entry.1 += 1;
                    total_sell += 1;
                }
            }
        }

        for bs_type in BSPointType::VARIANTS {
            let (buy_count, sell_count) = type_stats.get(&bs_type).copied().unwrap_or((0, 0));
            if buy_count + sell_count == 0 {
                continue;
            }
            tracing::info!(
                "  {:?}: 总数={}, 买={}, 卖={}",
                bs_type,
                buy_count + sell_count,
                buy_count,
                sell_count
            );
        }

        // 【新增】显示多类型买卖点组合
        if !multi_type_combinations.is_empty() {
            tracing::info!("  多类型买卖点组合:");

            // 对组合进行排序，优先显示特定组合
            let mut combo_pairs: Vec<(&String, &usize)> = multi_type_combinations.iter().collect();
            combo_pairs.sort_by(|a, b| {
                let a_str = a.0.as_str();
                let b_str = b.0.as_str();

                // 优先检查是否包含特定组合，按照用户要求的格式
                let a_priority = if a_str.contains("T2") && a_str.contains("T3B") {
                    1
                } else if a_str.contains("T2S") && a_str.contains("T3B") {
                    2
                } else {
                    3
                };
                let b_priority = if b_str.contains("T2") && b_str.contains("T3B") {
                    1
                } else if b_str.contains("T2S") && b_str.contains("T3B") {
                    2
                } else {
                    3
                };

                a_priority.cmp(&b_priority)
            });

            // 按照用户要求的格式显示：[T2, T3B]: 3807
            for (combination, count) in combo_pairs {
                tracing::info!("    {}: {}", combination, count);
            }

            let total_multi_count: usize = multi_type_combinations.values().sum();
            tracing::info!("  多类型买卖点组合总数: {}", total_multi_count);
        }

        // 添加多类型买卖点统计
        tracing::info!("  多类型买卖点: {}", multi_type_points.len());

        // 添加总买卖点统计（去重后的实际买卖点数量）
        let actual_total = seg_infos.len();
        tracing::info!(
            "  总计: 买点={}, 卖点={}, 总数={}",
            total_buy,
            total_sell,
            actual_total
        );
    }
}

// ======== 保存结果到文件 ========

/// 保存所有结果到CSV文件
#[allow(dead_code)]
pub fn save_results_to_csv(analyzer: &ChanEngine) -> Result<(), Box<dyn std::error::Error>> {
    tracing::info!("保存结果到CSV文件...");

    let ctx = analyzer.context();
    // 保存K线组合到CSV
    save_klc_to_csv(
        ctx,
        get_data_path("test_data/rust_klc_1m.csv").to_str().unwrap(),
    )?;

    // 保存笔到CSV
    save_bi_to_csv(
        ctx,
        get_data_path("test_data/rust_bi_1m.csv").to_str().unwrap(),
    )?;

    // 保存线段到CSV
    save_seg_to_csv(
        ctx,
        get_data_path("test_data/rust_seg_1m.csv").to_str().unwrap(),
    )?;

    // 保存笔中枢到CSV
    save_zs_to_csv(
        ctx,
        get_data_path("test_data/rust_zs_1m.csv").to_str().unwrap(),
    )?;

    // 保存线段中枢到CSV
    save_segzs_to_csv(
        ctx,
        get_data_path("test_data/rust_segzs_1m.csv")
            .to_str()
            .unwrap(),
    )?;

    // 保存笔买卖点到CSV
    save_bsp_to_csv(
        analyzer,
        get_data_path("test_data/rust_bsp_1m.csv").to_str().unwrap(),
    )?;

    // 保存线段买卖点到CSV
    save_segbsp_to_csv(
        analyzer,
        get_data_path("test_data/rust_segbsp_1m.csv")
            .to_str()
            .unwrap(),
    )?;

    tracing::info!("所有结果已保存");
    Ok(())
}

/// 保存线段结果到CSV文件
#[allow(dead_code)]
fn save_seg_to_csv(
    ctx: &AnalysisContext,
    output_path: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    //println!("保存线段结果到 {}", output_path);

    // 创建输出文件
    let mut file = File::create(output_path)?;

    // 写入标题行
    writeln!(
        file,
        "seg_idx,start_bi_idx,end_bi_idx,direction,high,low,is_sure,start_k_idx,end_k_idx,reason,seg_seg_idx,parent_seg_idx,next_idx,zs_lst_count,eigen_dir,eigen_lv,eigen_ele0,eigen_ele1,eigen_ele1_gap,eigen_ele2,eigen_lst,eigen_last_evidence_idx"
    )?;

    // 写入每条线段数据
    for seg in &ctx.segs {
        // 获取高点和低点
        let high = seg.high(ctx);
        let low = seg.low(ctx);

        // 方向转换为UP或DOWN
        let dir_str = match seg.dir {
            Direction::Up => "UP",
            Direction::Down => "DOWN",
        };

        // 获取开始和结束K线索引
        let start_k_idx = if seg.start_element_id < ctx.bis.len() {
            ctx.bis[seg.start_element_id].begin_klc_idx
        } else {
            0
        };

        let end_k_idx = if seg.end_element_id < ctx.bis.len() {
            ctx.bis[seg.end_element_id].end_klc_idx
        } else {
            0
        };

        let opt_to_str = |opt: Option<usize>| opt.map(|v| v.to_string()).unwrap_or_default();

        // 获取线段所属线段索引 (seg_idx)
        let seg_idx_opt = seg.get_seg_idx();
        let parent_seg_idx_opt = seg.parent_seg_idx;
        let next_idx_opt = seg.next_idx();
        let seg_zs_lst_count = seg.zs_lst.len() as i64;

        // eigen_fx 提取
        let (
            eigen_dir,
            eigen_lv,
            eigen_ele0,
            eigen_ele1,
            eigen_ele1_gap,
            eigen_ele2,
            eigen_lst,
            eigen_last_evidence_idx,
        ) = if let Some(ref fx) = seg.eigen_fx {
            let dir = format!("{:?}", fx.dir);
            let lv = fx.lv.to_string();
            let fmt_ele = |opt: &Option<CEigen<CBi>>| {
                opt.as_ref()
                    .map(|e| format!("{}-{}", e.start_index, e.end_index))
                    .unwrap_or_default()
            };
            let ele0 = fmt_ele(&fx.ele[0]);
            let ele1 = fmt_ele(&fx.ele[1]);
            let ele1_gap = fx.ele[1].as_ref().map(|e| e.gap).unwrap_or(false);
            let ele2 = fmt_ele(&fx.ele[2]);
            let lst = fx
                .lst
                .iter()
                .map(|x| x.to_string())
                .collect::<Vec<_>>()
                .join(";");
            let last_ev = fx
                .last_evidence_bi
                .map(|v| v.to_string())
                .unwrap_or_default();
            (dir, lv, ele0, ele1, ele1_gap, ele2, lst, last_ev)
        } else {
            (
                "".into(),
                "".into(),
                "".into(),
                "".into(),
                false,
                "".into(),
                "".into(),
                "".into(),
            )
        };

        // 写入一行数据
        writeln!(
            file,
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            seg.id,
            seg.start_element_id,
            seg.end_element_id,
            dir_str,
            high,
            low,
            seg.is_sure,
            start_k_idx,
            end_k_idx,
            seg.reason,
            opt_to_str(seg_idx_opt),
            opt_to_str(parent_seg_idx_opt),
            opt_to_str(next_idx_opt),
            seg_zs_lst_count,
            eigen_dir,
            eigen_lv,
            eigen_ele0,
            eigen_ele1,
            eigen_ele1_gap,
            eigen_ele2,
            eigen_lst,
            eigen_last_evidence_idx
        )?;
    }

    //println!("成功保存 {} 条线段记录", ctx.segs.len());
    Ok(())
}

/// 保存笔中枢结果到CSV文件
#[allow(dead_code)]
fn save_zs_to_csv(
    ctx: &AnalysisContext,
    output_path: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    //println!("保存笔中枢结果到 {}", output_path);

    // 创建输出文件
    let mut file = File::create(output_path)?;

    // 写入标题行
    writeln!(
        file,
        "zs_idx,zg,zd,gg,dd,direction,is_end,begin_idx,end_idx,bi_count,first_bi_idx,last_bi_idx"
    )?;

    // 写入每个中枢数据
    for (idx, zs) in ctx.bzs.iter().enumerate() {
        // 获取方向
        let dir_str = match zs.dir {
            Direction::Up => "UP",
            Direction::Down => "DOWN",
        };

        // 判断中枢是否结束(通过检查bi_out_id是否存在)
        let is_end = zs.bi_out_id.is_some();

        // 计算包含的笔数量(可选)
        let bi_count = zs.end_element_id.saturating_sub(zs.begin_element_id) + 1;

        // 获取第一个和最后一个笔索引
        let first_bi_idx = zs.begin_element_id;
        let last_bi_idx = zs.end_element_id;

        // 写入一行数据
        writeln!(
            file,
            "{},{},{},{},{},{},{},{},{},{},{},{}",
            idx,
            zs.high,      // 使用high作为zg
            zs.low,       // 使用low作为zd
            zs.peak_high, // 使用peak_high作为gg
            zs.peak_low,  // 使用peak_low作为dd
            dir_str,
            is_end,
            zs.begin_element_id, // 使用begin_element_id作为begin_idx
            zs.end_element_id,   // 使用end_element_id作为end_idx
            bi_count,
            first_bi_idx,
            last_bi_idx
        )?;
    }

    //println!("成功保存 {} 条笔中枢记录", ctx.bzs.len());
    Ok(())
}

/// 保存线段中枢结果到CSV文件
#[allow(dead_code)]
fn save_segzs_to_csv(
    ctx: &AnalysisContext,
    output_path: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    //println!("保存线段中枢结果到 {}", output_path);

    // 创建输出文件
    let mut file = File::create(output_path)?;

    // 写入标题行
    writeln!(
        file,
        "segzs_idx,zg,zd,gg,dd,direction,is_end,begin_idx,end_idx,seg_count,first_seg_idx,last_seg_idx"
    )?;

    // 写入每个线段中枢数据
    for (idx, segzs) in ctx.szs.iter().enumerate() {
        // 获取方向
        let dir_str = match segzs.dir {
            Direction::Up => "UP",
            Direction::Down => "DOWN",
        };

        // 判断中枢是否结束(通过检查bi_out_id是否存在)
        let is_end = segzs.bi_out_id.is_some();

        // 计算包含的线段数量(可选)
        let seg_count = segzs.end_element_id.saturating_sub(segzs.begin_element_id) + 1;

        // 获取第一个和最后一个线段索引
        let first_seg_idx = segzs.begin_element_id;
        let last_seg_idx = segzs.end_element_id;

        // 写入一行数据
        writeln!(
            file,
            "{},{},{},{},{},{},{},{},{},{},{},{}",
            idx,
            segzs.high,      // 使用high作为zg
            segzs.low,       // 使用low作为zd
            segzs.peak_high, // 使用peak_high作为gg
            segzs.peak_low,  // 使用peak_low作为dd
            dir_str,
            is_end,
            segzs.begin_element_id, // 使用begin_element_id作为begin_idx
            segzs.end_element_id,   // 使用end_element_id作为end_idx
            seg_count,
            first_seg_idx,
            last_seg_idx
        )?;
    }

    //println!("成功保存 {} 条线段中枢记录", ctx.szs.len());
    Ok(())
}

/// 保存笔买卖点结果到CSV文件
#[allow(dead_code)]
fn save_bsp_to_csv(
    analyzer: &ChanEngine,
    output_path: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    //println!("保存笔买卖点结果到 {}", output_path);

    // 创建输出文件
    let mut file = File::create(output_path)?;

    // 写入标题行
    writeln!(file, "bi_idx,is_buy,type,relate_bsp1_bi_idx,k_idx")?;

    // 写入每个买卖点数据
    for info in analyzer.bi_bsp_infos() {
        // 买卖点可能有多种类型，对每种类型输出一行
        for bs_type in info.types.iter() {
            // 确定买卖点是买点还是卖点
            let is_buy = info.is_buy;

            // 获取关联的一类买卖点索引（如果存在）
            let relate_bsp1_bi_idx = info
                .relate_bsp1_element
                .map(|idx| idx.to_string())
                .unwrap_or_default();

            // 获取关联的K线索引
            let k_idx = info.klu_idx.to_string();

            // 写入一行数据
            writeln!(
                file,
                "{},{},{},{},{}",
                info.element,
                is_buy,
                bs_type, // 转换为字符串表示
                relate_bsp1_bi_idx,
                k_idx
            )?;
        }
    }

    //let total_count = analyzer.bi_bsp_count();
    //println!("成功保存笔买卖点记录，共计 {} 个买卖点", total_count);
    Ok(())
}

/// 保存线段买卖点结果到CSV文件
#[allow(dead_code)]
fn save_segbsp_to_csv(
    analyzer: &ChanEngine,
    output_path: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    //println!("保存线段买卖点结果到 {}", output_path);

    // 创建输出文件
    let mut file = File::create(output_path)?;

    // 写入标题行
    writeln!(file, "seg_idx,is_buy,type,relate_bsp1_seg_idx")?;

    // 写入每个线段买卖点数据
    for info in analyzer.seg_bsp_infos() {
        // 买卖点可能有多种类型，对每种类型输出一行
        for bs_type in info.types.iter() {
            // 确定买卖点是买点还是卖点
            let is_buy = info.is_buy;

            // 获取关联的一类买卖点索引（如果存在）
            let relate_bsp1_seg_idx = info
                .relate_bsp1_element
                .map(|idx| idx.to_string())
                .unwrap_or_default();

            // 写入一行数据
            writeln!(
                file,
                "{},{},{},{}",
                info.element,
                is_buy,
                bs_type, // 转换为字符串表示
                relate_bsp1_seg_idx
            )?;
        }
    }

    //let total_count = analyzer.seg_bsp_count();
    //println!("成功保存线段买卖点记录，共计 {} 个买卖点", total_count);
    Ok(())
}

/// 保存K线组合结果到CSV文件
#[allow(dead_code)]
fn save_klc_to_csv(
    ctx: &AnalysisContext,
    output_path: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    //println!("保存K线组合结果到 {}", output_path);

    // 创建输出文件
    let mut file = File::create(output_path)?;

    // 写入标题行
    writeln!(
        file,
        "klc_idx,high,low,direction,fx_type,klu_start_idx,klu_end_idx"
    )?;

    // 写入每个KLC数据
    for kl in &ctx.klcs {
        // 获取方向和分型
        let dir_str = match kl.direction {
            KLineCombineDir::Up => "UP",
            KLineCombineDir::Down => "DOWN",
            KLineCombineDir::Combine => "COMBINE",
            KLineCombineDir::Included => "INCLUDED",
        };

        let fx_str = match kl.fx_type {
            FxType::Top => "TOP",
            FxType::Bottom => "BOTTOM",
            FxType::Unknown => "UNKNOWN",
        };

        // 写入一行数据
        writeln!(
            file,
            "{},{},{},{},{},{},{}",
            kl.idx, kl.high, kl.low, dir_str, fx_str, kl.klu_start_idx, kl.klu_end_idx
        )?;
    }

    //println!("成功保存 {} 条K线组合记录", ctx.klcs.len());
    Ok(())
}

/// 保存笔结果到CSV文件
#[allow(dead_code)]
fn save_bi_to_csv(
    ctx: &AnalysisContext,
    output_path: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    //println!("保存笔结果到 {}", output_path);

    // 创建输出文件
    let mut file = File::create(output_path)?;

    // 写入标题行
    writeln!(
        file,
        "bi_idx,start_klc_idx,end_klc_idx,direction,high,low,is_sure,seg_idx,parent_seg_idx"
    )?;

    // 写入每条笔数据
    for bi in &ctx.bis {
        // 获取方向
        let dir_str = match bi.direction {
            Direction::Up => "UP",
            Direction::Down => "DOWN",
        };

        // 高点和低点
        let high = bi.high(ctx);
        let low = bi.low(ctx);

        // 获取笔所属线段索引 (seg_idx)
        let seg_idx = bi.get_seg_idx().unwrap_or(usize::MAX);

        // 获取笔所属线段的父线段索引 (parent_seg_idx)
        let parent_seg_idx = bi.get_parent_seg_idx().unwrap_or(usize::MAX);

        // 写入一行数据
        writeln!(
            file,
            "{},{},{},{},{},{},{},{},{}",
            bi.idx,
            bi.begin_klc_idx,
            bi.end_klc_idx,
            dir_str,
            high,
            low,
            bi.is_sure,
            seg_idx,
            parent_seg_idx
        )?;
    }

    //println!("成功保存 {} 条笔记录", ctx.bis.len());
    Ok(())
}
#[allow(dead_code)]
pub fn print_summary_report(comparison_results: &[ComparisonResult]) {
    tracing::info!("=== 测试执行摘要 ===");

    let total_klines = comparison_results.len();
    tracing::info!("处理K线数量: {}", total_klines);

    // 统计各组件的测试情况
    let mut component_stats: HashMap<String, usize> = HashMap::new();

    for result in comparison_results {
        if result.klc_comparison.is_some() {
            *component_stats.entry("klc_tested".to_string()).or_insert(0) += 1;
            if result.klc_comparison.as_ref().unwrap().matches {
                *component_stats.entry("klc_passed".to_string()).or_insert(0) += 1;
            }
        }

        if result.bi_comparison.is_some() {
            *component_stats.entry("bi_tested".to_string()).or_insert(0) += 1;
            if result.bi_comparison.as_ref().unwrap().matches {
                *component_stats.entry("bi_passed".to_string()).or_insert(0) += 1;
            }
        }

        if result.seg_comparison.is_some() {
            *component_stats.entry("seg_tested".to_string()).or_insert(0) += 1;
            if result.seg_comparison.as_ref().unwrap().matches {
                *component_stats.entry("seg_passed".to_string()).or_insert(0) += 1;
            }
        }

        if result.zs_comparison.is_some() {
            *component_stats.entry("zs_tested".to_string()).or_insert(0) += 1;
            if result.zs_comparison.as_ref().unwrap().matches {
                *component_stats.entry("zs_passed".to_string()).or_insert(0) += 1;
            }
        }

        if result.bsp_comparison.is_some() {
            *component_stats.entry("bsp_tested".to_string()).or_insert(0) += 1;
            if result.bsp_comparison.as_ref().unwrap().matches {
                *component_stats.entry("bsp_passed".to_string()).or_insert(0) += 1;
            }
        }
    }

    // 打印各组件测试结果
    let components = [
        ("klc", "K线组合"),
        ("bi", "笔"),
        ("seg", "线段"),
        ("zs", "中枢"),
        ("bsp", "买卖点"),
    ];

    for (comp_key, comp_name) in components.iter() {
        let tested_key = format!("{}_tested", comp_key);
        let passed_key = format!("{}_passed", comp_key);

        let tested = component_stats.get(&tested_key).unwrap_or(&0);
        let passed = component_stats.get(&passed_key).unwrap_or(&0);

        if *tested > 0 {
            let pass_rate = (*passed as f64 / *tested as f64) * 100.0;
            let status = if pass_rate >= 95.0 {
                "✓"
            } else if pass_rate >= 80.0 {
                "⚠"
            } else {
                "✗"
            };
            tracing::info!(
                "{} {}: {}/{} 通过 ({:.1}%)",
                status,
                comp_name,
                passed,
                tested,
                pass_rate
            );
        } else {
            tracing::info!("- {}: 未测试", comp_name);
        }
    }

    // 计算总体通过率
    let total_tested: usize = component_stats
        .iter()
        .filter(|(k, _)| k.ends_with("_tested"))
        .map(|(_, v)| *v)
        .sum();

    let total_passed: usize = component_stats
        .iter()
        .filter(|(k, _)| k.ends_with("_passed"))
        .map(|(_, v)| *v)
        .sum();

    if total_tested > 0 {
        let overall_rate = (total_passed as f64 / total_tested as f64) * 100.0;
        let status = if overall_rate >= 95.0 {
            "✓ 优秀"
        } else if overall_rate >= 80.0 {
            "⚠ 良好"
        } else {
            "✗ 需要改进"
        };
        tracing::info!("总体结果: {} ({:.1}%)", status, overall_rate);
    }

    tracing::info!("==================");
}
#[allow(dead_code)]
pub fn print_error_analysis(comparison_results: &[ComparisonResult]) {
    tracing::info!("=== 错误分析 ===");

    let mut error_count = 0;
    let mut error_types: HashMap<String, usize> = HashMap::new();

    for (i, result) in comparison_results.iter().enumerate() {
        let mut kl_has_error = false;

        if let Some(ref klc_result) = result.klc_comparison {
            if !klc_result.matches {
                error_count += 1;
                kl_has_error = true;
                *error_types.entry("klc_mismatch".to_string()).or_insert(0) += 1;

                if error_count <= 10 {
                    // 只显示前10个错误的详细信息
                    tracing::error!(
                        "K线 {}: K线组合不匹配 (实际:{}, 期望:{})",
                        i,
                        klc_result.actual_count,
                        klc_result.expected_count
                    );
                }
            }
        }

        if let Some(ref bi_result) = result.bi_comparison {
            if !bi_result.matches {
                if !kl_has_error {
                    error_count += 1;
                    kl_has_error = true;
                }
                *error_types.entry("bi_mismatch".to_string()).or_insert(0) += 1;

                if error_count <= 10 {
                    tracing::error!(
                        "K线 {}: 笔不匹配 (实际:{}, 期望:{})",
                        i,
                        bi_result.actual_count,
                        bi_result.expected_count
                    );
                }
            }
        }

        if let Some(ref seg_result) = result.seg_comparison {
            if !seg_result.matches {
                if !kl_has_error {
                    error_count += 1;
                    kl_has_error = true;
                }
                *error_types.entry("seg_mismatch".to_string()).or_insert(0) += 1;

                if error_count <= 10 {
                    tracing::error!(
                        "K线 {}: 线段不匹配 (实际:{}, 期望:{})",
                        i,
                        seg_result.actual_count,
                        seg_result.expected_count
                    );
                }
            }
        }

        if let Some(ref zs_result) = result.zs_comparison {
            if !zs_result.matches {
                if !kl_has_error {
                    error_count += 1;
                    kl_has_error = true;
                }
                *error_types.entry("zs_mismatch".to_string()).or_insert(0) += 1;

                if error_count <= 10 {
                    tracing::error!(
                        "K线 {}: 中枢不匹配 (实际:{}, 期望:{})",
                        i,
                        zs_result.actual_count,
                        zs_result.expected_count
                    );
                }
            }
        }

        if let Some(ref bsp_result) = result.bsp_comparison {
            if !bsp_result.matches {
                if !kl_has_error {
                    error_count += 1;
                }
                *error_types.entry("bsp_mismatch".to_string()).or_insert(0) += 1;

                if error_count <= 10 {
                    tracing::error!(
                        "K线 {}: 买卖点不匹配 (实际:{}, 期望:{})",
                        i,
                        bsp_result.actual_count,
                        bsp_result.expected_count
                    );
                }
            }
        }
    }

    if error_count > 10 {
        tracing::warn!("... 还有 {} 个错误未显示", error_count - 10);
    }

    // 错误类型统计
    if !error_types.is_empty() {
        tracing::info!("错误类型统计:");
        for (error_type, count) in error_types.iter() {
            let type_name = match error_type.as_str() {
                "klc_mismatch" => "K线组合不匹配",
                "bi_mismatch" => "笔不匹配",
                "seg_mismatch" => "线段不匹配",
                "zs_mismatch" => "中枢不匹配",
                "bsp_mismatch" => "买卖点不匹配",
                _ => error_type,
            };
            tracing::info!("  {}: {} 次", type_name, count);
        }
    } else {
        tracing::info!("✓ 未发现错误");
    }

    tracing::info!("================");
}
