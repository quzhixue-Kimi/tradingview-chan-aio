// 快照比较器模块根：只保留公共 helper 与分层模块接线。
use super::*;
use crate::{
    CBi, CKLine, CSeg, CTrendLine, CZS, Element, ElementProvider, Line, SegProvider, ZSProvider,
    pipeline::CEigen, pipeline::CEigenFX,
};

macro_rules! check_eq {
    ($cond:expr, $msg:expr $(, $arg:expr)*) => {
        if !($cond) {
            return Some(format!($msg $(, $arg)*));
        }
    };
}
#[allow(unused_imports)]
pub(super) use check_eq;

macro_rules! try_compare {
    ($expr:expr) => {
        if let Some(err) = $expr {
            return Some(err);
        }
    };
}
#[allow(unused_imports)]
pub(super) use try_compare;

mod bi_seg;
mod engine;
mod metrics_bsp;
mod zs;

pub(super) use engine::compare_engine_snapshots;

/// 统一比较两个可选值；只要有一侧缺失就返回存在性差异。
pub(super) fn compare_option<T, F>(
    label: &str,
    lhs: Option<&T>,
    rhs: Option<&T>,
    mut cmp: F,
) -> Option<String>
where
    F: FnMut(&T, &T) -> Option<String>,
{
    match (lhs, rhs) {
        (Some(a), Some(b)) => cmp(a, b),
        (None, None) => None,
        _ => Some(format!("{} presence mismatch", label)),
    }
}

/// 统一的浮点比较规则；当前快照对比固定按 `1e-9` 容忍度处理。
pub(super) fn float_eq(lhs: f64, rhs: f64) -> bool {
    (lhs - rhs).abs() <= 1e-9
}
