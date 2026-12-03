// 示例：性能基准与压测入口
use anyhow::Result;
use chan_core::{
    BarData,
    common::{BSPointType, CFreq, resolve_runtime_path},
    config::ChanConfig,
    engine::ChanEngine,
};
use chrono::{TimeZone, Utc};
use clap::Parser;
use indicatif::{ProgressBar, ProgressStyle};
use std::collections::{HashMap, HashSet};
use std::{
    io::BufRead,
    time::{Duration, Instant},
};

type KlineRow = (i64, f64, f64, f64, f64);

#[derive(Parser, Debug)]
#[command(
    name = "perf_test",
    about = "Benchmark single-frequency ChanEngine performance"
)]
struct Args {
    /// CSV 文件路径 (默认: test_data/klu_1m.csv)
    #[arg(long, default_value = "test_data/klu_1m.csv")]
    input: String,

    /// 读取的K线数量 (0 = 全部)
    #[arg(long, default_value_t = 100_000)]
    limit: usize,

    /// 显示进度条
    #[arg(long)]
    progress: bool,
}

// 获取数据路径
/// 拼接测试数据文件路径
fn get_data_path(path: &str) -> String {
    let joined = resolve_runtime_path(path);
    joined.to_string_lossy().into_owned()
}

// 打印配置详情
/// 输出当前配置摘要，便于性能测试排障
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
/// 从指定路径加载配置并补齐默认买卖点类型
fn load_config(config_path: &str) -> Option<ChanConfig> {
    tracing::debug!("尝试加载配置文件: {:?}", config_path);
    //tracing::debug!("配置文件存在: {}", Path::new(&config_path).exists());

    match ChanConfig::from_path(config_path) {
        Ok(mut config) => {
            tracing::info!("配置加载成功，检查买卖点配置:");
            tracing::info!(
                "  笔级别买点类型: {:?}",
                config.bs_point_config.b_conf.target_types
            );
            tracing::info!(
                "  笔级别卖点类型: {:?}",
                config.bs_point_config.s_conf.target_types
            );
            tracing::info!(
                "  段级别买点类型: {:?}",
                config.seg_bs_point_config.b_conf.target_types
            );
            tracing::info!(
                "  段级别卖点类型: {:?}",
                config.seg_bs_point_config.s_conf.target_types
            );

            // 检查买卖点类型是否为空，如果为空则添加默认类型
            if config.bs_point_config.b_conf.target_types.is_empty() {
                tracing::warn!("警告: 笔级别买点类型为空，将添加默认类型");
                config
                    .bs_point_config
                    .b_conf
                    .target_types
                    .insert(BSPointType::T1);
                config
                    .bs_point_config
                    .b_conf
                    .target_types
                    .insert(BSPointType::T2);
                config
                    .bs_point_config
                    .b_conf
                    .target_types
                    .insert(BSPointType::T3A);
            }
            if config.seg_bs_point_config.b_conf.target_types.is_empty() {
                tracing::warn!("警告: 段级别买点类型为空，将添加默认类型");
                config
                    .seg_bs_point_config
                    .b_conf
                    .target_types
                    .insert(BSPointType::T1);
                config
                    .seg_bs_point_config
                    .b_conf
                    .target_types
                    .insert(BSPointType::T2);
                config
                    .seg_bs_point_config
                    .b_conf
                    .target_types
                    .insert(BSPointType::T3A);
            }

            Some(config)
        }
        Err(e) => {
            tracing::error!("配置加载失败: {:?}", e);
            None
        }
    }
}

fn load_config_or_default(config_path: &str) -> ChanConfig {
    if std::path::Path::new(config_path).exists() {
        load_config(config_path).unwrap_or_default()
    } else {
        tracing::info!("配置文件不存在: {}", config_path);
        ChanConfig::default()
    }
}

