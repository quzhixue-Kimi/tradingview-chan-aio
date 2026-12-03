// 测试公共 API 聚合出口，统一暴露逐 Bar 回归主路径真正使用的模块。
//! 这里只保留当前正式回归链路需要的模块，避免无用导出制造编译警告。

// 统一暴露条形回放测试工具。
pub use crate::bar_by_bar_test::comparators;
pub use crate::bar_by_bar_test::data_loaders;
pub use crate::bar_by_bar_test::reporters;
pub use crate::bar_by_bar_test::test_types;
pub use crate::bar_by_bar_test::test_utils;
