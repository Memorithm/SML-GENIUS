//! Offline A1. Fit and reload before opening any examination text.
use super::{anchor, load, peak, pinned, read, save, Arm, Digest, Instant, Path, Result};
use sml_core::tutor::posit_nli::a1::A1;
const MANIFEST: &str = include_str!("../../../../../scripts/posit/a1.sha256");
const HISTORY: &str = include_str!("../../../../../scripts/posit/previous-passage.sha256");

fn print_time(stem: &str, mut times: Vec<u128>, arm: &str) {
    times.sort_unstable();
    let n = times.len();
    println!(
        "timing={stem} arm={arm} n={n} p50_ns={} p95_ns={}",
        times[n / 2],
        times[n * 95 / 100]
    );
}

pub(super) fn run(dir: &Path) -> Result<()> {
    let bank = load(
        dir,
        25000,
        Digest::from_hex(super::abstention::BANK).unwrap(),
    )?;
    bank.audit_from(0)?;
    let model = anchor()?;
    let source = Digest::of(MANIFEST.as_bytes());
    let start = Instant::now();
    let mut tutor = model.a1_tutor(&bank)?;
    let input = [pinned("a1-train-en.input")?, pinned("a1-train-fr.input")?];
    let gold = [pinned("a1-train-en.gold")?, pinned("a1-train-fr.gold")?];
    let mut rows = input.each_ref().map(|x| x.lines());
    let mut labels = gold.each_ref().map(|x| x.lines());
    for i in 0..50000 {
        for j in [i % 2, 1 - i % 2] {
            let (p, h) = rows[j]
                .next()
                .ok_or("short training input")?
                .split_once('\t')
                .ok_or("training columns")?;
            tutor.teach(j, p, h, labels[j].next().ok_or("training label")?.parse()?)?;
        }
        if (i + 1) % 10000 == 0 {
            println!(
                "encoded={} elapsed_ms={}",
                (i + 1) * 2,
                start.elapsed().as_millis()
            );
        }
    }
    if rows
        .iter_mut()
        .chain(labels.iter_mut())
        .any(|x| x.next().is_some())
    {
        return Err("extra training rows".into());
    }
    let bytes = tutor.freeze(source)?.checkpoint();
    let pin = Digest::of(&bytes);
    save("a1.bin", &bytes)?;
    let head = A1::restore(&bank, source, &read("a1.bin", 2 << 20)?, pin)?;
    if head.checkpoint() != bytes {
        return Err("reload".into());
    }
    println!("fit=a1 en=50000 fr=50000 epochs=4 active_rows={} bytes={} pin={} source={} fit_ms={} peak_kib={}",head.active(),bytes.len(),pin.to_hex(),source.to_hex(),start.elapsed().as_millis(),peak());
    let previous = HISTORY.lines().map(|line| {
        line.split_once("  ")
            .unwrap()
            .1
            .strip_suffix(".proofs")
            .unwrap()
    });
    let mut total = 0;
    for stem in ["a1-wanli-en", "a1-wanli-fr", "diagnosis"]
        .into_iter()
        .chain(previous)
    {
        let input = pinned(&format!("{stem}.input"))?;
        let mut out = Vec::new();
        let mut base = Vec::new();
        let mut trial = Vec::new();
        for (i, pair) in input.lines().enumerate() {
            let (p, h) = pair.split_once('\t').ok_or("test columns")?;
            let off = || {
                let now = Instant::now();
                let d = model.predict_progressive(p, h, &bank, 25000, Arm::Full)?;
                Ok::<_, &'static str>((d, now.elapsed().as_nanos()))
            };
            let on = || {
                let now = Instant::now();
                let v = model.predict_a1(p, h, &bank, Some(&head))?;
                Ok::<_, &'static str>((v, now.elapsed().as_nanos()))
            };
            let ((r, t), ((same, y), u)) = if i % 2 == 0 {
                (off()?, on()?)
            } else {
                let v = on()?;
                (off()?, v)
            };
            if r.class != same.class || r.page != same.page || r.units != same.units {
                return Err("reference or routing drift".into());
            }
            base.push(t);
            trial.push(u);
            out.extend([r.class, y]);
        }
        let n = base.len();
        if n == 0 {
            return Err("empty panel".into());
        }
        save(format!("{stem}.a1"), &out)?;
        println!("sealed={stem} n={n} sha256={}", Digest::of(&out).to_hex());
        print_time(stem, base, "full");
        print_time(stem, trial, "a1");
        total += n;
    }
    if total != 565470 {
        return Err("panel size".into());
    }
    println!(
        "frozen=28 pairs={total} peak_kib={} active=1297 weights=frozen promotion=none",
        peak()
    );
    Ok(())
}
