// 配置校验模块根
//! 配置验证系统

pub mod errors;
pub mod rules;
pub mod validator;

// 重导出主要类型
/// 校验错误
pub use errors::ValidationError;
/// 校验规则
pub use rules::{CompositeRule, NonZeroRule, RangeRule, ValidationRule};
/// 校验器接口
pub use validator::{ConfigValidator, DefaultValidator};
