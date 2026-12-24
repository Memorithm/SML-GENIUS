//! Bounded research run, never an admission or an update to active weights.
//! Fit reads TRAIN only. Predictions are created before re-examination.
use sml_core::{
    posit::{
        coupled::Mode,
        nli::{
            progressive::{Arm, Bank},
            Inference,
        },
    },
    tutor::{
        hash::Digest,
        posit_nli::{progressive::STAGES, restore, Review},
    },
};
use std::{
    collections::BTreeSet,
    error::Error,
    fs::{self, File},
    io::{Read, Write},
    path::Path,
    time::Instant,
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;
const PRIOR: &str = "ebff3676c63669a137f7c933b2013bbd1d9f396e61e34723728cfc77ace63fc7";
const BASE: &str = "ed1d70c093baa6ce749b9d7e550d3dab219d492ef955539833d6f1dbbee763bb";
const PLAN: &str = "7a13ce7aae8bca62556b967bd5771a62f284e9d522a2bd4f2fb4ca2c15dbbc1d";
const DATA: &str = include_str!("../../../../scripts/posit/corpora.sha256");
const EXTRA: &str = include_str!("../../../../scripts/posit/extra.sha256");
const STEMS: [&str; 16] = [
    "held-en",
    "held-fr",
    "xnli-en",
    "xnli-fr",
    "snli",
    "hans-lexical_overlap",
    "hans-subsequence",
    "hans-constituent",
    "fresh",
    "extra-en",
    "extra-fr",
    "diag-roles",
    "diag-polarity",
    "diag-quantity",
    "diag-condition",
    "diag-cause",
];
const ARMS: [&str; 13] = [
    "off", "pilot", "observe", "lexical", "roles", "full", "guarded", "blind", "shuffle", "64",
    "512", "4096", "12500",
];
fn read(path: impl AsRef<Path>, max: usize) -> Result<Vec<u8>> {
    if !path.as_ref().symlink_metadata()?.is_file() {
        return Err("not a regular file".into());
    }
    let mut data = Vec::new();
    File::open(path)?
        .take(max as u64 + 1)
        .read_to_end(&mut data)?;
    if data.is_empty() || data.len() > max {
        return Err("file size".into());
    }
    Ok(data)
}
fn save(path: impl AsRef<Path>, data: &[u8]) -> Result<()> {
    let mut f = File::create_new(path)?;
    f.write_all(data)?;
    f.sync_all()?;
    Ok(())
}
fn pinned(name: &str) -> Result<String> {
    let bytes = read(name, 128 << 20)?;
    let pin = Digest::of(&bytes).to_hex();
    if !DATA
        .lines()
        .chain(EXTRA.lines())
        .chain(include_str!("../../../../scripts/posit/a1.sha256").lines())
        .chain(include_str!("../../../../scripts/posit/paired.sha256").lines())
        .chain(include_str!("../../../../scripts/posit/abstention.sha256").lines())
        .chain(include_str!("../../../../scripts/posit/evidence.sha256").lines())
        .chain(include_str!("../../../../scripts/posit/diagnosis.sha256").lines())
        .any(|line| line.split_once("  ") == Some((&pin, name)))
    {
        return Err("unreviewed split".into());
    }
    Ok(String::from_utf8(bytes)?)
}
fn anchor() -> Result<Inference> {
    Ok(restore(
        &read("trial.bin", 3 << 20)?,
        Digest::from_hex(PRIOR).unwrap(),
    )?)
}
fn load(dir: &Path, count: usize, pin: Digest) -> Result<Bank> {
    let mut packs = Vec::new();
    for end in STAGES {
        if end > count {
            break;
        }
        packs.push(read(dir.join(format!("{end}.g25")), 160 << 20)?);
    }
    let bank = Bank::restore(&packs, pin)?;
    if bank.count() != count || bank.revision().to_hex() != PLAN {
        return Err("unexpected curriculum".into());
    }
    Ok(bank)
}
fn peak() -> String {
    fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .find(|l| l.starts_with("VmHWM:"))
        .and_then(|l| l.split_whitespace().nth(1))
        .unwrap_or("NA")
        .to_owned()
}

fn train(dir: &Path, workers: usize, last: usize) -> Result<()> {
    if !STAGES.contains(&last) || !(1..=8).contains(&workers) {
        return Err("invalid stage or worker count".into());
    }
    let start = Instant::now();
    let mut tutor = anchor()?.progressive_tutor();
    for (lang, stem) in ["train-en", "train-fr"].iter().enumerate() {
        let input = pinned(&format!("{stem}.input"))?;
        let labels = pinned(&format!("{stem}.gold"))?;
        if input.lines().count() != labels.lines().count() {
            return Err("training pairs".into());
        }
        for (line, y) in input.lines().zip(labels.lines()) {
            let (p, h) = line.split_once('\t').ok_or("pair")?;
            tutor.teach(lang, p, h, y.parse()?)?;
        }
    }
    let plan = tutor.freeze()?;
    if plan.revision.to_hex() != PLAN {
        return Err("TRAIN or mission revision".into());
    }
    println!(
        "plan={PLAN} workers={workers} min_support={} target={last}",
        plan.minimum_support()
    );
    fs::create_dir(dir)?;
    let mut before = 0;
    let mut previous = Digest::ZERO;
    let mut bytes = 0;
    for end in STAGES {
        let pack = plan.stage(before, end, previous, workers)?;
        let pin = Digest::of(&pack);
        bytes += pack.len();
        save(dir.join(format!("{end}.g25")), &pack)?;
        let bank = load(dir, end, pin)?;
        bank.audit_from(before)?;
        save(
            dir.join(format!("{end}.pin")),
            format!("{}\n", pin.to_hex()).as_bytes(),
        )?;
        println!("stage={end} new={} verified_basis={} reload_basis={} bytes={bytes} pin={} elapsed_ms={} peak_kib={} qualified=0 promotion=none",
            end-before,end*32897,end*32897,pin.to_hex(),start.elapsed().as_millis(),peak());
        if end == last {
            break;
        }
        previous = pin;
        before = end;
    }
    Ok(())
}

// The first 64 bytes bind the raw text and the frozen pack. One class, native
// page, then four ordered little-endian IDs (0xffff = unused) per input.
fn path(stem: &str, arm: &str) -> String {
    format!("{stem}.{arm}.ctx")
}
fn predict(dir: &Path, pin: Digest, mode: &str) -> Result<()> {
    predict_stems(dir, pin, mode, &STEMS)
}
fn predict_stems(dir: &Path, pin: Digest, mode: &str, stems: &[&str]) -> Result<()> {
    if !ARMS.contains(&mode) {
        return Err("arm".into());
    }
    let baseline = mode == "off";
    let pilot = matches!(mode, "off" | "pilot");
    let model = if baseline {
        restore(&read("base.bin", 16)?, Digest::from_hex(BASE).unwrap())?
    } else {
        anchor()?
    };
    let bank = if pilot {
        None
    } else {
        Some(load(dir, 25_000, pin)?)
    };
    let limit = mode.parse::<usize>().unwrap_or(25_000);
    let arm = match mode {
        "observe" => Arm::Observe,
        "lexical" => Arm::Lexical,
        "roles" => Arm::Roles,
        "guarded" => Arm::Guarded,
        _ => Arm::Full,
    };
    let mut visited = BTreeSet::new();
    for &stem in stems {
        let input = pinned(&format!("{stem}.input"))?;
        let rows = input
            .lines()
            .map(|l| l.split_once('\t').ok_or("input pair"))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let n = rows.len();
        let mut bytes = Digest::of(input.as_bytes()).0.to_vec();
        bytes.extend(pin.0);
        let mut times = Vec::with_capacity(n);
        let mut routes = Vec::new();
        let mut matched = 0;
        let mut selected = 0;
        for (i, &(p, h)) in rows.iter().enumerate() {
            let p = match mode {
                "blind" => "",
                "shuffle" => rows[(i + n / 2) % n].0,
                _ => p,
            };
            let t = Instant::now();
            let (class, page, units) = if let Some(b) = &bank {
                let d = model.predict_progressive(p, h, b, limit, arm)?;
                (d.class, d.page, d.units)
            } else {
                let d = model.predict(p, h, if baseline { None } else { Some(Mode::Apply) })?;
                (d.class, d.page, Vec::new())
            };
            times.push(t.elapsed().as_nanos());
            let mut ids = [u16::MAX; 4];
            for (dest, id) in ids.iter_mut().zip(&units) {
                if id.0 as usize >= limit || id.0 % 2 != page {
                    return Err("route mismatch".into());
                }
                visited.insert(id.0);
                *dest = id.0 as u16;
            }
            if units.len() > 4 {
                return Err("fanout".into());
            }
            matched += usize::from(!units.is_empty());
            selected += units.len();
            bytes.push(class);
            bytes.push(page as u8);
            for id in ids {
                bytes.extend(id.to_le_bytes());
            }
            routes.extend_from_slice(&bytes[bytes.len() - 9..]);
        }
        times.sort_unstable();
        save(path(stem, mode), &bytes)?;
        println!("predict={mode} panel={stem} n={n} matched={matched} evaluations={selected} p50_ns={} p95_ns={} routes={} trace={}",
            times[n/2],times[n*95/100],Digest::of(&routes).to_hex(),Digest::of(&bytes).to_hex());
    }
    println!("arm={mode} visited={} peak_kib={}", visited.len(), peak());
    Ok(())
}

#[path = "g25_campaign/a1.rs"]
mod a1;
#[path = "g25_campaign/abstention.rs"]
mod abstention;
#[path = "g25_campaign/evidence.rs"]
mod evidence;
#[path = "g25_campaign/individual.rs"]
mod individual;
#[path = "g25_campaign/passage.rs"]
mod passage;
#[path = "g25_campaign/qualification.rs"]
mod qualification;
#[path = "g25_campaign/relations.rs"]
mod relations;
#[path = "g25_campaign/review.rs"]
mod review;
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let parse = |s: &str| {
        Digest::from_hex(s)
            .filter(|v| *v != Digest::ZERO)
            .ok_or("invalid pin")
    };
    match args.as_slice() {
        [cmd, dir] if cmd=="train-a1"=>a1::run(Path::new(dir)),
        [cmd, dir] if cmd=="diagnose-passage"=>passage::run(Path::new(dir)),
        [cmd, dir] if cmd=="study-evidence"=>evidence::run(Path::new(dir)),
        [cmd, dir] if cmd=="study-abstention"=>abstention::run(Path::new(dir)),
        [cmd, dir] if cmd=="fit-relations"=>relations::fit(Path::new(dir)),
        [cmd, dir, pin, mode] if cmd=="test-relations"=>relations::predict(Path::new(dir),parse(pin)?,mode),
        [cmd, pin] if cmd=="review-relations"=>relations::review(parse(pin)?),
        [cmd, dir, jobs, last] if cmd == "train" => {
            train(Path::new(dir), jobs.parse()?, last.parse()?)
        }
        [cmd, dir, count, pin] if cmd == "inspect" => {
            let b = load(Path::new(dir), count.parse()?, parse(pin)?)?;
            b.audit_from(0)?;
            println!(
                "restored={} plan={} certified=0",
                b.count(),
                b.revision().to_hex()
            );
            Ok(())
        }
        [cmd, dir, bank, anchor, anchor_pin, a, a_pin, b, b_pin, exclude, exclude_pin, output] if matches!(cmd.as_str(), "qualify-independent" | "coverage-independent" | "qualify-trial") => {
            let input = qualification::Inputs {
                bank: Path::new(dir), bank_pin: parse(bank)?,
                anchor: Path::new(anchor), anchor_pin: parse(anchor_pin)?,
                panel_a: Path::new(a), panel_a_pin: parse(a_pin)?,
                panel_b: Path::new(b), panel_b_pin: parse(b_pin)?,
                exclusions: Path::new(exclude), exclusions_pin: parse(exclude_pin)?,
                output: Path::new(output), selection: None,
            };
            if cmd == "coverage-independent" { qualification::cover(input) } else { qualification::run(input, cmd == "qualify-trial") }
        }
        [cmd, dir, bank, anchor, anchor_pin, a, a_pin, b, b_pin, exclude, exclude_pin, output, select_a, select_b] if cmd == "qualify-selected" => {
            qualification::run(qualification::Inputs {
                bank: Path::new(dir), bank_pin: parse(bank)?,
                anchor: Path::new(anchor), anchor_pin: parse(anchor_pin)?,
                panel_a: Path::new(a), panel_a_pin: parse(a_pin)?,
                panel_b: Path::new(b), panel_b_pin: parse(b_pin)?,
                exclusions: Path::new(exclude), exclusions_pin: parse(exclude_pin)?,
                output: Path::new(output), selection: Some([parse(select_a)?, parse(select_b)?]),
            },false)
        }
        [cmd, dir, pin, arm] if cmd == "predict" => predict(Path::new(dir), parse(pin)?, arm),
        [cmd, dir, pin] if cmd == "mask" => individual::mask(Path::new(dir), parse(pin)?),
        [cmd, pin] if cmd == "review" => review::check(parse(pin)?),
        _ => Err(
            "train NEW_DIR WORKERS END | inspect DIR END PIN | predict DIR PIN ARM | mask DIR PIN | review PIN | fit-relations DIR | test-relations DIR PIN ARM | review-relations PIN | study-abstention DIR | study-evidence DIR | diagnose-passage DIR | train-a1 DIR | qualify-independent DIR BANK_PIN ANCHOR ANCHOR_PIN A A_PIN B B_PIN EXCLUSIONS EXCLUSIONS_PIN OUT | qualify-trial (same args, private receipt) | coverage-independent (same args, no labels) | qualify-selected (same args plus SELECT_A SELECT_B)"
                .into(),
        ),
    }
}
