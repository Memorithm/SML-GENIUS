//! Numeric research arm. A single plain passage then one integer question.
//! No hidden fallback, no deployment, no rewrite of an episodic lesson.
use sml_core::tutor::hash::Digest;
use sml_tutor::episodic::{
    operations::{fit, fit_linked, NumericAnfExecutor, Selector},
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
fn replay(sel: &Selector, mut stream: impl BufRead, native: bool) -> Result<()> {
    let mut executor = if native {
        Some(NumericAnfExecutor::new()?)
    } else {
        None
    };
    let mut item = None;
    loop {
        let mut line = String::new();
        if Read::by_ref(&mut stream)
            .take(1 << 16)
            .read_line(&mut line)?
            == 0
        {
            break;
        }
        // Strip the transport delimiter only. trim_end would erase extra
        // tab-separated fields and silently admit malformed records.
        let row = line
            .strip_suffix('\n')
            .ok_or("incomplete or oversized row")?;
        let mut cols = row.strip_suffix('\r').unwrap_or(row).splitn(3, '\t');
        let (tag, key, body) = (
            cols.next(),
            cols.next(),
            cols.next().ok_or("numeric journal")?,
        );
        if body.trim().is_empty() || body.chars().any(char::is_control) {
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
                let (a, receipt) = match &mut executor {
                    Some(x) => sel.predict_anf(body, &passage, x)?,
                    None => (sel.predict(body, &passage), None),
                };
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
                if native {
                    if let Some(r) = receipt {
                        eprintln!("SML_NUMERIC_ANF_REQUEST session={session} op={op} executed=true truth2_nodes={} wide_nodes={} no_fallback=true",r.truth2_nodes,r.wide_nodes);
                    } else {
                        eprintln!("SML_NUMERIC_ANF_REQUEST session={session} op={op} executed=false truth2_nodes=0 wide_nodes=0 no_fallback=true");
                    }
                }
            }
            _ => return Err("one plain passage followed by one numeric question required".into()),
        }
    }
    if item.is_some() {
        return Err("unfinished numeric question".into());
    }
    Ok(())
}
const USAGE: &str = concat!(
    "--numeric-fit TRAIN PIN NEW | --numeric-fit-linked TRAIN PIN NEW | ",
    "--numeric-eval OPS PIN EXAM PIN | --numeric-read OPS PIN JOURNAL | ",
    "--numeric-read-pinned OPS PIN JOURNAL PIN | --numeric-read-anf OPS PIN JOURNAL PIN",
    " (optional final --checked-numbers for read/eval only)"
);

pub(super) fn run(args: &[OsString]) -> Result<()> {
    let (args, checked) = match args {
        [rest @ .., flag] if flag == "--checked-numbers" => (rest, true),
        _ => (args, false),
    };
    let load = |path: &OsString, pin: &OsString| -> Result<Selector> {
        let sel = model(path, pin)?;
        Ok(if checked {
            sel.with_checked_numbers()
        } else {
            sel
        })
    };
    match args {
        [cmd, src, pin, out]
            if !checked && (cmd == "--numeric-fit" || cmd == "--numeric-fit-linked") =>
        {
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
            let sel = load(weights, pin)?;
            let data = pinned(data, expected, 128 << 20)?;
            println!("{:?}", sel.evaluate(std::str::from_utf8(&data)?)?);
        }
        [cmd, weights, pin, file] if cmd == "--numeric-read" => {
            let journal = File::open(file)?;
            if !journal.metadata()?.is_file() {
                return Err("regular journal".into());
            }
            replay(&load(weights, pin)?, BufReader::new(journal), false)?;
        }
        [cmd, weights, pin, file, journal_pin]
            if cmd == "--numeric-read-pinned" || cmd == "--numeric-read-anf" =>
        {
            let selector = load(weights, pin)?;
            let journal = pinned(file, journal_pin, 128 << 20)?;
            replay(
                &selector,
                BufReader::new(journal.as_slice()),
                cmd == "--numeric-read-anf",
            )?;
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_line_delimiters_are_removed() {
        let data = "count?\t5 books.\t5\nsum?\t5 books. 2 books.\t7\ngap?\t5 books. 2 books.\t3\n";
        let selector = fit(data).unwrap().0;
        for bad in [
            "M\t1\t7 things.\t\nQ\t-\tcount?\n",
            "M\t1\t7 items.\nQ\t-\t  \n",
            "M\t1\t7 things.\nQ\t-\tcount?\t\n",
            "M\t1\t7 items.\nQ\t-\tcount?",
        ] {
            assert!(replay(&selector, bad.as_bytes(), false).is_err());
        }
        assert!(replay(
            &selector,
            b"M\t1\t7 things.\r\nQ\t-\tcount?\r\n".as_slice(),
            false
        )
        .is_ok());
    }
}
