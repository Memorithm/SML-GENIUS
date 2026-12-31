#[path = "dialogue.rs"]
mod dialogue;
use super::*;
use std::ffi::OsString;
const A6: &str = "8bdaf284069a88504c2ce4ff11eecdcdee3a6ed9361a5f679568ae76b029add7";
const EXTRA: [usize; 2] = [128, 256];
const WIDTH: usize = 1 << 20;
fn term(mut h: usize, w: &str) -> usize {
    for b in w.bytes() {
        h = (h.wrapping_mul(16777619) ^ usize::from(b)) & (WIDTH - 1);
    }
    h
}
fn words(s: &str) -> impl Iterator<Item = String> + '_ {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
}
fn lexical(part: &[Vec<u8>], path: &Path) -> Result<()> {
    let mut freq = vec![0u32; WIDTH];
    for b in part {
        let mut prev = 0;
        for w in words(std::str::from_utf8(b)?) {
            let key = term(1, &w);
            freq[key] += 1;
            if prev != 0 {
                freq[term(prev ^ 0x80000, &w)] += 1;
            }
            prev = key;
        }
    }
    let mut f = BufWriter::new(File::create_new(path)?);
    for n in freq {
        f.write_all(&n.to_le_bytes())?;
    }
    f.flush()?;
    Ok(())
}
fn bank(l: usize, d: usize) -> String {
    format!("{}-{d}.bank", LANGS[l])
}
fn seal(root: &Path) -> Result<String> {
    let mut s = format!("A7_V1\t{SCIENCE}\t{A6}\tTRAIN_ONLY\n");
    for l in 0..2 {
        for d in [0, 128, 256] {
            let name = bank(l, d);
            let n = if d == 0 {
                WIDTH * 4
            } else {
                10 + (19 + d) * SLOTS
            };
            s.push_str(&format!(
                "{name}\t{}\n",
                digest(&root.join(&name), n as u64)?
            ));
        }
    }
    Ok(s)
}
fn train7(manifest: &Path, stream: &Path, out: &Path) -> Result<()> {
    let (train, _, _) = input(manifest)?;
    fs::create_dir(out)?;
    let mut docs: [Vec<Vec<u8>>; 2] = [vec![], vec![]];
    visit(&train, stream, |d, b| docs[lane(d)].push(b.to_vec()))?;
    thread::scope(|s| -> Result<()> {
        let mut jobs = vec![];
        for (l, part) in docs.iter().enumerate() {
            for d in [0, 128, 256] {
                let p = out.join(bank(l, d));
                jobs.push(s.spawn(move || {
                    if d == 0 {
                        return lexical(part, &p).map_err(|e| e.to_string());
                    }
                    let mut t = Table::new(d);
                    for b in part {
                        t.train(b);
                    }
                    t.save(&p, l).map_err(|e| e.to_string())
                }));
            }
        }
        for j in jobs {
            j.join().map_err(|_| "A7 training failed")??;
        }
        Ok(())
    })?;
    let s = seal(out)?;
    File::create_new(out.join("COMPLETE"))?.write_all(s.as_bytes())?;
    println!("A7_COMPLETE {}", Digest::of(s.as_bytes()).to_hex());
    Ok(())
}
#[path = "depth.rs"]
mod depth;
#[path = "numeric.rs"]
mod numeric;
pub(crate) fn cli(a: &[OsString]) -> Result<()> {
    if a.first()
        .is_some_and(|s| s.to_string_lossy().starts_with("--numeric-"))
    {
        return numeric::run(a);
    }
    if a.first().is_some_and(|s| s == "--g25-read") {
        return dialogue::a8::native::g25(&a[1..]);
    }
    if a.first().is_some_and(|s| s == "--a26-nir-read") {
        return dialogue::a8::native::nir_read(&a[1..], false);
    }
    if a.first().is_some_and(|s| s == "--episodic-nir-probe") {
        return dialogue::a8::native::nir_read(&a[1..], true);
    }
    if a.first().is_some_and(|s| s == "--a26-semantic-r2-eval") {
        return dialogue::a8::native::semantic_r2_eval(&a[1..]);
    }
    if a.first().is_some_and(|s| s == "--a26-read") {
        return dialogue::a8::native::a26(&a[1..]);
    }
    if a.first().is_some_and(|s| s == "--a27-candidate-read") {
        return dialogue::a8::native::candidate(&a[1..]);
    }
    if a.first().is_some_and(|s| s == "--a27-r3-read") {
        return dialogue::a8::native::r3(&a[1..], false);
    }
    if a.first().is_some_and(|s| s == "--episodic-r3-probe") {
        return dialogue::a8::native::r3(&a[1..], true);
    }
    if a.first().is_some_and(|s| s == "--memory-snapshot-build") {
        return dialogue::a8::native::memory_build(&a[1..]);
    }
    if let Some(mode @ ("--a27-memory-query" | "--episodic-memory-probe")) =
        a.first().and_then(|s| s.to_str())
    {
        return dialogue::a8::native::memory_query(&a[1..], mode == "--episodic-memory-probe");
    }
    if a.first().is_some_and(|s| s == "--a27-read") {
        return dialogue::a8::native::a27(&a[1..]);
    }
    if let Some(mode @ ("--episodic-read" | "--supervised-read")) =
        a.first().and_then(|s| s.to_str())
    {
        return dialogue::a8::native::episodic(&a[1..], mode == "--supervised-read");
    }
    if a.first().is_some_and(|s| s == "--a26-residual-read") {
        return dialogue::a8::native::replay_residual(&a[1..]);
    }
    if let Some(flag @ ("--a24-read" | "--a25-read" | "--a26-baseline-read")) =
        a.first().and_then(|s| s.to_str())
    {
        return dialogue::a8::native::replay(flag, &a[1..]);
    }
    if a.first().is_some_and(|s| s == "--a23-read") {
        return dialogue::a8::native::run(&a[1..]);
    }
    match a {
        [f, b, t, d] if f == "--a11-depth" => depth::trial(b.as_ref(), t.as_ref(), d.as_ref()),
        [f, m, r, x, w, b, n, z, pin, weights, selector, decoder, size, d]
            if matches!(
                f.to_str(),
                Some(
                    "--a13-chat"
                        | "--a13-bench"
                        | "--a13-flex-chat"
                        | "--a14-chat"
                        | "--a14-bench"
                        | "--a14-wide-chat"
                        | "--a14-wide-bench"
                        | "--a15-bench"
                        | "--a15-chat"
                        | "--a15-wide-bench"
                        | "--a15-wide-chat"
                        | "--a15-support-bench"
                        | "--a16-chat"
                        | "--a16-bench"
                        | "--a16-plan-bench"
                        | "--a16-plan-chat"
                        | "--a16-verify-bench"
                        | "--a16-verify-chat"
                        | "--a17-chat"
                        | "--a17-bench"
                        | "--a17-pair-chat"
                        | "--a17-pair-bench"
                        | "--a17-read-chat"
                        | "--a17-read-bench"
                        | "--a17-audit-bench"
                        | "--a22-chat"
                        | "--a22-bench"
                        | "--a22-revision-chat"
                        | "--a22-revision-bench"
                        | "--a21-chat"
                        | "--a21-bench"
                        | "--a21-link-chat"
                        | "--a21-link-bench"
                        | "--a20-state-chat"
                        | "--a20-state-bench"
                        | "--a20-chat"
                        | "--a20-bench"
                        | "--a19-recap-chat"
                        | "--a19-recap-bench"
                        | "--a19-forms-chat"
                        | "--a19-forms-bench"
                        | "--a19-chat"
                        | "--a19-bench"
                        | "--a18-bench"
                        | "--a18-chat"
                        | "--a18-guard-chat"
                        | "--a18-guard-bench"
                )
            ) =>
        {
            let size = size.to_str().ok_or("size")?.parse::<usize>()?;
            dialogue::a8::run(
                m.as_ref(),
                r.as_ref(),
                x.as_ref(),
                w,
                d.as_ref(),
                Some((
                    b.as_ref(),
                    n.as_ref(),
                    f.to_str().is_some_and(|s| s.ends_with("-bench")),
                )),
                Some(dialogue::a8::Config {
                    base: z.as_ref(),
                    pin: pin.to_str().ok_or("invalid pin")?,
                    selector: Some(selector.as_ref()),
                    decoder: Some((
                        decoder.as_ref(),
                        match f.to_str() {
                            Some("--a14-chat" | "--a14-bench") => dialogue::a8::Mode::A14,
                            Some("--a14-wide-chat" | "--a14-wide-bench") => {
                                dialogue::a8::Mode::A14Wide
                            }
                            Some("--a15-chat" | "--a15-bench") => dialogue::a8::Mode::A15,
                            Some("--a15-wide-chat" | "--a15-wide-bench") => {
                                dialogue::a8::Mode::A15Wide
                            }
                            Some("--a19-recap-chat" | "--a19-recap-bench") => {
                                dialogue::a8::Mode::A19Recap
                            }
                            Some("--a19-forms-chat" | "--a19-forms-bench") => {
                                dialogue::a8::Mode::A19Forms
                            }
                            Some("--a19-chat" | "--a19-bench") => dialogue::a8::Mode::A19,
                            Some("--a20-state-chat" | "--a20-state-bench") => {
                                dialogue::a8::Mode::A20State
                            }
                            Some("--a21-link-chat" | "--a21-link-bench") => {
                                dialogue::a8::Mode::A21Link
                            }
                            Some("--a22-revision-chat" | "--a22-revision-bench") => {
                                dialogue::a8::Mode::A22Revision
                            }
                            Some("--a22-chat" | "--a22-bench") => dialogue::a8::Mode::A22,
                            Some("--a21-chat" | "--a21-bench") => dialogue::a8::Mode::A21,
                            Some("--a20-chat" | "--a20-bench") => dialogue::a8::Mode::A20,
                            Some("--a18-chat" | "--a18-bench") => dialogue::a8::Mode::A18,
                            Some("--a18-guard-chat" | "--a18-guard-bench") => {
                                dialogue::a8::Mode::Guard18
                            }
                            Some("--a17-chat" | "--a17-bench") => dialogue::a8::Mode::A17,
                            Some("--a17-pair-chat" | "--a17-pair-bench") => {
                                dialogue::a8::Mode::Pair17
                            }
                            Some("--a17-read-chat" | "--a17-read-bench") => {
                                dialogue::a8::Mode::Read17
                            }
                            Some("--a17-audit-bench") => dialogue::a8::Mode::Audit17,
                            Some("--a16-chat" | "--a16-bench") => dialogue::a8::Mode::A16,
                            Some("--a16-plan-chat" | "--a16-plan-bench") => {
                                dialogue::a8::Mode::Plan
                            }
                            Some("--a16-verify-chat" | "--a16-verify-bench") => {
                                dialogue::a8::Mode::Verify
                            }
                            Some("--a15-support-bench") => dialogue::a8::Mode::Support,
                            Some("--a13-flex-chat") => dialogue::a8::Mode::Flex,
                            _ => dialogue::a8::Mode::A13,
                        },
                    )),
                    generation: Some((weights.as_ref(), size)),
                }),
            )
        }
        [f, m, r, x, w, b, n, z, pin, weights, selector, size, d]
            if f == "--a12-chat" || f == "--a12-bench" =>
        {
            let size = size.to_str().ok_or("size")?.parse::<usize>()?;
            dialogue::a8::run(
                m.as_ref(),
                r.as_ref(),
                x.as_ref(),
                w,
                d.as_ref(),
                Some((b.as_ref(), n.as_ref(), f == "--a12-bench")),
                Some(dialogue::a8::Config {
                    base: z.as_ref(),
                    pin: pin.to_str().ok_or("invalid pin")?,
                    selector: Some(selector.as_ref()),
                    decoder: None,
                    generation: Some((weights.as_ref(), size)),
                }),
            )
        }
        [f, m, r, x, w, b, n, z, pin, weights, size, d]
            if f == "--a11-chat" || f == "--a11-bench" =>
        {
            let size = size.to_str().ok_or("size")?.parse::<usize>()?;
            dialogue::a8::run(
                m.as_ref(),
                r.as_ref(),
                x.as_ref(),
                w,
                d.as_ref(),
                Some((b.as_ref(), n.as_ref(), f == "--a11-bench")),
                Some(dialogue::a8::Config {
                    base: z.as_ref(),
                    pin: pin.to_str().ok_or("invalid pin")?,
                    selector: None,
                    decoder: None,
                    generation: Some((weights.as_ref(), size)),
                }),
            )
        }
        [f, m, r, x, w, b, n, z, pin, d] if f == "--a10-chat" || f == "--a10-bench" => {
            dialogue::a8::run(
                m.as_ref(),
                r.as_ref(),
                x.as_ref(),
                w,
                d.as_ref(),
                Some((b.as_ref(), n.as_ref(), f == "--a10-bench")),
                Some(dialogue::a8::Config {
                    base: z.as_ref(),
                    pin: pin.to_str().ok_or("invalid pin")?,
                    selector: None,
                    decoder: None,
                    generation: None,
                }),
            )
        }
        [f, m, r, x, w, b, n, d] if f == "--a9-chat" || f == "--a9-bench" => dialogue::a8::run(
            m.as_ref(),
            r.as_ref(),
            x.as_ref(),
            w,
            d.as_ref(),
            Some((b.as_ref(), n.as_ref(), f == "--a9-bench")),
            None,
        ),
        [f, m, r, x, w, d] if f == "--a8-chat" => {
            dialogue::a8::chat8(m.as_ref(), r.as_ref(), x.as_ref(), w, d.as_ref())
        }
        [f, m, s, o] if f == "--a8-fit" => fit8(m.as_ref(), s.as_ref(), o.as_ref()),
        [f, m, r, x, d, o] if f == "--a8-score" => {
            verify8(x.as_ref())?;
            evaluate7(m.as_ref(), r.as_ref(), x.as_ref(), d.as_ref(), o.as_ref())
        }
        [f, m, r, x, w] if f == "--a7-bench" => {
            dialogue::bench(m.as_ref(), r.as_ref(), x.as_ref(), w)
        }
        [f, m, r, x, w, d] if f == "--a7-chat" => {
            dialogue::chat(m.as_ref(), r.as_ref(), x.as_ref(), w, d.as_ref())
        }
        [f, m, r, x, d, o] if f == "--a7-score" => {
            evaluate7(m.as_ref(), r.as_ref(), x.as_ref(), d.as_ref(), o.as_ref())
        }
        [f, m, s, o] if f == "--a7-fit" => train7(m.as_ref(), s.as_ref(), o.as_ref()),
        _ => Err("invalid A7 options".into()),
    }
}
fn load7(m: &Path, r: &Path, x: &Path) -> Result<[Lane; 2]> {
    let (_, _, id) = input(m)?;
    verify(r, id, A6)?;
    let s = seal(x)?;
    if fs::read_to_string(x.join("COMPLETE"))? != s
        || Digest::of(s.as_bytes()).to_hex()
            != "5c5215f12162ebe9e4a41d0fec4301ce0c03a06d4d47d16823b8efa8625c062a"
    {
        return Err("invalid A7 weights".into());
    }
    let mut lanes = [Lane::load(r, 0)?, Lane::load(r, 1)?];
    for (l, model) in lanes.iter_mut().enumerate() {
        for d in EXTRA {
            model.long.push(Table::restore(&x.join(bank(l, d)), d, l)?);
        }
    }
    Ok(lanes)
}
fn evaluate7(m: &Path, r: &Path, x: &Path, devdir: &Path, out: &Path) -> Result<()> {
    let (_, dev, _) = input(m)?;
    let lanes = load7(m, r, x)?;
    let mut f = BufWriter::new(File::create_new(out)?);
    writeln!(f,"language\tcohort\tsha256\tevents\tmix_64\tmix_128\tmix_256\thits128_fr\thits256_fr\thits128_en\thits256_en")?;
    for (i, d) in dev.iter().enumerate() {
        let name = d.id.to_hex();
        let path = devdir.join(format!("{name}.md"));
        let md = fs::symlink_metadata(&path)?;
        if !md.is_file() || md.len() != d.len as u64 {
            return Err("invalid DEV file".into());
        }
        let b = checked(d, File::open(path)?)?;
        let n = b.len() - 2;
        let (a, h) = lanes[0].measure::<6, 5>(&b);
        let (c, k) = lanes[1].measure::<6, 5>(&b);
        let cohort = if i < 83 { "pilot" } else { "extra" };
        write!(f, "{}\t{cohort}\t{name}\t{n}", d.lang)?;
        for j in 3..6 {
            write!(f, "\t{:.12}", mixture(a[j], c[j]) / n as f64)?;
        }
        writeln!(f, "\t{}\t{}\t{}\t{}", h[3], h[4], k[3], k[4])?;
    }
    f.flush()?;
    Ok(())
}
// A8 adds document-frequency weights for ordered triples, independently
// of the fixed A7 byte model. One vote per hash bucket per document.
fn triple(w: &[String]) -> usize {
    term(term(term(17, &w[0]) ^ 31, &w[1]) ^ 97, &w[2])
}
fn fit8(m: &Path, s: &Path, out: &Path) -> Result<()> {
    train7(m, s, out)?;
    let (docs, _, _) = input(m)?;
    let mut df = vec![0u32; WIDTH];
    let mut last = vec![0u32; WIDTH];
    let mut seq = 0u32;
    visit(&docs, s, |_, b| {
        seq += 1;
        let w = words(&String::from_utf8_lossy(b)).collect::<Vec<_>>();
        for t in w.windows(3) {
            let k = triple(t);
            if last[k] != seq {
                df[k] += 1;
                last[k] = seq;
            }
        }
    })?;
    let p = out.join("triples.df");
    let mut f = BufWriter::new(File::create_new(&p)?);
    for n in df {
        f.write_all(&n.to_le_bytes())?;
    }
    f.flush()?;
    let id = digest(&p, 4 * WIDTH as u64)?;
    File::create_new(out.join("A8_COMPLETE"))?.write_all(id.as_bytes())?;
    println!("A8_COMPLETE {id}");
    Ok(())
}
fn verify8(x: &Path) -> Result<()> {
    let id = digest(&x.join("triples.df"), 4 * WIDTH as u64)?;
    if id != "f59ca0decb8ec4e9ad109524f2645d2e49e8d119f29586af35886ecac81af170"
        || fs::read_to_string(x.join("A8_COMPLETE"))? != id
    {
        return Err("invalid phrase bank".into());
    }
    Ok(())
}
