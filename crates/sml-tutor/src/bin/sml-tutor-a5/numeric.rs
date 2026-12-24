//! Numeric research arm. A single plain passage then one integer question.
//! No hidden fallback, no deployment, no rewrite of an episodic lesson.
use sml_core::tutor::hash::Digest;
use sml_tutor::episodic::{
    operations::{fit, fit_linked, Selector},
    text,
};
use std::{
    ffi::OsString,
    fs::File,
    io::{BufRead, BufReader, Read, Write},
    time::Instant,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn pinned(path: &OsString, pin: &OsString, cap: usize) -> Result<Vec<u8>> {
    if !std::fs::symlink_metadata(path)?.is_file() {
        return Err("regular input".into());
    }
    let expected = Digest::from_hex(pin.to_str().ok_or("pin")?).ok_or("pin")?;
    let mut bytes = Vec::new();
    File::open(path)?
        .take(cap as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() > cap || Digest::of(&bytes) != expected {
        return Err("numeric input identity".into());
    }
    Ok(bytes)
}
fn model(path: &OsString, pin: &OsString) -> Result<Selector> {
    let bytes = pinned(path, pin, 1 << 20)?;
    Selector::decode(&bytes, Digest::of(&bytes)).ok_or_else(|| "invalid numeric lesson".into())
}
fn replay(sel: &Selector, input: &OsString) -> Result<()> {
    let mut item = None;
    let file = File::open(input)?;
    if !file.metadata()?.is_file() {
        return Err("regular journal".into());
    }
    let mut stream = BufReader::new(file);
    loop {
        let mut line = String::new();
        if Read::by_ref(&mut stream)
            .take(1 << 16)
            .read_line(&mut line)?
            == 0
        {
            break;
        }
        if !line.ends_with('\n') {
            return Err("incomplete or oversized row".into());
        }
        let mut cols = line.trim_end().splitn(3, '\t');
        let (tag, key, body) = (
            cols.next(),
            cols.next(),
            cols.next().ok_or("numeric journal")?,
        );
        if body.is_empty() || body.chars().any(char::is_control) {
            return Err("invalid content".into());
        }
        match (tag, key) {
            (Some("M"), Some(k)) if item.is_none() => {
                item = Some((k.parse::<u64>()?, body.to_owned()))
            }
            (Some("Q"), Some("-")) => {
                let (session, passage) = item.take().ok_or("missing passage")?;
                let at = Instant::now();
                let spans = text::sentences(&passage);
                let a = sel.predict(body, &passage);
                let (bytes, op, refs, answer) = match a {
                    Some(a) => {
                        let mut answer = a.text;
                        let mut refs = Vec::new();
                        let mut bytes = 0;
                        for id in a.evidence {
                            let (lo, hi) = spans[id];
                            bytes += hi - lo;
                            refs.push(format!("{id}:{session}:{id}"));
                            answer.push_str(&format!(" [#{id}]"));
                        }
                        (bytes, a.operator, refs.join(","), answer)
                    }
                    None => (0, "abstain", String::new(), "I don't know.".into()),
                };
                println!(
                    "{}\t{}\t{bytes}\t0\t{op}\t0\t{refs}\t{answer}",
                    at.elapsed().as_nanos(),
                    spans.len()
                );
            }
            _ => return Err("one plain passage followed by one numeric question required".into()),
        }
    }
    if item.is_some() {
        return Err("unfinished numeric question".into());
    }
    Ok(())
}
pub(super) fn run(args: &[OsString]) -> Result<()> {
    match args {
        [cmd, src, pin, out] if cmd == "--numeric-fit" || cmd == "--numeric-fit-linked" => {
            let data = pinned(src, pin, 128 << 20)?;
            let text = std::str::from_utf8(&data)?;
            let (selector, counts) = if cmd == "--numeric-fit-linked" {
                fit_linked(text)
            } else {
                fit(text)
            }?;
            let weights = selector.encode();
            let sha = Digest::of(&weights);
            let mut f = File::create_new(out)?;
            f.write_all(&weights)?;
            f.sync_all()?;
            println!(
                "unique={counts:?} bytes={} sha256={} promotion=none",
                weights.len(),
                sha.to_hex()
            );
        }
        [cmd, weights, pin, data, expected] if cmd == "--numeric-eval" => {
            let sel = model(weights, pin)?;
            let data = pinned(data, expected, 128 << 20)?;
            println!("{:?}", sel.evaluate(std::str::from_utf8(&data)?)?);
        }
        [cmd, weights, pin, file] if cmd == "--numeric-read" => {
            replay(&model(weights, pin)?, file)?
        }
        _ => {
            return Err(concat!(
                "--numeric-fit TRAIN PIN NEW | --numeric-fit-linked TRAIN PIN NEW | ",
                "--numeric-eval OPS PIN EXAM PIN | --numeric-read OPS PIN JOURNAL"
            )
            .into())
        }
    }
    Ok(())
}
