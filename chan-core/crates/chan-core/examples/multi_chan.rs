// 示例：构建并运行多通道引擎
use chan_core::common::{BSPointType, ChanError, ErrCode, resolve_runtime_path};
use chan_core::prelude::*;
use chrono::{TimeZone, Utc};
use indicatif::{ProgressBar, ProgressStyle};
use std::{
    collections::HashMap,
    io::BufRead,
    process::exit,
    time::{Duration, Instant},
};

type KlineRow = (i64, f64, f64, f64, f64);

// 获取数据路径
/// 基于仓库路径拼接测试数据文件路径
fn get_data_path(relative_path: &str) -> String {
    let path = resolve_runtime_path(relative_path);
    path.to_string_lossy().into_owned()
}

// 打印配置详情
/// 输出当前配置的关键参数，便于排查运行差异
fn print_config_details(config: &ChanConfig) {
    tracing::info!("\n===== 缠论配置详情 =====");

    // 笔配置
    tracing::info!("【笔配置】");
    tracing::info!("  算法: {:?}", config.bi_config.bi_algo);
    tracing::info!("  严格模式: {}", config.bi_config.is_strict);
    tracing::info!("  分型检查方法: {:?}", config.bi_config.bi_fx_check);
    tracing::info!("  缺口作为K线: {}", config.bi_config.gap_as_kl);
    tracing::info!("  笔终点是否为峰值: {}", config.bi_config.bi_end_is_peak);
    tracing::info!("  允许次级顶底: {}", config.bi_config.bi_allow_sub_peak);

    // 线段配置
    tracing::info!("【线段配置】");
    tracing::info!("  算法: {:?}", config.seg_config.seg_algo);
    tracing::info!("  剩余元素处理: {:?}", config.seg_config.left_seg_method);

    // 中枢配置
    tracing::info!("【中枢配置】");
    tracing::info!("  需要合并: {}", config.zs_config.need_combine);
    tracing::info!("  中枢合并模式: {}", config.zs_config.zs_combine_mode);
    tracing::info!("  单笔中枢: {}", config.zs_config.one_bi_zs);
    tracing::info!("  中枢算法: {}", config.zs_config.zs_algo);

    // 买卖点配置 - 笔级别
    tracing::info!("【买卖点配置 - 笔级别】");
    tracing::info!(
        "  买点目标类型: {:?}",
        config.bs_point_config.b_conf.target_types
    );
    tracing::info!(
        "  卖点目标类型: {:?}",
        config.bs_point_config.s_conf.target_types
    );
    tracing::info!(
        "  一类买点仅限多笔中枢: {}",
        config.bs_point_config.b_conf.bsp1_only_multibi_zs
    );
    tracing::info!(
        "  背离率: {}",
        config.bs_point_config.b_conf.divergence_rate
    );
    tracing::info!("  MACD算法: {:?}", config.bs_point_config.b_conf.macd_algo);
    tracing::info!("  最小ZS长度: {}", config.bs_point_config.b_conf.min_zs_cnt);
    tracing::info!(
        "  最大二类买卖点回调率: {}",
        config.bs_point_config.b_conf.max_bs2_rate
    );

    // 买卖点配置 - 段级别
    tracing::info!("【买卖点配置 - 段级别】");
    tracing::info!(
        "  买点目标类型: {:?}",
        config.seg_bs_point_config.b_conf.target_types
    );
    tracing::info!(
        "  卖点目标类型: {:?}",
        config.seg_bs_point_config.s_conf.target_types
    );
    tracing::info!(
        "  一类买点仅限多笔中枢: {}",
        config.seg_bs_point_config.b_conf.bsp1_only_multibi_zs
    );
    tracing::info!(
        "  背离率: {}",
        config.seg_bs_point_config.b_conf.divergence_rate
    );
    tracing::info!(
        "  MACD算法: {:?}",
        config.seg_bs_point_config.b_conf.macd_algo
    );
    tracing::info!(
        "  最小ZS长度: {}",
        config.seg_bs_point_config.b_conf.min_zs_cnt
    );
    tracing::info!(
        "  最大二类买卖点回调率: {}",
        config.seg_bs_point_config.b_conf.max_bs2_rate
    );

    // 全局配置
    tracing::info!("【全局配置】");
    tracing::info!("  触发步骤: {}", config.global_config.trigger_step);
    tracing::info!("  跳过步骤: {}", config.global_config.skip_step);
    tracing::info!("  K线数据检查: {}", config.global_config.kl_data_check);
    tracing::info!(
        "  最大K线错位计数: {}",
        config.global_config.max_kl_misalign_cnt
    );
    tracing::info!(
        "  最大K线不一致计数: {}",
        config.global_config.max_kl_inconsistent_cnt
    );
    tracing::info!(
        "  自动跳过非法子级别: {}",
        config.global_config.auto_skip_illegal_sub_lv
    );

    // MACD配置
    tracing::info!("【MACD配置】");
    tracing::info!("  快线周期: {}", config.indicators.macd.fast);
    tracing::info!("  慢线周期: {}", config.indicators.macd.slow);
    tracing::info!("  信号线周期: {}", config.indicators.macd.signal);

    tracing::info!("=====================");
}

