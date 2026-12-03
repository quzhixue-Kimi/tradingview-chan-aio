// 持久化状态的序列化/反序列化逻辑
use crate::AnalysisContext;
use crate::persist::state::{MultiStateBlob, PersistError, RestoreError, STATE_VERSION};
use bincode::Options;
use serde_path_to_error::Segment;
use std::io::{Read, Write};

/// 序列化 MultiStateBlob 到 writer
pub fn serialize_blob<W: Write>(blob: &MultiStateBlob, writer: W) -> Result<(), PersistError> {
    let options = bincode::options();
    options
        .serialize_into(writer, blob)
        .map_err(PersistError::from)
}

/// 从 reader 反序列化 MultiStateBlob，并带路径定位错误
pub fn deserialize_blob<R: Read>(mut reader: R) -> Result<MultiStateBlob, RestoreError> {
    // The first field is StateMeta.version. Reject old layouts before decoding
    // any changed configuration or collection payloads.
    let version: u32 = bincode::options().deserialize_from(&mut reader)?;
    if version != STATE_VERSION {
        return Err(RestoreError::VersionMismatch {
            snapshot_version: version,
            current_version: STATE_VERSION,
        });
    }
    let prefix = bincode::options().serialize(&version)?;
    let stream = std::io::Cursor::new(prefix).chain(reader);
    let options = bincode::options();
    let mut de = bincode::de::Deserializer::with_reader(stream, options);
    serde_path_to_error::deserialize(&mut de).map_err(|err| {
        let path = err.path().to_string();
        let friendly_path = format_friendly_path(err.path());
        RestoreError::DeserializePath {
            path,
            friendly_path,
            source: err.into_inner(),
        }
    })
}

/// 校验版本、start_override 与时间线参数是否匹配
pub fn validate_blob(
    blob: &MultiStateBlob,
    start_override: Option<usize>,
) -> Result<(), RestoreError> {
    if blob.meta.version != STATE_VERSION {
        return Err(RestoreError::VersionMismatch {
            snapshot_version: blob.meta.version,
            current_version: STATE_VERSION,
        });
    }

    if let Some(target) = start_override {
        if target > blob.meta.last_bar_id {
            return Err(RestoreError::StartOverrideBeyondSnapshot {
                override_target: target,
                snapshot_last_bar: blob.meta.last_bar_id,
            });
        }
    }

    Ok(())
}

/// 为需要 context 的恢复提供占位（保持接口集中）
#[allow(dead_code)]
pub fn restore_analysis_context(snapshot: &MultiStateBlob) -> AnalysisContext {
    let _ = snapshot; // 预留扩展点
    AnalysisContext::default()
}

/// 生成更友好的序列化路径（便于错误定位）
fn format_friendly_path(path: &serde_path_to_error::Path) -> String {
    // 结构与错误定位路径增强展示：以根 MultiStateBlob 开头，保留映射键与索引。
    let mut friendly = String::from("MultiStateBlob");

    for segment in path.iter() {
        match segment {
            Segment::Map { key } | Segment::Enum { variant: key } => {
                friendly.push('.');
                friendly.push_str(key);
            }
            Segment::Seq { index } => {
                friendly.push('[');
                friendly.push_str(&index.to_string());
                friendly.push(']');
            }
            Segment::Unknown => friendly.push_str(".?"),
        }
    }

    if friendly == "MultiStateBlob" {
        "MultiStateBlob.<root>".to_string()
    } else {
        friendly
    }
}

#[cfg(test)]
mod extreme_state_version_tests {
    use super::*;
    #[test]
    fn old_layout_is_rejected_before_decoding_the_payload() {
        let bytes = bincode::options().serialize(&8u32).unwrap();
        assert!(matches!(
            deserialize_blob(bytes.as_slice()),
            Err(RestoreError::VersionMismatch {
                snapshot_version: 8,
                current_version: 9
            })
        ));
    }
}
