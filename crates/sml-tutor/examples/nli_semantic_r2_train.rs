//! Offline private TRAIN-only fitting and immutable checkpoint. No DEV or TEST.
use serde::Deserialize;
use sml_core::{
    posit::{
        coupled::Mode,
        nli::semantic_r2::{Ledger, RuleBank, SemanticTutor},
    },
    tutor::hash::Digest,
};
use sml_tutor::ccos::image::Image;
use std::{
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, Read, Write},
    path::Path,
};
#[derive(Deserialize)]
struct Row {
    p: String,
    h: String,
    label: u8,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<_> = std::env::args().skip(1).collect();
    if a.len() != 5 {
        return Err("IMAGE IMAGE_PIN TRAIN TRAIN_PIN CHECKPOINT".into());
    }
    let image = Image::open(
        Path::new(&a[0]),
        Digest::from_hex(&a[1]).ok_or("image pin")?,
    )?;
    let mut source = File::open(&a[2])?;
    let mut raw = Vec::new();
    source.read_to_end(&mut raw)?;
    if Digest::of(&raw).to_hex() != a[3] {
        return Err("TRAIN identity".into());
    }
    let mut tutor = SemanticTutor::default();
    let mut n = 0usize;
    let start = std::time::Instant::now();
    for l in BufReader::new(raw.as_slice()).lines() {
        let r: Row = serde_json::from_str(&l?)?;
        // Actual A26 expert evaluation sees only premise and hypothesis.
        let before = image.experts.predict(&r.p, &r.h, Some(Mode::Apply))?;
        tutor.teach(&Ledger::new(&r.p, &r.h), &before, r.label)?;
        n += 1;
        if n % 32768 == 0 {
            eprintln!(
                "SEMANTIC_R2_TRAIN rows={n} elapsed_s={:.3}",
                start.elapsed().as_secs_f64()
            );
        }
    }
    let b = tutor.freeze()?;
    let body = b.checkpoint();
    let pin = Digest::of(&body);
    let restored = RuleBank::restore(&body)?;
    if restored.checkpoint() != body {
        return Err("checkpoint round trip".into());
    }
    let mut dest = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&a[4])?;
    dest.write_all(&body)?;
    dest.sync_all()?;
    eprintln!("SEMANTIC_R2_TRAIN_COMPLETE rows={n} class_counts={:?} features={:?} checkpoint_bytes={} sha256={} elapsed_s={:.3}",b.counts(),b.sizes(),body.len(),pin.to_hex(),start.elapsed().as_secs_f64());
    Ok(())
}
