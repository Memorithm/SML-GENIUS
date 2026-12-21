//! Offline research protocol. Train does not take evaluation paths. Predict
//! takes only unlabeled inputs and an exact checkpoint. Score never loads a model.
use sml_core::posit::{coupled::Mode, nli::Inference, DENSE_BYTES};
use sml_core::tutor::{
    g25::{ROWS, UNITS},
    hash::Digest,
    posit_nli::{restore, Review, BASE_BYTES, TRIAL_BYTES},
};
use std::{
    error::Error,
    fs::File,
    io::{Read, Write},
    time::Instant,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
fn read(path: &str, cap: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(cap as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > cap || bytes.is_empty() {
        return Err("empty or oversized file".into());
    }
    Ok(bytes)
}
fn save(path: &str, bytes: &[u8]) -> Result<()> {
    let mut f = File::options().create_new(true).write(true).open(path)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(())
}
fn labels(path: &str) -> Result<Vec<u8>> {
    let raw = read(path, 2_000_000)?;
    std::str::from_utf8(&raw)?
        .lines()
        .map(|l| match l {
            "0" => Ok(0),
            "1" => Ok(1),
            "2" => Ok(2),
            _ => Err("invalid label".into()),
        })
        .collect()
}
fn texts(raw: &[u8]) -> Result<Vec<(&str, &str)>> {
    let rows = std::str::from_utf8(raw)?
        .lines()
        .map(|l| {
            let (p, h) = l.split_once('\t').ok_or("missing column")?;
            if p.trim().is_empty() || h.trim().is_empty() || h.contains('\t') {
                return Err("invalid text pair");
            }
            Ok((p, h))
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if rows.is_empty() || rows.len() > 1_000_000 {
        return Err("invalid row count".into());
    }
    Ok(rows)
}
fn train(en: &str, fr: &str, base: &str, trial: &str, g25: bool) -> Result<()> {
    // The pilot requires the exact TRAIN inputs and parsed annotations from
    // the frozen split. Neither DEV nor an arbitrary source may fill a slot.
    const INPUTS: [&str; 2] = [
        "b4ba8630b87cf9f8bb1e2582dd7a126c3885f8fd5daa098f45ac8f5eb2d05bda",
        "74ab453c005a5325a5838334df6db22d588655721bca83db57a4892b2de6e03f",
    ];
    const LABELS: &str = "ed7498c2598c1dedcb11b7a342772d0aea304532e07d76f887485c45d8ceb287";
    let mut t = Inference::initial_training();
    let mut dense = if g25 {
        Some(Inference::initial_training().with_g25()?)
    } else {
        None
    };
    let mut sources = [Digest::ZERO; 2];
    for (lang, stem) in [en, fr].into_iter().enumerate() {
        let raw = read(&format!("{stem}.input"), 128 << 20)?;
        let rows = texts(&raw)?;
        let y = labels(&format!("{stem}.gold"))?;
        if rows.len() != y.len() {
            return Err("different input and label counts".into());
        }
        sources[lang] = Digest::of(&raw);
        let annotations = Digest::of(&y);
        if g25 && (sources[lang].to_hex() != INPUTS[lang] || annotations.to_hex() != LABELS) {
            return Err("unrecognized TRAIN split or annotations".into());
        }
        println!(
            "train language={lang} rows={} data={} labels_u8={}",
            rows.len(),
            sources[lang].to_hex(),
            annotations.to_hex()
        );
        for ((p, h), label) in rows.into_iter().zip(y) {
            if let Some(session) = &mut dense {
                session.teach(lang, p, h, label as usize)?;
            } else {
                t.teach(lang, p, h, label as usize)?;
            }
        }
    }
    let bytes = if let Some(session) = dense {
        let fit = session.freeze(sources, || false)?;
        println!(
            "g25 revision={} candidates={} unassigned={} reload_per_unit={ROWS} qualified=0",
            fit.revision.to_hex(),
            fit.receipts.len(),
            UNITS as usize - fit.receipts.len()
        );
        for r in fit.receipts {
            println!("g25 unit={} lesson={} batches={} labels={ROWS} learning_xors={} evidence={} object={}",
                r.unit(),r.lesson().to_hex(),r.batches(),r.vector_xors(),r.evidence().to_hex(),r.object().to_hex());
        }
        fit.bytes
    } else {
        t.freeze()?
    };
    let reference = &bytes[..BASE_BYTES];
    save(base, reference)?;
    save(trial, &bytes)?;
    println!(
        "base={} trial={} bytes={} certified=0",
        Digest::of(reference).to_hex(),
        Digest::of(&bytes).to_hex(),
        bytes.len()
    );
    for (id, model) in bytes[BASE_BYTES..].chunks_exact(DENSE_BYTES).enumerate() {
        println!("candidate={id} digest={}", Digest::of(model).to_hex());
    }
    Ok(())
}

fn predict(arm: &str, weights: &str, pin: &str, input: &str, out: &str) -> Result<()> {
    let mode = match arm {
        "off" => None,
        "observe" => Some(Mode::Observe),
        "apply" | "blind" | "shuffle" => Some(Mode::Apply),
        _ => return Err("unknown arm".into()),
    };
    let bytes = read(weights, TRIAL_BYTES)?;
    if (mode.is_none() && bytes.len() != BASE_BYTES)
        || (mode.is_some() && bytes.len() != TRIAL_BYTES)
    {
        return Err("wrong arm payload".into());
    }
    let model = restore(&bytes, Digest::from_hex(pin).ok_or("pin")?)?;
    drop(bytes);
    let raw = read(input, 128 << 20)?;
    let rows = texts(&raw)?;
    let mut predictions = Digest::of(&raw).0.to_vec();
    let mut latency = Vec::with_capacity(rows.len());
    let mut pages = [0u64; 2];
    let mut terms = 0u64;
    let mut routes = Vec::new();
    for (id, &(p, h)) in rows.iter().enumerate() {
        let p = match arm {
            "blind" => "",
            "shuffle" => rows[(id + rows.len() / 2) % rows.len()].0,
            _ => p,
        };
        let start = Instant::now();
        let r = model.predict(p, h, mode)?;
        latency.push(start.elapsed().as_nanos());
        predictions.push(r.class);
        pages[r.page as usize] += 1;
        terms += r.terms as u64;
        routes.push(r.page as u8);
    }
    latency.sort_unstable();
    save(out, &predictions)?;
    let n = rows.len();
    let peak = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let peak = peak
        .lines()
        .find(|l| l.starts_with("VmHWM:"))
        .and_then(|l| l.split_whitespace().nth(1))
        .unwrap_or("NA");
    println!("arm={arm} n={n} p50_ns={} p95_ns={} peak_kib={peak} pages={pages:?} terms={terms} routes={} prediction={}",
        latency[n/2],latency[n*95/100],Digest::of(&routes).to_hex(),Digest::of(&predictions).to_hex());
    Ok(())
}
fn score(stem: &str, outputs: &[String], binary: bool) -> Result<()> {
    let raw = read(&format!("{stem}.input"), 128 << 20)?;
    let pin = Digest::of(&raw);
    let y = labels(&format!("{stem}.gold"))?;
    if (binary && y.contains(&2)) || texts(&raw)?.len() != y.len() {
        return Err("gold length".into());
    }
    let readout = |path: &str| -> Result<Vec<u8>> {
        let bytes = read(path, 32 + y.len())?;
        if bytes.len() != 32 + y.len() || bytes[..32] != pin.0 || bytes[32..].iter().any(|&v| v > 2)
        {
            return Err("unmatched predictions".into());
        }
        Ok(bytes[32..]
            .iter()
            .map(|&v| if binary { v.min(1) } else { v })
            .collect())
    };
    let [base, shadow, apply, blind, shuffle] = outputs else {
        return Err("expected five arms".into());
    };
    let off = readout(base)?;
    if readout(shadow)? != off {
        return Err("observation changed predictions".into());
    }
    for (name, file) in [
        ("off", base),
        ("apply", apply),
        ("blind", blind),
        ("shuffle", shuffle),
    ] {
        let pred = readout(file)?;
        let review = Review::examine(&y, &off, &pred)?;
        let retention = if review.check_retention().is_ok() {
            "preserved"
        } else {
            "rejected"
        };
        let Review {
            correct,
            gains,
            losses,
            changed,
            matrix,
        } = review;
        println!("arm={name} n={} correct={correct} gains={gains} losses={losses} changed={changed} matrix={matrix:?} retention={retention} certified=0",y.len());
    }
    Ok(())
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice(){
        [cmd,en,fr,base,trial] if cmd=="train" || cmd=="train-g25"=>train(en,fr,base,trial,cmd=="train-g25"),
        [cmd,arm,file,pin,input,out] if cmd=="predict"=>predict(arm,file,pin,input,out),
        [cmd,stem,arms @ ..] if cmd=="score"||cmd=="score-binary"=>score(stem,arms,cmd=="score-binary"),
        _=>Err("train[-g25] EN_STEM FR_STEM BASE TRIAL | predict ARM FILE PIN INPUT OUTPUT | score[-binary] STEM OFF OBSERVE APPLY BLIND SHUFFLE".into())
    }
}
