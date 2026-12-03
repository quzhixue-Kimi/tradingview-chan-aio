"""示例：演示配置加载与基础引擎运行"""
import os
from chan_core_py import *


def main():
    print("=== Chan-Core 层次化配置系统演示 ===\n")

    # 1. 创建默认配置
    print("1. 创建默认配置:")
    config = ChanConfig.default()
    print("   默认笔算法: {}".format(config.bi_algo))
    print("   默认线段算法: {}".format(config.seg_algo))
    print("   默认中枢算法: {}".format(config.zs_algo))
    print("   默认触发步数: {}".format(config.trigger_step))

    # 2. 修改配置 - 展示层次化结构
    print("\n2. 修改配置 - 层次化结构:")

    config.bi_algo = "fx"
    config.seg_algo = "1+1"
    config.zs_algo = "over_seg"
    config.zs_combine_mode = "peak"

    config.trigger_step = False
    config.skip_step = 5
    config.kl_data_check = False

    config.macd_fast = 10
    config.macd_slow = 26
    config.macd_signal = 9

    config.boll_period = 20
    config.boll_std_dev = 2.5

    config.rsi_period = 14

    config.set_divergence_rate(0.9)
    config.set_min_zs_cnt(2)
    config.set_macd_algo("Slope")

    print("   修改后笔算法: {}".format(config.bi_algo))
    print("   修改后线段算法: {}".format(config.seg_algo))
    print("   修改后中枢算法: {}".format(config.zs_algo))
    print("   修改后中枢合并模式: {}".format(config.zs_combine_mode))
    print("   修改后触发步数: {}".format(config.trigger_step))
    print("   修改后MACD快线: {}".format(config.macd_fast))
    print("   修改后布林带周期: {}".format(config.boll_period))
    print("   修改后RSI周期: {}".format(config.rsi_period))

    # 3. 验证配置
    print("\n3. 验证配置:")
    try:
        config.validate()
        print("   ✅ 配置验证通过")
    except Exception as e:
        print("   ❌ 配置验证失败: {}".format(e))

    # 4. 序列化为不同格式
    print("\n4. 序列化为不同格式:")

    yaml_content = config.to_yaml()
    print("   YAML格式 (层次化结构，前200字符):")
    print("   {}".format(yaml_content[: min(200, len(yaml_content))]))

    json_content = config.to_json()
    print("   JSON格式 (前150字符):")
    print("   {}".format(json_content[: min(150, len(json_content))]))

    # 5. 从字符串加载配置
    print("\n5. 从字符串重新加载配置:")
    loaded_config = ChanConfig.from_yaml(yaml_content)
    print("   加载后笔算法: {}".format(loaded_config.bi_algo))
    print("   加载后MACD快线: {}".format(loaded_config.macd_fast))

    # 6. 展示类型安全的优势
    print("\n6. 类型安全演示:")
    print("   中枢合并模式字符串: {}".format(config.zs_combine_mode))
    print("   中枢算法字符串: {}".format(config.zs_algo))
    print("   MACD算法: {}".format(config.macd_algo))

    # 7. 买卖点配置演示
    print("\n7. 买卖点配置演示:")
    print("   买点背离率: {}".format(config.divergence_rate))
    print("   卖点背离率: {}".format(config.divergence_rate))

    # 8. 层次化配置的优势演示
    print("\n8. 层次化配置优势演示:")
    print("   全局配置组:")
    print("     - 触发步数: {}".format(config.trigger_step))
    print("     - 跳过步数: {}".format(config.skip_step))
    print("     - 数据检查: {}".format(config.kl_data_check))

    print("   技术指标配置组:")
    print(
        "     - MACD: 快线={}, 慢线={}, 信号线={}".format(
            config.macd_fast, config.macd_slow, config.macd_signal
        )
    )
    print(
        "     - 布林带: 周期={}, 标准差={}".format(
            config.boll_period, config.boll_std_dev
        )
    )
    print("     - RSI: 周期={}".format(config.rsi_period))

    # 9. 现代化API演示
    print("\n9. 现代化API演示:")
    print("   使用层次化配置直接访问:")
    print("   - 全局配置: {}".format(config.trigger_step))
    print("   - 技术指标: fast={}".format(config.macd_fast))
    print("   - 买卖点配置: divergence_rate={}".format(config.divergence_rate))

    # 10. 文件保存演示
    print("\n10. 文件保存演示:")
    temp_path = "temp_config_demo.yaml"
    config.save_to_path(temp_path)
    print("   ✅ 配置已保存到: {}".format(temp_path))

    if os.path.exists(temp_path):
        os.remove(temp_path)
        print("   ✅ 临时文件已清理")

    print("\n=== 演示完成 ===")


if __name__ == "__main__":
    main()
