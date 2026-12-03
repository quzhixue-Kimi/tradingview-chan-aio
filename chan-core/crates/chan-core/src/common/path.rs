//! 运行时路径解析工具。
//!
//! 用于兼容当前工作区布局：
//! - 工作区根目录持有 `test_data/`、`config_sets/`、`docs/` 等共享资源；
//! - 各个 Rust crate 位于 `crates/` 子目录下；
//! - 调用方继续使用仓库相对路径时，仍然能解析到共享资源。

use std::path::{Component, Path, PathBuf};

/// 解析运行时输入路径。
///
/// 解析顺序如下：
/// 1. 绝对路径或当前工作目录下已存在的路径；
/// 2. 当前 crate 根目录以及若干祖先目录下的相对路径；
/// 3. 去掉前导 `../` 后，再在当前 crate 根目录以及若干祖先目录下查找。
///
/// 若上述候选都不存在，则返回原始路径，保持调用方原始语义。
pub fn resolve_runtime_path(path: impl AsRef<Path>) -> PathBuf {
    let input = path.as_ref();
    if input.is_absolute() || input.exists() {
        return input.to_path_buf();
    }

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let normalized = trim_leading_parent_dirs(input);
    let mut candidates = Vec::with_capacity(8);
    push_runtime_candidates(&mut candidates, &manifest_dir, input, &normalized);
    for ancestor_dir in manifest_dir.ancestors().skip(1).take(3) {
        push_runtime_candidates(&mut candidates, ancestor_dir, input, &normalized);
    }

    candidates
        .into_iter()
        .find(|candidate| candidate.exists())
        .unwrap_or_else(|| input.to_path_buf())
}

/// 为指定根目录追加原始路径与归一化路径候选。
fn push_runtime_candidates(
    candidates: &mut Vec<PathBuf>,
    root_dir: &Path,
    input: &Path,
    normalized: &Path,
) {
    candidates.push(root_dir.join(input));
    if normalized != input {
        candidates.push(root_dir.join(normalized));
    }
}

/// 去掉路径最前面的 `.` / `..` 组件，便于把历史相对路径映射到当前仓库布局。
fn trim_leading_parent_dirs(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    let mut trimming = true;

    for component in path.components() {
        match component {
            Component::CurDir if trimming => {}
            Component::ParentDir if trimming => {}
            _ => {
                trimming = false;
                normalized.push(component.as_os_str());
            }
        }
    }

    if normalized.as_os_str().is_empty() {
        path.to_path_buf()
    } else {
        normalized
    }
}
