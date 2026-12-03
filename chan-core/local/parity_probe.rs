use chan_core::{BarData, ChanConfig, ChanEngine};
use chan_core::common::CFreq;
use chrono::NaiveDateTime;
use std::{fs::File, io::{BufWriter, Write}};

fn bsp_values(points: Vec<chan_core::domain::BspInfo>) -> Vec<serde_json::Value> {
    points.into_iter().map(|p| serde_json::json!({
        "element": p.element, "klu_idx": p.klu_idx, "is_buy": p.is_buy,
        "is_segbsp": p.is_segbsp, "types": p.types,
        "relate_bsp1_element": p.relate_bsp1_element,
        "features": p.features, "is_target": p.is_target
    })).collect()
}

// Identical probe is compiled against the fixed reference and the patched engine.
// Each row contains the complete snapshot and visible BSP lists at that input bar.
#[test]
fn appleman_bar_by_bar_probe() -> Result<(), Box<dyn std::error::Error>> {
    let Some(output) = std::env::var_os("CHAN_PARITY_PATH") else { return Ok(()); };
    let fixture = std::env::var("CHAN_FIXTURE_CSV")?;
    let mut writer = BufWriter::new(File::create(output)?);
    for step in [false, true] {
        for strict in [false, true] {
            let mut config = ChanConfig::default();
            config.global_config.trigger_step = step;
            config.bi_config.is_strict = strict;
            let mut engine = ChanEngine::new(config);
            let mut reader = csv::Reader::from_path(&fixture)?;
            for (index, row) in reader.records().take(2500).enumerate() {
                let row = row?;
                let dt = NaiveDateTime::parse_from_str(&row[0], "%Y-%m-%d %H:%M:%S")?.and_utc();
                let bar = BarData::new(dt, row[1].parse()?, row[2].parse()?, row[3].parse()?, row[4].parse()?, 0.0);
                engine.push_bar(CFreq::parse("1m")?, &bar)?;
                let value = serde_json::json!({
                    "step": step, "strict": strict, "bar": index,
                    "state": engine.capture_snapshot(),
                    "bsp": bsp_values(engine.get_bsp_list()), "segbsp": bsp_values(engine.get_seg_bsp_list())
                });
                serde_json::to_writer(&mut writer, &value)?;
                writer.write_all(b"\n")?;
            }
        }
    }
    writer.flush()?;
    Ok(())
}
