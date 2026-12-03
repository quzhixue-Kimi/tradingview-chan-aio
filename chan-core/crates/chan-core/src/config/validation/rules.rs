// 校验规则与断言实现
//! 验证规则定义

use super::errors::ValidationError;

/// 验证规则接口
pub trait ValidationRule<T> {
    fn validate(&self, field_name: &str, value: &T) -> Result<(), ValidationError>;
}

/// 范围验证规则
pub struct RangeRule<T> {
    pub min: Option<T>,
    pub max: Option<T>,
}

impl<T> RangeRule<T>
where
    T: PartialOrd + std::fmt::Display + Copy,
{
    pub fn new(min: Option<T>, max: Option<T>) -> Self {
        Self { min, max }
    }
}

impl<T> ValidationRule<T> for RangeRule<T>
where
    T: PartialOrd + std::fmt::Display + Copy,
{
    fn validate(&self, field_name: &str, value: &T) -> Result<(), ValidationError> {
        if let Some(min) = self.min {
            if *value < min {
                return Err(ValidationError::new(
                    field_name,
                    &format!("Value {} is less than minimum {}", value, min),
                ));
            }
        }

        if let Some(max) = self.max {
            if *value > max {
                return Err(ValidationError::new(
                    field_name,
                    &format!("Value {} is greater than maximum {}", value, max),
                ));
            }
        }

        Ok(())
    }
}

/// 非零验证规则
pub struct NonZeroRule;

impl<T> ValidationRule<T> for NonZeroRule
where
    T: PartialEq + Default + std::fmt::Display,
{
    fn validate(&self, field_name: &str, value: &T) -> Result<(), ValidationError> {
        if *value == T::default() {
            return Err(ValidationError::new(
                field_name,
                &format!("Value {} must not be zero", value),
            ));
        }
        Ok(())
    }
}

/// 组合验证规则
pub struct CompositeRule<T> {
    pub rules: Vec<Box<dyn ValidationRule<T>>>,
}

impl<T> CompositeRule<T> {
    pub fn new() -> Self {
        Self { rules: Vec::new() }
    }

    pub fn add_rule(mut self, rule: Box<dyn ValidationRule<T>>) -> Self {
        self.rules.push(rule);
        self
    }
}

impl<T> Default for CompositeRule<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> ValidationRule<T> for CompositeRule<T> {
    fn validate(&self, field_name: &str, value: &T) -> Result<(), ValidationError> {
        for rule in &self.rules {
            rule.validate(field_name, value)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_range_rule() {
        let rule = RangeRule::new(Some(0.0), Some(1.0));

        assert!(rule.validate("test", &0.5).is_ok());
        assert!(rule.validate("test", &0.0).is_ok());
        assert!(rule.validate("test", &1.0).is_ok());
        assert!(rule.validate("test", &-0.1).is_err());
        assert!(rule.validate("test", &1.1).is_err());
    }

    #[test]
    fn test_non_zero_rule() {
        let rule = NonZeroRule;

        assert!(rule.validate("test", &1).is_ok());
        assert!(rule.validate("test", &-1).is_ok());
        assert!(rule.validate("test", &0).is_err());
    }
}
