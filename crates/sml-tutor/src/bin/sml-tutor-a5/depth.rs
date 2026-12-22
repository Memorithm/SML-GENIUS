//! Optional full-key shadow tables. They never use A7's one-byte depth field.
use super::*;
use std::io::BufRead;
use std::time::Instant;

fn lines(path: &Path, mut apply: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
    let mut f = BufReader::new(File::open(path)?);
    let mut b = vec![];
    loop {
        b.clear();
        if (&mut f).take(4_194_306).read_until(b'\n', &mut b)? == 0 {
            break;
        }
        if b.pop() != Some(b'\n') || !(3..=4_194_304).contains(&b.len()) {
            return Err("invalid length or incomplete row".into());
        }
        apply(&b)?;
    }
    Ok(())
}

pub(super) fn trial(bank: &Path, train: &Path, dev: &Path) -> Result<()> {
    let pin = fs::read_to_string(bank.join("COMPLETE"))?;
    let model = Model::restore(&bank.join("counts.a5"), &pin)?;
    let start = Instant::now();
    let mut ids = Vec::new();
    let mut seen = BTreeSet::new();
    lines(train, |b| {
        let hash = Digest::of(b).0;
        if !seen.insert(hash) || seen.len() > 300_000 {
            return Err("duplicate or excess TRAIN".into());
        }
        ids.extend_from_slice(&hash);
        Ok(())
    })?;
    if seen.is_empty() || Digest::of(&ids).to_hex() != pin {
        return Err("training receipt mismatch".into());
    }
    let long = thread::scope(|s| -> Result<Vec<Table>> {
        let jobs = [256, 512, 1024].map(|d| {
            s.spawn(move || {
                let mut t = Table::new(d);
                let mut check = Vec::new();
                lines(train, |b| {
                    check.extend_from_slice(&Digest::of(b).0);
                    t.train(b);
                    Ok(())
                })
                .map_err(|e| e.to_string())?;
                Ok::<_, String>((t, check))
            })
        });
        let mut tables = Vec::new();
        for j in jobs {
            let (t, check) = j.join().map_err(|_| "fit failed")??;
            if check != ids {
                return Err("training stream changed".into());
            }
            tables.push(t);
        }
        Ok(tables)
    })?;
    eprintln!("fit {:?} docs {}", start.elapsed(), seen.len());
    let lane = Lane { short: model, long };
    println!("sha256\tevents\tbits8\tbits256\tbits512\tbits1024\thits256\thits512\thits1024");
    let mut n = 0;
    lines(dev, |b| {
        let hash = Digest::of(b);
        if !seen.insert(hash.0) {
            return Err("held-out overlap".into());
        }
        let (l, h) = lane.measure::<4, 3>(b);
        println!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            hash.to_hex(),
            b.len() - 2,
            l[0],
            l[1],
            l[2],
            l[3],
            h[0],
            h[1],
            h[2]
        );
        n += 1;
        Ok(())
    })?;
    if n == 0 {
        return Err("missing DEV".into());
    }
    eprintln!("complete {:?} docs {}", start.elapsed(), n);
    Ok(())
}
