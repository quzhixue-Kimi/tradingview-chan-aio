// 持久化配置 bincode 序列化/反序列化测试
use bincode::Options;
use chan_core::ChanConfig;
use chan_core::common::resolve_runtime_path;
use chan_core::config::types::main_config::RawBsType;

#[test]
fn bincode_config_roundtrip() {
    // 使用范例配置验证 bincode 可序列化/反序列化
    let cfg = ChanConfig::from_path_or_default_sample(resolve_runtime_path(
        "../test_data/chan_config.yaml",
    ))
    .expect("load sample config");
    let options = bincode::options();
    let bytes = options.serialize(&cfg).expect("serialize config");

    let mut de = bincode::de::Deserializer::from_slice(&bytes, options);
    let decoded: ChanConfig = match serde_path_to_error::deserialize(&mut de) {
        Ok(v) => v,
        Err(err) => panic!("deserialize config failed at {}: {}", err.path(), err),
    };

    assert_eq!(cfg, decoded);
}

#[test]
fn bincode_config_roundtrip_with_flat_bs_types() {
    // 验证包含扁平化 bs_type/bs_type-seg 时的 bincode 序列化稳定性
    let mut cfg = ChanConfig::from_path_or_default_sample(resolve_runtime_path(
        "../test_data/chan_config.yaml",
    ))
    .expect("load sample config");
    cfg.bs_type_flat = Some(RawBsType::Str("1,2,3a".to_string()));
    cfg.bs_type_seg_flat = Some(RawBsType::List(vec!["1p".into(), "2".into()]));

    let options = bincode::options();
    let bytes = options
        .serialize(&cfg)
        .expect("serialize config with bs_type");

    let mut de = bincode::de::Deserializer::from_slice(&bytes, options);
    let decoded: ChanConfig = match serde_path_to_error::deserialize(&mut de) {
        Ok(v) => v,
        Err(err) => panic!(
            "deserialize config with bs_type failed at {}: {}",
            err.path(),
            err
        ),
    };

    assert_eq!(cfg, decoded);
}