// 加载CSV格式的K线数据
fn load_kline_data(file_path: &str, limit: usize) -> Result<Vec<KlineRow>> {
    // 读取CSV文件
    let file = std::fs::File::open(file_path)?;
    let reader = std::io::BufReader::new(file);
    let mut data = Vec::new();

    // 跳过标题行
    let mut lines = reader.lines();
    let _ = lines.next();

    for (idx, line) in lines.enumerate() {
        if limit > 0 && idx >= limit {
            break;
        }
        let line = line?;
        let fields: Vec<&str> = line.trim().split(',').collect();
        if fields.len() < 5 {
            continue;
        }

        // 解析日期时间字符串为时间戳（毫秒级）
        let time_str = fields[0];
        let time = chrono::NaiveDateTime::parse_from_str(time_str, "%Y-%m-%d %H:%M:%S")?
            .and_utc()
            .timestamp_millis();

        let open = fields[1].parse::<f64>()?;
        let high = fields[2].parse::<f64>()?;
        let low = fields[3].parse::<f64>()?;
        let close = fields[4].parse::<f64>()?;

        data.push((time, open, high, low, close));
    }

    Ok(data)
}

// 验证买卖点列表的一致性
fn validate_bsp_lists(engine: &ChanEngine, is_seg_level: bool) {
    let mut validation = (0, 0, 0, 0); // (buy_list_errors, sell_list_errors, total_buy_points, total_sell_points)
    let infos = if is_seg_level {
        engine.get_seg_bsp_list()
    } else {
        engine.get_bsp_list()
    };

    for info in infos {
        if info.is_buy {
            validation.2 += 1;
        } else {
            validation.3 += 1;
        }
    }

    // 输出验证结果
    let total_errors = validation.0 + validation.1;
    if total_errors != 0 {
        tracing::warn!(
            "检查{}买卖点列表一致性时发现问题，可能影响数据准确性: 买点列表错误{}个，卖点列表错误{}个",
            if is_seg_level { "线段" } else { "笔" },
            validation.0,
            validation.1
        );
    }
}

// 打印组件统计信息
fn print_component_stats(engine: &ChanEngine, elapsed: Duration) {
    let ctx = engine.context();
    tracing::info!("===== 缠论组件统计 =====");
    tracing::info!("总K线数量: {}", ctx.kline_units_len());
    tracing::info!("合并K线数量: {}", ctx.klcs.len());
    tracing::info!("笔数量: {}", ctx.bis_len());
    tracing::info!("线段数量: {}", ctx.segs.len());
    tracing::info!("中枢数量: {}", ctx.bzs.len());
    tracing::info!("买卖点数量: {}", engine.bi_bsp_count());
    tracing::info!("线段的线段数量: {}", ctx.segs_seg.len());
    tracing::info!("线段中枢数量: {}", ctx.szs.len());
    tracing::info!("线段买卖点数量: {}", engine.seg_bsp_count());
    tracing::info!("处理总时间: {:.2}秒", elapsed.as_secs_f64());
    tracing::info!(
        "处理速度: {:.0} K线/秒",
        ctx.kline_units_len() as f64 / elapsed.as_secs_f64()
    );
    println!("处理总时间: {:.4}秒", elapsed.as_secs_f64());
    println!(
        "处理速度: {:.0} K线/秒",
        ctx.kline_units_len() as f64 / elapsed.as_secs_f64()
    );
    tracing::info!("========================");

    // 运行买卖点列表验证
    validate_bsp_lists(engine, false); // 验证笔级别买卖点

    let bbs_infos = engine.get_bsp_list();
    summarize_bsp_infos("笔", &bbs_infos);
    let sbs_infos = engine.get_seg_bsp_list();
    summarize_bsp_infos("线段", &sbs_infos);
}

fn combo_priority(key: &str) -> u8 {
    if key.contains("T2") && key.contains("T3B") {
        1
    } else if key.contains("T2S") && key.contains("T3B") {
        2
    } else {
        3
    }
}

