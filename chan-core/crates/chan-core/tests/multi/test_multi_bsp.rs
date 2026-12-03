// 多类型买卖点解析与统计测试
//! 多类型买卖点测试程序
//! 验证多类型买卖点解析和统计功能

use std::collections::HashMap;

// 直接引入共享测试类型，避免外部测试支持 crate 依赖链不稳定。
#[path = "../common/src/bar_by_bar_test/test_types.rs"]
mod test_types;

use test_types::FinalBSPData;

/// 构造多类型买卖点样例数据
fn parse_multi_type_bsp_data() -> Vec<FinalBSPData> {
    // 模拟测试数据
    let test_data = vec![
        ("False", "64", "2,3b", "1252", "62"),
        ("True", "128", "2s,3a", "2504", "126"),
        ("False", "192", "1,1p", "3756", "190"),
        ("True", "256", "t2,t3b", "5008", "254"),
        ("False", "320", "T2S,T3B", "6260", "318"),
        ("True", "400", "1", "8000", "398"), // 单类型测试
    ];

    let mut result = Vec::new();

    for (is_buy_str, bi_idx_str, types_str, k_idx_str, relate_str) in test_data {
        let is_buy = matches!(is_buy_str, "True" | "true" | "1");
        let bi_idx = bi_idx_str.parse::<usize>().unwrap();

        // 解析多类型买卖点（支持逗号分隔的类型，如"2,3b"）
        let bsp_types: Vec<String> = if types_str.contains(',') {
            // 多类型情况：分割并标准化每个类型
            types_str
                .split(',')
                .map(|t| {
                    let trimmed = t.trim();
                    match trimmed.to_lowercase().as_str() {
                        "1" => "T1".to_string(),
                        "1p" => "T1P".to_string(),
                        "2" => "T2".to_string(),
                        "2s" => "T2S".to_string(),
                        "3a" => "T3A".to_string(),
                        "3b" => "T3B".to_string(),
                        _ => trimmed.to_uppercase(), // 默认转为大写
                    }
                })
                .collect()
        } else {
            // 单类型情况：标准化单个类型
            let normalized = match types_str.to_lowercase().as_str() {
                "1" => "T1".to_string(),
                "1p" => "T1P".to_string(),
                "2" => "T2".to_string(),
                "2s" => "T2S".to_string(),
                "3a" => "T3A".to_string(),
                "3b" => "T3B".to_string(),
                _ => types_str.to_uppercase(), // 默认转为大写
            };
            vec![normalized]
        };

        let k_idx = if k_idx_str == "0" {
            None
        } else {
            Some(k_idx_str.parse().unwrap())
        };
        let relate_bsp1_bi_idx = if relate_str == "0" {
            None
        } else {
            Some(relate_str.parse().unwrap())
        };

        let bsp_data = FinalBSPData {
            bi_idx,
            is_buy,
            bsp_types,
            relate_bsp1_bi_idx,
            features: None,
            k_idx,
            is_segbsp: None,
        };

        result.push(bsp_data);
    }

    result
}

/// 汇总并输出多类型买卖点组合统计
fn display_multi_type_combinations(bsp_data: &[FinalBSPData]) {
    let mut multi_type_combinations = HashMap::new();
    let mut total_count = 0;
    let mut multi_count = 0;

    for bsp in bsp_data {
        total_count += 1;

        // 检查是否为多类型买卖点
        if bsp.bsp_types.len() > 1 {
            multi_count += 1;

            // 创建排序后的类型组合键
            let mut sorted_types = bsp.bsp_types.clone();
            sorted_types.sort(); // 确保组合顺序一致
            let combination_key = format!("[{}]", sorted_types.join(", "));
            *multi_type_combinations.entry(combination_key).or_insert(0) += 1;
        }
    }

    tracing::info!("=== 多类型买卖点解析测试 ===");
    tracing::info!("总买卖点数量: {}", total_count);
    tracing::info!("多类型买卖点数量: {}", multi_count);

    if !multi_type_combinations.is_empty() {
        tracing::info!("多类型买卖点组合:");

        // 对组合进行排序，优先显示特定组合
        let mut combo_pairs: Vec<(&String, &i32)> = multi_type_combinations.iter().collect();
        combo_pairs.sort_by(|a, b| {
            let a_str = a.0.as_str();
            let b_str = b.0.as_str();

            // 优先检查是否包含特定组合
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
            tracing::info!("  {}: {}", combination, count);
        }
    }

    // 显示详细信息
    tracing::info!("\n买卖点详细信息:");
    for (i, bsp) in bsp_data.iter().enumerate() {
        let main_type = bsp
            .bsp_types
            .first()
            .cloned()
            .unwrap_or_else(|| "UNKNOWN".to_string());
        tracing::info!(
            "{}. 笔索引:{}, 买/卖:{}, 主类型:{}, 所有类型:{:?}",
            i + 1,
            bsp.bi_idx,
            if bsp.is_buy { "买" } else { "卖" },
            main_type,
            bsp.bsp_types
        );
    }
}

#[test]
fn test_multi_type_bsp_parsing() {
    tracing::info!("开始多类型买卖点解析测试...");

    let bsp_data = parse_multi_type_bsp_data();
    display_multi_type_combinations(&bsp_data);

    // 验证解析结果
    assert_eq!(bsp_data.len(), 6);

    // 验证第一个多类型买卖点 ("2,3b")
    let first_multi = &bsp_data[0];
    assert_eq!(first_multi.bsp_types, vec!["T2", "T3B"]);
    assert!(!first_multi.is_buy);

    // 验证第二个多类型买卖点 ("2s,3a")
    let second_multi = &bsp_data[1];
    assert_eq!(second_multi.bsp_types, vec!["T2S", "T3A"]);
    assert!(second_multi.is_buy);

    // 验证单类型买卖点
    let single_type = &bsp_data[5];
    assert_eq!(single_type.bsp_types, vec!["T1"]);

    tracing::info!("✅ 多类型买卖点解析测试通过!");
}
