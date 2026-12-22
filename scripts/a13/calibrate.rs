// Rarity weights from training only. Calibrate on random disjoint article
// groups from DEV. Never use questions from the evaluation sets here.
#![allow(dead_code)]
#[path = "../../crates/sml-tutor/src/bin/sml-tutor-a5/span13.rs"]
mod span;
use span::*;
use std::collections::BTreeSet;
use std::io::Write;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let [src, out] = args.as_slice() else {
        return Err("training TSV NEW_FILE".into());
    };
    let data = std::fs::read_to_string(src)?;
    let mut bytes = b"SML13F01".to_vec();
    for lang in ["fr", "en"] {
        let mut seen = BTreeSet::new();
        let mut freq = vec![0u32; VOCAB];
        let mut dev = vec![];
        for line in data.lines() {
            let cols = line.split('\t').collect::<Vec<_>>();
            let [l, set, q, doc, _] = cols.as_slice() else {
                return Err("invalid TSV".into());
            };
            if !matches!(*set, "T" | "D") {
                return Err("held out".into());
            }
            if *l != lang {
                continue;
            }
            if *set == "D" {
                dev.push((Query::new(q), *doc));
                continue;
            }
            if !seen.insert(*doc) {
                continue;
            }
            for k in norm(doc)
                .split_whitespace()
                .map(|w| hash(stem(w)) as usize % VOCAB)
                .collect::<BTreeSet<_>>()
            {
                freq[k] += 1
            }
        }
        if dev.len() < 100 || seen.is_empty() {
            return Err("too little data".into());
        }
        let idf = freq
            .into_iter()
            .map(|n| (((seen.len() + 1) as f32 / (n + 1) as f32).ln() - 1.).clamp(0.25, 8.))
            .collect();
        let mut model = Specificity { idf, cutoff: 0. };
        let mut gaps = vec![];
        let mut state = 22143931u64;
        for (q, doc) in &dev {
            for _ in 0..if lang == "fr" { 35 } else { 2 } {
                let mut top = 0f32;
                for _ in 0..5 {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    let other = dev[state as usize % dev.len()].1;
                    if other != *doc {
                        top = top.max(model.alignment(q, other).0)
                    }
                }
                gaps.push(top)
            }
        }
        gaps.sort_by(f32::total_cmp);
        // DEV includes adjacent paragraphs of the same article. Use a high
        // quantile as a conservative cue, while reporting the actual removal rate.
        model.cutoff = gaps[98 * gaps.len() / 100];
        println!(
            "{lang} documents {} groups {} p95 {} p98 {} p99 {} p999 {}",
            seen.len(),
            gaps.len(),
            gaps[95 * gaps.len() / 100],
            model.cutoff,
            gaps[99 * gaps.len() / 100],
            gaps[999 * gaps.len() / 1000]
        );
        for w in model.idf.into_iter().chain([model.cutoff]) {
            bytes.extend(w.to_le_bytes())
        }
    }
    std::fs::File::create_new(out)?.write_all(&bytes)?;
    Ok(())
}