// 创建默认配置
/// 读取配置文件并打印详情
fn load_config() -> ChanConfig {
    // 尝试从TOML配置文件加载配置
    let config_path = get_data_path("test_data/chan_config.toml");
    tracing::info!("尝试加载配置文件: {:?}", config_path);
    //println!("配置文件存在: {}", Path::new(&config_path).exists());

    let config = if std::path::Path::new(&config_path).exists() {
        match ChanConfig::from_path(&config_path) {
            Ok(cfg) => {
                tracing::info!("配置加载成功");
                cfg
            }
            Err(e) => {
                tracing::error!("配置加载失败: {:?}", e);
                exit(1);
            }
        }
    } else {
        tracing::error!("配置文件不存在: {}", config_path);
        exit(1);
    };

    // 打印完整配置信息
    print_config_details(&config);

    config
}

// 加载CSV格式的K线数据
/// 解析 CSV 数值字段并封装错误
fn parse_f64(value: &str, field: &str) -> Result<f64> {
    value.parse::<f64>().map_err(|e| {
        ChanError::Common(
            ErrCode::SrcDataFormatError,
            format!("字段 {field} 解析失败: {e}"),
        )
    })
}

/// 读取 CSV 文件，生成基础 K 线元组序列
fn load_kline_data(file_path: &str) -> Result<Vec<KlineRow>> {
    // 读取CSV文件
    let file = std::fs::File::open(file_path)?;
    let reader = std::io::BufReader::new(file);
    let mut data = Vec::new();

    // 跳过标题行
    let mut lines = reader.lines();
    let _ = lines.next();

    for line in lines {
        let line = line?;
        let fields: Vec<&str> = line.trim().split(',').collect();
        if fields.len() < 5 {
            continue;
        }

        // 解析日期时间字符串为时间戳（毫秒级）
        let time_str = fields[0];
        let time = chrono::NaiveDateTime::parse_from_str(time_str, "%Y-%m-%d %H:%M:%S")
            .map_err(|e| {
                ChanError::Common(
                    ErrCode::SrcDataFormatError,
                    format!("时间解析失败 {time_str}: {e}"),
                )
            })?
            .and_utc()
            .timestamp_millis();

        let open = parse_f64(fields[1], "open")?;
        let high = parse_f64(fields[2], "high")?;
        let low = parse_f64(fields[3], "low")?;
        let close = parse_f64(fields[4], "close")?;

        data.push((time, open, high, low, close));
    }

    Ok(data)
}

