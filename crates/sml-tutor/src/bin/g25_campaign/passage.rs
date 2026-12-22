//! Blind, read-only diagnosis. Never read a class, witness or family during inference.
//! Ablate every sentence in turn. Score only after all panels have been sealed.
use super::{abstention::BANK, anchor, load, peak, pinned, save, Arm, Digest, Path, Result};
use std::{collections::BTreeSet, fmt::Write, time::Instant};

fn words(s: &str) -> BTreeSet<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

// One sentence, Jaccard on token sets. Cross-multiply to keep ties deterministic.
// Even with no overlap the first candidate is sent to the verifier, never a label.
fn retrieve(sentences: &[&str], h: &str) -> usize {
    let claim = words(h);
    let mut best = (0, 0, 1);
    for (i, s) in sentences.iter().enumerate() {
        let w = words(s);
        let hit = w.intersection(&claim).count();
        let size = (w.len() + claim.len() - hit).max(1);
        if hit * best.2 > best.1 * size {
            best = (i, hit, size);
        }
    }
    best.0
}

fn split(p: &str) -> Vec<&str> {
    // Split only at terminal punctuation followed by whitespace, never a decimal.
    let mut start = 0;
    let mut out = vec![];
    for (i, ch) in p.char_indices() {
        if matches!(ch, '.' | '?' | '!') && p[i + 1..].starts_with(char::is_whitespace) {
            out.push(p[start..=i].trim());
            start = i + 1;
        }
    }
    if !p[start..].trim().is_empty() {
        out.push(p[start..].trim());
    }
    if out.is_empty() {
        out.push(p);
    }
    out
}

type Verify<'a> = dyn Fn(&str, &str) -> Result<u8> + 'a;

fn probe(
    p: &str,
    h: &str,
    verify: &Verify<'_>,
    timing: &mut [Vec<u64>; 3],
    i: usize,
) -> Result<String> {
    let s = split(p);
    if s.len() != 3 || s.join(" ") != p {
        return Err("diagnosis requires three sentences".into());
    }
    let mut full = 0;
    let mut selected = 0;
    let mut automatic = 0;
    let mut singles = [0; 3];
    // Balance call order. Compute all three potential supplied answers, without
    // knowing which sentence is annotated. Each is a single #1297 invocation.
    for slot in 0..5 {
        let arm = (slot + i) % 5;
        let t = Instant::now();
        match arm {
            0 => full = verify(p, h)?,
            1 => {
                selected = retrieve(&s, h);
                automatic = verify(s[selected], h)?;
            }
            _ => singles[arm - 2] = verify(s[arm - 2], h)?,
        }
        timing[arm.min(2)].push(t.elapsed().as_nanos() as u64);
    }
    if automatic != singles[selected] {
        return Err("same span, different decision".into());
    }
    let [a, b, c] = singles;
    let mut row = format!("{full}{automatic}{}{a}{b}{c}", selected + 1);
    for drop in 0..3 {
        let mut left = s.clone();
        left.remove(drop);
        let index = retrieve(&left, h);
        let after = verify(left[index], h)?;
        let original = index + usize::from(index >= drop);
        if after != singles[original] {
            return Err("unstable verifier".into());
        }
        write!(
            row,
            "{}{}{}",
            verify(&left.join(" "), h)?,
            after,
            original + 1
        )?;
    }
    Ok(row)
}

fn seal(name: &str, data: &[u8], n: usize) -> Result<()> {
    save(format!("{name}.verdicts"), data)?;
    println!(
        "sealed={name} n={n} bytes={} sha256={}",
        data.len(),
        Digest::of(data).to_hex()
    );
    Ok(())
}

pub(super) fn run(dir: &Path) -> Result<()> {
    let model = anchor()?;
    let bank = load(dir, 25000, Digest::from_hex(BANK).unwrap())?;
    let verify = |p: &str, h: &str| -> Result<u8> {
        Ok(model
            .predict_progressive(p, h, &bank, 25000, Arm::Full)?
            .class)
    };
    let input = pinned("diagnosis.input")?;
    let mut timing: [Vec<u64>; 3] = Default::default();
    let mut rows = String::new();
    for (i, line) in input.lines().enumerate() {
        let (p, h) = line.split_once('\t').ok_or("pair")?;
        writeln!(rows, "{}", probe(p, h, &verify, &mut timing, i)?)?;
    }
    if rows.is_empty() {
        return Err("empty diagnosis".into());
    }
    seal("diagnosis", rows.as_bytes(), rows.lines().count())?;
    for (name, mut t) in ["full", "automatic", "single_all"].into_iter().zip(timing) {
        t.sort_unstable();
        let n = t.len();
        println!(
            "cpu={name} n={n} p50_ns={} p95_ns={}",
            t[n / 2],
            t[n * 95 / 100]
        );
    }
    let mut total = 0;
    let manifest = include_str!("../../../../../scripts/posit/previous-passage.sha256");
    for line in manifest.lines() {
        let stem = line
            .split_once("  ")
            .and_then(|v| v.1.strip_suffix(".proofs"))
            .ok_or("prior panel")?;
        let source = pinned(&format!("{stem}.input"))?;
        let mut answers = Vec::new();
        for row in source.lines() {
            let (p, h) = row.split_once('\t').ok_or("prior pair")?;
            let s = split(p);
            let one = s[retrieve(&s, h)];
            let a = verify(p, h)?;
            let b = verify(one, h)?;
            if p == one && a != b {
                return Err("unstable single sentence".into());
            }
            answers.extend([a, b]);
        }
        let n = answers.len() / 2;
        total += n;
        seal(stem, &answers, n)?;
    }
    if total != 563380 || manifest.lines().count() != 25 {
        return Err("incomplete replay".into());
    }
    println!(
        "frozen=26 history={total} peak_kib={} active=1297 weights=frozen promotion=none",
        peak()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_passages_and_matched_deletions() {
        let p = "A rate is 0.8. Éva lit. Élise chante.";
        assert_eq!(split(p), ["A rate is 0.8.", "Éva lit.", "Élise chante."]);
        let fake =
            |s: &str, _: &str| -> Result<u8> { Ok(if s.contains("Éva lit.") { 0 } else { 1 }) };
        let row = probe(p, "Éva lit.", &fake, &mut Default::default(), 0).unwrap();
        assert_eq!(row, "002101002111002");
        assert!(probe("One. Two.", "Hi", &fake, &mut Default::default(), 0).is_err());
    }
    #[test]
    fn ties_preserve_order() {
        assert_eq!(retrieve(&["Léa rit.", "Léa vit."], "Léa"), 0);
        assert_eq!(retrieve(&["Éva rit.", "Léa vit."], "Aucun"), 0);
        assert_eq!(retrieve(&["Éva rit.", "Léa vit."], "LÉA"), 1);
    }
}
