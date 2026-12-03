use chan_core::{
    BarData, CMultiChan, CMultiChanBuilder, ChanConfig, ChanEngine, EngineView, common::CFreq,
};
use chrono::{TimeZone, Utc};

#[test]
fn documented_public_api_compiles() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let freq = CFreq::parse("1m")?;
    let bar = BarData::new(
        Utc.timestamp_millis_opt(1_700_000_000_000)
            .single()
            .expect("valid timestamp"),
        100.0,
        101.0,
        99.0,
        100.5,
        10.0,
    );

    let mut engine = ChanEngine::new(ChanConfig::default());
    engine.push_bar(freq, &bar)?;

    let _ctx = engine.context();
    let bsp_list = engine.get_bsp_list();
    let _with_anchors = engine.bi_bsp_infos_with_t1_anchors();
    let _seg_with_anchors = engine.seg_bsp_infos_with_t1_anchors();
    let seg_bsp_list = engine.get_seg_bsp_list();
    let _latest = engine.latest_bsp();
    let _latest_seg = engine.latest_seg_bsp();
    let _bi_count = engine.bi_bsp_count();
    let _seg_count = engine.seg_bsp_count();

    if let Some(info) = bsp_list.first() {
        let _ = engine.get_relate_bsp1(info);
        let _ = info.bi_idx();
        let _ = info.element_idx();
        let _ = info.relate_bsp1_idx();
    }

    if let Some(info) = seg_bsp_list.first() {
        let _ = engine.get_seg_relate_bsp1(info);
        let _ = info.seg_idx();
    }

    let freqs = CFreq::from_str_list("1m,5m")?;
    let mut multi: CMultiChan = CMultiChan::builder(freq)
        .with_shared_config(freqs, ChanConfig::default())
        .enable_auto_snapshot(true)
        .with_trigger_step(true)
        .with_timeline_stride(1440)
        .build()?;
    multi.push_bar(&bar)?;

    let _builder: CMultiChanBuilder = CMultiChan::builder(freq);
    let _base = multi.base_freq();
    let _freqs = multi.get_freqs();
    let _engine = multi.get_engine_by_freq(&freq);
    let _view: Option<EngineView<'_>> = multi.view(freq);
    let _views: Vec<_> = multi.iter_views().collect();

    let mut persisted = Vec::new();
    multi.persist_state(&mut persisted)?;
    let _restored = CMultiChan::restore_state(std::io::Cursor::new(persisted), None)?;

    Ok(())
}

#[test]
fn appleman_stage2_profile_loads_effective_four_parameters() {
    let config = ChanConfig::from_path(
        std::env::var_os("CHAN_STAGE2_CONFIG")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../local/appleman-stage2.toml")
            }),
    )
    .expect("native Rust profile loads");
    assert_eq!(config.global_config.max_klc_range_ratio, 100.0);
    assert!(config.bi_config.bi_allow_extreme);
    assert_eq!(config.bi_config.bi_extreme_span, 1);
    assert!(config.global_config.trigger_step);
    assert!(!config.bi_config.is_strict);
    for side in [
        &config.bs_point_config.b_conf,
        &config.bs_point_config.s_conf,
    ] {
        assert_eq!(side.divergence_rate, f64::INFINITY);
        assert_eq!(side.max_bs2_rate, 0.9999);
    }
}
