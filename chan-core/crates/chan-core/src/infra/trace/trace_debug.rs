// 辅助输出与调试追踪工具（占位实现，供调试注入）
/// 注册买卖点列表（调试用）
pub fn register_bsp_list(_freq_idx: usize, _ptr: usize, _is_primary: bool) {}

/// 记录买卖点目标变化（调试用）
pub fn record_bsp_target(
    _ptr: usize,
    _element_idx: usize,
    _klu_idx: usize,
    _bs_type: crate::common::BSPointType,
    _current_is_target: bool,
    _klu_time: Option<i64>,
) {
}

/// 获取买卖点列表描述（调试用）
pub fn describe_bsp_list(_ptr: usize) -> Option<(&'static str, usize)> {
    None
}
