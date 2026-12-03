// 示例：演示配置加载与基础引擎运行
//! 新配置系统演示示例
//!
//! 演示如何使用重构后的层次化配置系统

use chan_core::common::MACDAlgo;
use chan_core::config::{
    BiAlgo, ChanConfig, ConfigFormat, ConfigLoader, DefaultConfigLoader, SegAlgo, ZSAlgo,
    ZSCombineMode,
};

/// 配置系统演示入口：展示加载、修改、序列化与校验流程
fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("=== Chan-Core 层次化配置系统演示 ===\n");

    // 1. 创建默认配置
    println!("1. 创建默认配置:");
    let mut config = ChanConfig::default();
    println!("   默认笔算法: {:?}", config.bi_config.bi_algo);
    println!("   默认线段算法: {:?}", config.seg_config.seg_algo);
    println!("   默认中枢算法: {:?}", config.zs_config.zs_algo);
    println!("   默认触发步数: {}", config.global_config.trigger_step);

    // 2. 修改配置 - 展示层次化结构
    println!("\n2. 修改配置 - 层次化结构:");

    // 修改核心配置
    config.bi_config.bi_algo = BiAlgo::Fx;
    config.seg_config.seg_algo = SegAlgo::OneOne;
    config.zs_config.zs_algo = ZSAlgo::OverSeg;
    config.zs_config.zs_combine_mode = ZSCombineMode::Peak;

    // 修改全局配置
    config.global_config.trigger_step = false;
    config.global_config.skip_step = 5;
    config.global_config.kl_data_check = false;

    // 修改技术指标配置
    config.indicators.macd.fast = 10;
    config.indicators.macd.slow = 26;
    config.indicators.macd.signal = 9;

    config.indicators.boll.period = 20;
    config.indicators.boll.std_dev = 2.5;

    config.indicators.rsi.period = 14;

    // 修改买卖点配置
    config.bs_point_config.b_conf.divergence_rate = 0.9;
    config.bs_point_config.b_conf.min_zs_cnt = 2;
    config.bs_point_config.b_conf.macd_algo = MACDAlgo::Slope;

    println!("   修改后笔算法: {:?}", config.bi_config.bi_algo);
    println!("   修改后线段算法: {:?}", config.seg_config.seg_algo);
    println!("   修改后中枢算法: {:?}", config.zs_config.zs_algo);
    println!(
        "   修改后中枢合并模式: {:?}",
        config.zs_config.zs_combine_mode
    );
    println!("   修改后触发步数: {}", config.global_config.trigger_step);
    println!("   修改后MACD快线: {}", config.indicators.macd.fast);
    println!("   修改后布林带周期: {}", config.indicators.boll.period);
    println!("   修改后RSI周期: {}", config.indicators.rsi.period);

    // 3. 验证配置
    println!("\n3. 验证配置:");
    match config.validate() {
        Ok(()) => println!("   ✅ 配置验证通过"),
        Err(e) => println!("   ❌ 配置验证失败: {}", e),
    }

    // 4. 序列化为不同格式
    println!("\n4. 序列化为不同格式:");

    // YAML格式 (层次化)
    let yaml_content = config.save_to_str(ConfigFormat::Yaml)?;
    println!("   YAML格式 (层次化结构，前200字符):");
    println!("   {}", &yaml_content[..200.min(yaml_content.len())]);

    // JSON格式
    let json_content = config.save_to_str(ConfigFormat::Json)?;
    println!("   JSON格式 (前150字符):");
    println!("   {}", &json_content[..150.min(json_content.len())]);

    // 5. 从字符串加载配置
    println!("\n5. 从字符串重新加载配置:");
    let loaded_config = DefaultConfigLoader::load_from_str(&yaml_content, ConfigFormat::Yaml)?;
    println!("   加载后笔算法: {:?}", loaded_config.bi_config.bi_algo);
    println!("   加载后MACD快线: {}", loaded_config.indicators.macd.fast);
    println!("   配置是否相等: {}", config == loaded_config);

    // 6. 展示类型安全的优势
    println!("\n6. 类型安全演示:");
    println!(
        "   中枢合并模式字符串: {}",
        config.zs_config.zs_combine_mode
    );
    println!("   中枢算法字符串: {}", config.zs_config.zs_algo.as_str());
    println!("   MACD算法: {:?}", config.bs_point_config.b_conf.macd_algo);

    // 7. 买卖点配置演示
    println!("\n7. 买卖点配置演示:");
    println!(
        "   买点背离率: {}",
        config.bs_point_config.b_conf.divergence_rate
    );
    println!(
        "   卖点背离率: {}",
        config.bs_point_config.s_conf.divergence_rate
    );
    println!(
        "   线段级买点背离率: {}",
        config.seg_bs_point_config.b_conf.divergence_rate
    );

    // 8. 层次化配置的优势演示
    println!("\n8. 层次化配置优势演示:");
    println!("   全局配置组:");
    println!("     - 触发步数: {}", config.global_config.trigger_step);
    println!("     - 跳过步数: {}", config.global_config.skip_step);
    println!("     - 数据检查: {}", config.global_config.kl_data_check);

    println!("   技术指标配置组:");
    println!(
        "     - MACD: 快线={}, 慢线={}, 信号线={}",
        config.indicators.macd.fast, config.indicators.macd.slow, config.indicators.macd.signal
    );
    println!(
        "     - 布林带: 周期={}, 标准差={}",
        config.indicators.boll.period, config.indicators.boll.std_dev
    );
    println!("     - RSI: 周期={}", config.indicators.rsi.period);

    // 9. 现代化API演示
    println!("\n9. 现代化API演示:");
    println!("   使用层次化配置直接访问:");
    println!("   - 全局配置: {}", config.global_config.trigger_step);
    println!("   - 技术指标: fast={}", config.indicators.macd.fast);
    println!(
        "   - 买卖点配置: divergence_rate={}",
        config.bs_point_config.b_conf.divergence_rate
    );

    // 10. 文件保存演示
    println!("\n10. 文件保存演示:");
    let temp_path = std::path::Path::new("temp_config_demo.yaml");
    config.save_to_path(temp_path)?;
    println!("   ✅ 配置已保存到: {}", temp_path.display());

    // 清理临时文件
    if temp_path.exists() {
        std::fs::remove_file(temp_path)?;
        println!("   ✅ 临时文件已清理");
    }

    println!("\n=== 演示完成 ===");

    Ok(())
}
