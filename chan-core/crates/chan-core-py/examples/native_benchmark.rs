use chan_core::{ChanConfig, ChanEngine};
use chan_core::domain::KLineUnit;
use chan_core::common::CFreq;
use chan_core::internal::engine::ChanEngineInternalExt;
use std::time::Instant;
fn main() {
    let n: usize = std::env::args().nth(1).unwrap_or("20000".into()).parse().unwrap();
    let mut cfg = ChanConfig::default(); cfg.global_config.trigger_step = true;
    let mut engine = ChanEngine::new(cfg); let freq = CFreq::new(60);
    let bars:Vec<_>=(0..n).map(|i| {
        let o = 100.0 + (i as f64 * 0.07).sin() * 8.0 + (i as f64 * 0.013).sin() * 3.0;
        let c = o + (i as f64 * 0.31).sin() * 0.5;
        KLineUnit::from_valid_bar(i,freq,1704067200000+i as i64*60000,o,o.max(c)+0.5,o.min(c)-0.5,c,10.0)
    }).collect();
    let start=Instant::now(); let mut counts=Vec::with_capacity(n);
    for b in &bars {
        engine.on_bar(b).unwrap();
        let ctx=engine.context(); counts.push((ctx.klcs.len(),ctx.bis.len(),ctx.segs.len(),ctx.bzs.len()));
    }
    println!("{}",serde_json::json!({"bars":n,"seconds":start.elapsed().as_secs_f64(),"final_counts":counts.last().unwrap()}));
}