// 打印组件统计信息
fn print_component_stats(view: EngineView<'_>) {
    let engine = view.engine();
    let freq = view.freq();
    let ctx = view.context();
    tracing::info!(
        "\n=====[{}]-缠论组件统计:  =====",
        freq.to_string().to_uppercase()
    );
    tracing::info!("总K线数量: {}", ctx.kline_units_len());
    tracing::info!("合并K线数量: {}", ctx.klcs.len());
    tracing::info!("笔数量: {}", ctx.bis_len());
    tracing::info!("线段数量: {}", ctx.segs.len());
    tracing::info!("中枢数量: {}", ctx.bzs.len());
    tracing::info!("买卖点数量: {}", engine.bi_bsp_count());
    tracing::info!("线段的线段数量: {}", ctx.segs_seg.len());
    tracing::info!("线段中枢数量: {}", ctx.szs.len());
    tracing::info!("线段买卖点数量: {}", engine.seg_bsp_count());
    tracing::info!("========================");

    // 按类型分类统计笔买卖点
    tracing::info!("\n笔买卖点统计:");

    // 从引擎获取分类的买卖点统计
    let sorted_bsps = engine.get_bsp_list();

    // 使用本地HashMap记录类型统计
    let mut type_stats: HashMap<BSPointType, (usize, usize)> = HashMap::new();
    let mut multi_type_points = HashMap::new();

    // 先计算实际的买卖点总数（每个买卖点只计算一次）
    let mut actual_buy_count = 0;
    let mut actual_sell_count = 0;

    // 遍历所有买卖点统计实际总数
    for bsp in &sorted_bsps {
        if bsp.is_buy {
            actual_buy_count += 1;
        } else {
            actual_sell_count += 1;
        }
    }

    // 再次遍历所有买卖点，统计各类型数量
    for bsp in &sorted_bsps {
        let is_buy = bsp.is_buy;
        let types = bsp.types.clone();

        // 记录多类型买卖点
        if types.len() > 1 {
            let type_key = format!("{:?}", types);
            *multi_type_points.entry(type_key).or_insert(0_usize) += 1;
        }

        // 更新单类型统计
        for bs_type in &types {
            let entry = type_stats.entry(*bs_type).or_insert((0, 0));
            if is_buy {
                entry.0 += 1;
            } else {
                entry.1 += 1;
            }
        }
    }

    // 定义顺序类型数组，按照T1, T1P, T2, T2S, T3A, T3B的顺序
    let ordered_types = [
        BSPointType::T1,
        BSPointType::T1P,
        BSPointType::T2,
        BSPointType::T2S,
        BSPointType::T3A,
        BSPointType::T3B,
    ];

    // 按照指定顺序打印每种类型的统计
    for bs_type in &ordered_types {
        if let Some((buy_count, sell_count)) = type_stats.get(bs_type) {
            tracing::info!(
                "  {:?}: 总数={}, 买={}, 卖={}",
                bs_type,
                buy_count + sell_count,
                buy_count,
                sell_count
            );
        }
    }

    // 添加多类型买卖点统计
    if !multi_type_points.is_empty() {
        tracing::info!("  多类型买卖点组合:");

        // 对多类型组合进行排序，按照类型优先级
        let mut combo_pairs: Vec<(&String, &usize)> = multi_type_points.iter().collect();
        combo_pairs.sort_by(|a, b| {
            // 尝试按照指定顺序排序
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

        // 打印排序后的组合
        for (types, count) in combo_pairs {
            tracing::info!("    {}: {}", types, count);
        }

        tracing::info!(
            "  多类型买卖点总数: {}",
            multi_type_points.values().sum::<usize>()
        );
    }

    // 添加总买卖点统计（使用实际计数，避免重复）
    tracing::info!(
        "\n笔买卖点总计: 买点={}, 卖点={}, 总数={}",
        actual_buy_count,
        actual_sell_count,
        sorted_bsps.len()
    );

    // 按类型分类统计线段买卖点
    tracing::info!("\n线段买卖点统计:");

    // 使用相同的逻辑处理线段买卖点
    let sorted_seg_bsps = engine.get_seg_bsp_list();

    // 重置统计数据
    type_stats.clear();
    multi_type_points.clear();

    // 先计算实际的线段买卖点总数
    let mut actual_seg_buy_count = 0;
    let mut actual_seg_sell_count = 0;

    // 遍历所有线段买卖点统计实际总数
    for bsp in &sorted_seg_bsps {
        if bsp.is_buy {
            actual_seg_buy_count += 1;
        } else {
            actual_seg_sell_count += 1;
        }
    }

    // 再次遍历所有线段买卖点，统计各类型数量
    for bsp in &sorted_seg_bsps {
        let is_buy = bsp.is_buy;
        let types = bsp.types.clone();

        // 记录多类型买卖点
        if types.len() > 1 {
            let type_key = format!("{:?}", types);
            *multi_type_points.entry(type_key).or_insert(0_usize) += 1;
        }

        // 更新单类型统计
        for bs_type in &types {
            let entry = type_stats.entry(*bs_type).or_insert((0, 0));
            if is_buy {
                entry.0 += 1;
            } else {
                entry.1 += 1;
            }
        }
    }

    // 按照相同的指定顺序打印每种类型的统计
    for bs_type in &ordered_types {
        if let Some((buy_count, sell_count)) = type_stats.get(bs_type) {
            tracing::info!(
                "  {:?}: 总数={}, 买={}, 卖={}",
                bs_type,
                buy_count + sell_count,
                buy_count,
                sell_count
            );
        }
    }

    // 添加多类型线段买卖点统计
    if !multi_type_points.is_empty() {
        tracing::info!("  多类型买卖点组合:");

        // 对多类型组合进行排序，按照类型优先级
        let mut combo_pairs: Vec<(&String, &usize)> = multi_type_points.iter().collect();
        combo_pairs.sort_by(|a, b| {
            // 尝试按照指定顺序排序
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

        // 打印排序后的组合
        for (types, count) in combo_pairs {
            tracing::info!("    {}: {}", types, count);
        }

        tracing::info!(
            "  多类型买卖点总数: {}",
            multi_type_points.values().sum::<usize>()
        );
    }

    // 添加总线段买卖点统计（使用实际计数，避免重复）
    tracing::info!(
        "\n线段买卖点总计: 买点={}, 卖点={}, 总数={}",
        actual_seg_buy_count,
        actual_seg_sell_count,
        sorted_seg_bsps.len()
    );
}

// 打印多周期分析统计信息
fn print_multi_chan_stats(multi_chan: &CMultiChan, elapsed: Duration) {
    tracing::info!("\n===== 多周期缠论统计 =====");
    tracing::info!("处理总时间: {:.2}秒", elapsed.as_secs_f64());

    // 获取并打印所有周期
    let freqs = multi_chan.get_freqs();
    tracing::info!(
        "分析周期: {}",
        freqs
            .iter()
            .map(|f| f.to_string())
            .collect::<Vec<String>>()
            .join(", ")
    );

    // 打印每个周期的统计信息
    for view in multi_chan.iter_views() {
        print_component_stats(view);
    }
    tracing::info!("========================");
}

fn print_config_info(config: &ChanConfig) {
    tracing::info!("=== 配置信息 ===");

    // 买卖点配置
    tracing::info!("买卖点配置:");
    tracing::info!(
        "  买点目标类型数量: {}",
        config.bs_point_config.b_conf.target_types.len()
    );
    tracing::info!(
        "  卖点目标类型数量: {}",
        config.bs_point_config.s_conf.target_types.len()
    );
    tracing::info!(
        "  买点BSP1仅多笔中枢: {}",
        config.bs_point_config.b_conf.bsp1_only_multibi_zs
    );
    tracing::info!(
        "  买点背离率: {}",
        config.bs_point_config.b_conf.divergence_rate
    );
    tracing::info!(
        "  买点MACD算法: {:?}",
        config.bs_point_config.b_conf.macd_algo
    );
    tracing::info!(
        "  买点最小中枢数: {}",
        config.bs_point_config.b_conf.min_zs_cnt
    );
    tracing::info!(
        "  买点最大二买率: {}",
        config.bs_point_config.b_conf.max_bs2_rate
    );

    // 线段买卖点配置
    tracing::info!("线段买卖点配置:");
    tracing::info!(
        "  线段买点目标类型数量: {}",
        config.seg_bs_point_config.b_conf.target_types.len()
    );
    tracing::info!(
        "  线段卖点目标类型数量: {}",
        config.seg_bs_point_config.s_conf.target_types.len()
    );
    tracing::info!(
        "  线段买点BSP1仅多笔中枢: {}",
        config.seg_bs_point_config.b_conf.bsp1_only_multibi_zs
    );
    tracing::info!(
        "  线段买点背离率: {}",
        config.seg_bs_point_config.b_conf.divergence_rate
    );
    tracing::info!(
        "  线段买点MACD算法: {:?}",
        config.seg_bs_point_config.b_conf.macd_algo
    );
    tracing::info!(
        "  线段买点最小中枢数: {}",
        config.seg_bs_point_config.b_conf.min_zs_cnt
    );
    tracing::info!(
        "  线段买点最大二买率: {}",
        config.seg_bs_point_config.b_conf.max_bs2_rate
    );

    // 全局配置
    tracing::info!("全局配置:");
    tracing::info!("  触发步骤: {}", config.global_config.trigger_step);
    tracing::info!("  跳过步骤: {}", config.global_config.skip_step);
    tracing::info!("  K线数据检查: {}", config.global_config.kl_data_check);
    tracing::info!(
        "  最大K线错位计数: {}",
        config.global_config.max_kl_misalign_cnt
    );
    tracing::info!(
        "  最大K线不一致计数: {}",
        config.global_config.max_kl_inconsistent_cnt
    );
    tracing::info!(
        "  自动跳过非法子级别: {}",
        config.global_config.auto_skip_illegal_sub_lv
    );

    // 技术指标配置
    tracing::info!("MACD配置:");
    tracing::info!("  快线周期: {}", config.indicators.macd.fast);
    tracing::info!("  慢线周期: {}", config.indicators.macd.slow);
    tracing::info!("  信号线周期: {}", config.indicators.macd.signal);
}

/// 多通道示例入口：加载数据、对齐处理并输出统计
fn main() -> Result<()> {
    tracing::info!("多周期缠论分析程序启动...");

    // 加载K线数据
    let kl_input_path = get_data_path("test_data/klu_1m.csv");
    tracing::info!("加载K线数据: {}", kl_input_path);
    let kl_data = load_kline_data(&kl_input_path)?;
    tracing::info!("已加载 {} 条K线数据", kl_data.len());

    // 创建缠论配置
    let config = load_config();

    // 显示配置摘要信息（用于多周期分析参考）
    print_config_info(&config);

    // 创建周期列表
    let lv_list = CFreq::from_str_list("1m,3m,5m,15m,30m,1h,4h,1d,1w")?;

    // 创建多周期分析器，使用1分钟作为基础周期
    let base_freq = CFreq::parse("1m")?;

    // 创建配置映射，为每个频率使用相同的配置
    let mut configs = std::collections::HashMap::new();
    for freq in &lv_list {
        configs.insert(*freq, config.clone());
    }

    let mut builder = CMultiChan::builder(base_freq);
    for (freq, cfg) in configs {
        builder = builder.with_level(freq, cfg);
    }
    let mut multi_chan = builder.build()?;

    // 设置进度条
    let pb = ProgressBar::new(kl_data.len() as u64);
    pb.set_style(ProgressStyle::default_bar()
        .template("{spinner:.green} [{elapsed_precise}] [{bar:40.cyan/blue}] {pos}/{len} {msg} [{per_sec}K线/秒]")
        .expect("进度条样式设置失败"));
    pb.set_message("准备处理...");

    // 开始计时
    let start_time = Instant::now();

    // 错误计数器
    let mut error_count = 0;
    let max_errors = 10;

    // 逐条处理K线数据
    for (i, (time, open, high, low, close)) in kl_data.iter().enumerate() {
        // 创建BarData对象 (从毫秒级时间戳)
        let dt = Utc.timestamp_millis_opt(*time).single().unwrap();

        let bar = BarData {
            dt,
            open: *open,
            high: *high,
            low: *low,
            close: *close,
            volume: 0.0,
        };

        // 让CMultiChan处理1分钟K线，它会自动生成更高级别的K线并处理
        if let Err(e) = multi_chan.push_bar(&bar) {
            error_count += 1;
            tracing::error!("处理第 {} 条K线时出错: {}", i, e);
            if error_count >= max_errors {
                tracing::error!("错误过多，停止处理");
                break;
            }
        }

        // 每1000条K线更新一次进度信息
        if (i + 1) % 1000 == 0 {
            pb.set_message(format!("已处理 {}/{}", i + 1, kl_data.len()));
        }

        pb.inc(1);
    }

    // 计时结束
    let elapsed = start_time.elapsed();
    pb.finish_with_message("处理完成");

    // 打印多周期统计信息
    print_multi_chan_stats(&multi_chan, elapsed);

    Ok(())
}
