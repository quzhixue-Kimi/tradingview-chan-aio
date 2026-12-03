// 配置校验错误类型定义
//! 验证错误类型定义

use thiserror::Error;

/// 验证错误
#[derive(Error, Debug, Clone, PartialEq)]
#[error("Validation error in field '{field}': {message}")]
pub struct ValidationError {
    /// 出错的字段名
    pub field: String,
    /// 错误消息
    pub message: String,
    /// 修复建议
    pub suggestion: Option<String>,
}

impl ValidationError {
    /// 创建新的验证错误
    pub fn new(field: &str, message: &str) -> Self {
        Self {
            field: field.to_string(),
            message: message.to_string(),
            suggestion: None,
        }
    }

    /// 添加修复建议
    pub fn with_suggestion(mut self, suggestion: &str) -> Self {
        self.suggestion = Some(suggestion.to_string());
        self
    }

    /// 获取完整的错误消息
    pub fn full_message(&self) -> String {
        match &self.suggestion {
            Some(suggestion) => format!("{} Suggestion: {}", self.message, suggestion),
            None => self.message.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validation_error_creation() {
        let error = ValidationError::new("test_field", "Test error message");
        assert_eq!(error.field, "test_field");
        assert_eq!(error.message, "Test error message");
        assert_eq!(error.suggestion, None);
    }

    #[test]
    fn test_validation_error_with_suggestion() {
        let error = ValidationError::new("test_field", "Test error message")
            .with_suggestion("Try setting it to 0.5");

        assert_eq!(error.field, "test_field");
        assert_eq!(error.message, "Test error message");
        assert_eq!(error.suggestion, Some("Try setting it to 0.5".to_string()));
    }

    #[test]
    fn test_full_message() {
        let error = ValidationError::new("test_field", "Test error").with_suggestion("Fix it");

        assert_eq!(error.full_message(), "Test error Suggestion: Fix it");

        let error_no_suggestion = ValidationError::new("test_field", "Test error");
        assert_eq!(error_no_suggestion.full_message(), "Test error");
    }
}
