// 逐条对比测试模块根，聚合数据加载与比较工具
// bar_by_bar_test 模块
// 用于管理和组织逐Bar测试的各个组件

// 重构后的模块结构
pub mod comparators; // 比较工具
pub mod data_loaders; // 数据加载功能
pub mod reporters; // 结果报告（打印/保存）
pub mod test_types; // 数据类型定义
pub mod test_utils; // 通用工具函数
