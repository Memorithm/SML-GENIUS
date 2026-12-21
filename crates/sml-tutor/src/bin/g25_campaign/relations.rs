//! Reuse the quarantined bank and anchors from #1297 without mutating them.
use super::{
    anchor, load, peak, pinned, predict_stems, read, save, Digest, Instant, Path, Result, STEMS,
};
use sml_core::posit::nli::progressive::relations::Variant;
use sml_core::tutor::posit_nli::relations::Policy;
use std::collections::BTreeSet;

const BANK: &str = "6688ab5b5e21c209883cb1b9428c9af77717b9396611b9b4199dd374633ddd62";
const POLICY: &str = "relations.bin";
const PREVIOUS: [&str; 10] = [
    "off", "pilot", "64", "512", "4096", "12500", "lexical", "roles", "guarded", "full",
];
const TRIALS: [&str; 7] = [
    "shadow",
    "selection",
    "relations",
    "joint",
    "conservative",
    "blind-joint",
    "swap-joint",
];
fn generation() -> Digest {
    Digest::from_hex(BANK).unwrap()
}
fn panels() -> Vec<&'static str> {
    STEMS.into_iter().chain(["paired"]).collect()
}
pub(super) fn fit(dir: &Path) -> Result<()> {
    let start = Instant::now();
    let bank = load(dir, 25000, generation())?;
    bank.audit_from(0)?;
    let checked = start.elapsed().as_millis();
    let model = anchor()?;
    let mut coach = model.relation_tutor(&bank)?;
    for (lang, stem) in ["train-en", "train-fr"].iter().enumerate() {
        let input = pinned(&format!("{stem}.input"))?;
        let labels = pinned(&format!("{stem}.gold"))?;
        if input.lines().count() != labels.lines().count() {
            return Err("training pairs".into());
        }
        for (pair, label) in input.lines().zip(labels.lines()) {
            let (p, h) = pair.split_once('\t').ok_or("training pair")?;
            coach.teach(lang, p, h, label.parse()?)?;
        }
    }
    let bytes = coach.freeze()?;
    let pin = Digest::of(&bytes);
    save(POLICY, &bytes)?;
    let policy = Policy::restore(&bank, &read(POLICY, 2 << 20)?, pin)?;
    let (ranked, active) = policy.inventory();
    if ranked == 0 || active == 0 {
        return Err("empty fit".into());
    }
    save("relations.pin", format!("{}\n", pin.to_hex()).as_bytes())?;
    println!("restored=25000 bank={BANK} policy={} ranked={ranked} parameters_used={active} bytes={} audit_ms={checked} fit_ms={} peak_kib={} qualified=0 promotion=none",
        pin.to_hex(),bytes.len(),start.elapsed().as_millis()-checked,peak());
    Ok(())
}
fn path(name: &str, mode: &str) -> String {
    format!("{name}.{mode}.rel")
}
pub(super) fn predict(dir: &Path, pin: Digest, mode: &str) -> Result<()> {
    if PREVIOUS.contains(&mode) {
        return predict_stems(dir, generation(), mode, &panels());
    }
    let variant = match mode {
        "shadow" => Variant::Observe,
        "selection" => Variant::Selection,
        "relations" => Variant::Relations,
        "joint" | "blind-joint" | "swap-joint" => Variant::Joint,
        "conservative" => Variant::Conservative,
        _ => return Err("unknown relation arm".into()),
    };
    let model = anchor()?;
    let bank = load(dir, 25000, generation())?;
    let policy = Policy::restore(&bank, &read(POLICY, 2 << 20)?, pin)?;
    let mut visited = BTreeSet::new();
    let mut consumed = BTreeSet::new();
    let mut altered = BTreeSet::new();
    for stem in panels() {
        let input = pinned(&format!("{stem}.input"))?;
        let rows = input
            .lines()
            .map(|l| l.split_once('\t').ok_or("pair"))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let n = rows.len();
        if stem == "paired"
            && (n != 100000
                || rows
                    .chunks_exact(2)
                    .any(|p| p[0].0 != p[1].0 || p[0].1 == p[1].1))
        {
            return Err("groups".into());
        }
        let mut out = Digest::of(input.as_bytes()).0.to_vec();
        out.extend(generation().0);
        out.extend(pin.0);
        let mut times = Vec::with_capacity(n);
        let (mut direct, mut work, mut rerouted, mut active) = (0, 0, 0, 0);
        for (i, &(p, h)) in rows.iter().enumerate() {
            let p = match mode {
                "blind-joint" => "",
                "swap-joint" => rows[(i + n / 2) % n].0,
                _ => p,
            };
            let t = Instant::now();
            let d = model.predict_relations(p, h, &bank, &policy, variant)?;
            times.push(t.elapsed().as_nanos());
            if d.original.len() > 4 || d.original.len() != d.learned.len() {
                return Err("quota".into());
            }
            direct += usize::from(d.direct.is_some());
            work += d.original.len() + d.learned.len();
            rerouted += usize::from(d.learned.iter().any(|id| !d.original.contains(id)));
            active += usize::from(d.applied);
            visited.extend(d.learned.iter().map(|id| id.0));
            consumed.extend(
                if d.switched { &d.learned } else { &d.original }
                    .iter()
                    .map(|id| id.0),
            );
            altered.extend(
                d.learned
                    .iter()
                    .filter(|id| !d.original.contains(id))
                    .map(|id| id.0),
            );
            out.extend([
                d.class,
                d.page as u8,
                d.direct.unwrap_or(255),
                u8::from(d.switched),
                u8::from(d.applied),
            ]);
            for route in [d.original, d.learned] {
                let mut ids = [u16::MAX; 4];
                for (id, page) in ids.iter_mut().zip(route) {
                    if page.0 >= 25000 || page.0 % 2 != d.page {
                        return Err("route".into());
                    }
                    *id = page.0 as u16;
                }
                for id in ids {
                    out.extend(id.to_le_bytes());
                }
            }
        }
        times.sort_unstable();
        save(path(stem, mode), &out)?;
        println!("predict={mode} panel={stem} n={n} direct={direct} activated={active} rerouted={rerouted} evaluations={work} p50_ns={} p95_ns={} trace={}",
            times[n/2],times[n*95/100],Digest::of(&out).to_hex());
    }
    println!(
        "arm={mode} learned={} consumed={} new_members={} peak_kib={}",
        visited.len(),
        consumed.len(),
        altered.len(),
        peak()
    );
    Ok(())
}

#[path = "examination.rs"]
mod examination;
pub(super) fn review(pin: Digest) -> Result<()> {
    examination::check(pin)
}
