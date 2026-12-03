/// 原地恢复尾部 `Vec`，尽量复用已有元素和内部容量。
///
/// 该 helper 不改变正式语义：
/// - `immutable_len` 之前的前缀保持不动；
/// - 之后的尾部被恢复成 `snapshot_tail`；
/// - 仅在实现层避免“先 truncate 再整段 extend”的重复分配。
pub fn restore_vec_tail_in_place<T: Clone>(
    current: &mut Vec<T>,
    immutable_len: usize,
    snapshot_tail: &[T],
    shorter_debug_message: &str,
) {
    if current.len() < immutable_len {
        debug_assert_eq!(current.len(), immutable_len, "{shorter_debug_message}");
    }

    let target_len = immutable_len + snapshot_tail.len();
    if current.len() > target_len {
        current.truncate(target_len);
    }

    let current_tail_len = current.len().saturating_sub(immutable_len);
    let shared_len = current_tail_len.min(snapshot_tail.len());

    if current.len() >= immutable_len {
        for (dst, src) in current[immutable_len..immutable_len + shared_len]
            .iter_mut()
            .zip(snapshot_tail[..shared_len].iter())
        {
            dst.clone_from(src);
        }
    }

    if snapshot_tail.len() > shared_len {
        current.extend(snapshot_tail[shared_len..].iter().cloned());
    }
}