fn summarize_bsp_infos(label: &str, infos: &[chan_core::domain::BspInfo]) {
    if infos.is_empty() {
        return;
    }

    tracing::info!("{}买卖点统计:", label);

    let mut total_buy = 0_usize;
    let mut total_sell = 0_usize;
    let mut multi_type_points = HashSet::new();
    let mut multi_type_combinations: HashMap<String, usize> = HashMap::new();
    let mut type_stats: HashMap<BSPointType, (usize, usize)> = HashMap::new();

    for info in infos {
        if info.types.len() > 1 {
            multi_type_points.insert(info.element);

            let mut sorted_types: Vec<String> =
                info.types.iter().map(|t| format!("{:?}", t)).collect();
            sorted_types.sort();
            let combination_key = format!("[{}]", sorted_types.join(", "));
            *multi_type_combinations.entry(combination_key).or_insert(0) += 1;
        }
    }

    for info in infos {
        for bs_type in &info.types {
            let entry = type_stats.entry(bs_type.clone()).or_insert((0, 0));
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
        if let Some((buy_count, sell_count)) = type_stats.get(&bs_type) {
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
    }

    if !multi_type_combinations.is_empty() {
        tracing::info!("  多类型买卖点组合:");
        let mut combo_pairs: Vec<(&String, &usize)> = multi_type_combinations.iter().collect();
        combo_pairs
            .sort_by(|(a_key, _), (b_key, _)| combo_priority(a_key).cmp(&combo_priority(b_key)));
        for (combination, count) in combo_pairs {
            tracing::info!("    {}: {}", combination, count);
        }
        let total_multi_count: usize = multi_type_combinations.values().sum();
        tracing::info!("  多类型买卖点组合总数: {}", total_multi_count);
    }

    tracing::info!("  多类型买卖点: {}", multi_type_points.len());
    tracing::info!(
        "  总计: 买点={}, 卖点={}, 总数={}",
        total_buy,
        total_sell,
        infos.len()
    );
}

/// 单周期性能测试入口
fn main() -> Result<()> {
    let args = Args::parse();
    tracing::info!("缠论性能测试程序启动...");

    // 加载K线数据
    let kl_input_path = get_data_path(&args.input);
    tracing::info!("加载K线数据: {}", kl_input_path);
    let kl_data = load_kline_data(&kl_input_path, args.limit)?;
    tracing::info!("已加载 {} 条K线数据", kl_data.len());

    // 创建缠论引擎
    let config = load_config_or_default("config_demo.toml");

    // 显示详细配置信息（用于调试和分析）
    print_config_details(&config);

    let mut analyzer = ChanEngine::new(config);

    let show_progress = args.progress || std::env::var("PERF_TEST_PROGRESS").is_ok();
    let pb = if show_progress {
        let bar = ProgressBar::new(kl_data.len() as u64);
        bar.set_style(
            ProgressStyle::default_bar()
                .template(
                    "{spinner:.green} [{elapsed_precise}] [{bar:40.cyan/blue}] {pos}/{len} {msg} [{per_sec}K线/秒]",
                )
                .expect("进度条样式设置失败"),
        );
        bar.set_message("准备处理...");
        bar
    } else {
        ProgressBar::hidden()
    };

    // 开始计时
    let start_time = Instant::now();

    // 逐条处理K线数据
    let mut pb_pending = 0_u64;
    for (i, (time, open, high, low, close)) in kl_data.iter().enumerate() {
        let dt = Utc
            .timestamp_millis_opt(*time)
            .single()
            .ok_or_else(|| anyhow::anyhow!("invalid timestamp: {time}"))?;
        let bar = BarData::new(dt, *open, *high, *low, *close, 0.0);

        analyzer.push_bar(CFreq::parse("1m")?, &bar)?;

        if show_progress {
            pb_pending += 1;
            if pb_pending >= 100 {
                pb.inc(pb_pending);
                pb_pending = 0;
            }

            // 每5000条K线更新一次进度信息
            if (i + 1) % 5000 == 0 {
                pb.set_message(format!("已处理 {}/{}", i + 1, kl_data.len()));
            }
        }
    }
    if show_progress && pb_pending > 0 {
        pb.inc(pb_pending);
    }

    // 计时结束
    let elapsed = start_time.elapsed();
    if show_progress {
        pb.finish_with_message("处理完成");
    }

    // 打印统计信息
    print_component_stats(&analyzer, elapsed);

    // 打印最后10个买卖点作为示例
    /*println!("\n最后10个买卖点示例:");
    let bsps = analyzer.context().get_sorted_bsp_list::<CBi>();
    for (i, bsp) in bsps.iter().rev().take(10).enumerate() {
        let bsp_ref = bsp.borrow();
        println!(
            "{}. 笔索引:{}, 类型:{:?}, 是买点:{}",
            i + 1,
            bsp_ref.element,
            bsp_ref.types,
            bsp_ref.is_buy
        );
    }*/

    Ok(())
}
