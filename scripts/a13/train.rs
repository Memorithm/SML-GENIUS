// CPU training. Optimize the normalized joint span likelihood on T and
// calibrate rejection only on D. No inference-time access to the corpus.
#![allow(dead_code)]
#[path = "../../crates/sml-tutor/src/bin/sml-tutor-a5/span13.rs"]
mod span;
use span::*;
use std::io::Write;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn sentences(s: &str) -> impl Iterator<Item = &str> {
    let mut start = 0;
    s.char_indices().filter_map(move |(i, c)| {
        let end = i + c.len_utf8();
        if end != s.len()
            && (!matches!(c, '.' | '!' | '?' | ';' | '。') || s.as_bytes()[end].is_ascii_digit())
        {
            return None;
        }
        let line = s[start..end].trim();
        start = end;
        (!line.ends_with('?') && (7..=1024).contains(&line.len())).then_some(line)
    })
}
struct Item<'a> {
    q: Query,
    s: &'a str,
    a: String,
}
fn fit(m: &mut [f32], g: &mut [f32], row: &Item<'_>, lr: f32) -> bool {
    let x = Sample::new(&row.q, row.s);
    let keys = row.a.split_whitespace().collect::<Vec<_>>();
    let normalized = norm(row.s);
    let parts = normalized.split_whitespace().collect::<Vec<_>>();
    if keys.is_empty() || keys.len() > MAX || parts.len() != x.seq.len() {
        return false;
    }
    let Some(lo) = parts.windows(keys.len()).position(|v| v == keys) else {
        return false;
    };
    let hi = lo + keys.len() - 1;
    let mut start = vec![0.; x.seq.len()];
    let mut end = start.clone();
    let adjust = |k: usize, d: f32, m: &mut [f32], g: &mut [f32]| {
        let delta = d - m[k] * 0.00002;
        g[k] += delta * delta;
        m[k] += lr * delta / g[k].sqrt()
    };
    let mut joint = Vec::new();
    for (i, j, p) in x.distribution(m) {
        let delta = if i == lo && j == hi { 1. - p } else { -p };
        start[i] += delta;
        end[j] += delta;
        if delta.abs() > 0.0001 {
            joint.push((i, j, delta))
        }
    }
    for (i, b) in x.bounds.iter().enumerate() {
        for &k in b {
            adjust(k, start[i], m, g);
            adjust(DIM + k, end[i], m, g)
        }
    }
    for (i, j, delta) in joint {
        for k in x.joint(i, j) {
            adjust(2 * DIM + k, delta, m, g)
        }
    }
    true
}
fn train(rows: &[Vec<&str>], lang: &str, buf: &mut Vec<u8>) -> Result<()> {
    let mut examples = vec![];
    let mut dev = vec![];
    let mut support = vec![];
    for row in rows.iter().filter(|v| v[0] == lang) {
        let q = Query::new(row[2]);
        let a = norm(row[4]);
        let goal = format!(" {a} ");
        let mut pos = None;
        let mut best = None;
        let mut candidates = vec![];
        for s in sentences(row[3]) {
            let positive = format!(" {} ", norm(s)).contains(&goal);
            let z = evidence(&q, s);
            if row[1] == "D" {
                candidates.push((s, z, positive));
            } else if positive {
                pos = Some(s);
                support.push((z, 1.))
            } else if best.is_none_or(|(u, _): (f32, Features)| z[1] > u) {
                best = Some((z[1], z))
            }
        }
        if row[1] == "D" {
            dev.push((q, a, candidates));
            continue;
        }
        if let Some((_, z)) = best {
            support.push((z, 0.))
        }
        if let Some(s) = pos {
            examples.push(Item { q, s, a })
        }
    }
    let mut verify = [0.; SUPPORT];
    let mut accum = [1f32; SUPPORT];
    for _ in 0..10 {
        for &(z, y) in &support {
            let delta = y - 1. / (1. + (-logit(&verify, &z)).exp());
            for i in 0..SUPPORT {
                let d = z[i] * delta - 0.00005 * verify[i];
                accum[i] += d * d;
                verify[i] += 0.18 * d / accum[i].sqrt()
            }
        }
    }
    let mut weights = vec![0.; DIM * 3];
    let mut g = vec![0.4f32; DIM * 3];
    let mut selected = vec![];
    let mut max_count = 0;
    let mut state = 72215991_u64;
    for epoch in 1..=4 {
        for i in (1..examples.len()).rev() {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            examples.swap(i, state as usize % (i + 1))
        }
        let mut fitted = 0;
        for row in &examples {
            fitted += usize::from(fit(&mut weights, &mut g, row, 0.078))
        }
        let mut hits = 0;
        for (q, a, items) in &dev {
            if let Some((s, _, _)) = items
                .iter()
                .max_by(|a, b| logit(&verify, &a.1).total_cmp(&logit(&verify, &b.1)))
            {
                if let Some((i, j, _)) = Sample::new(q, s).prediction(&weights) {
                    hits += usize::from(norm(&s[i..j]) == *a);
                }
            }
        }
        let keep = hits > max_count;
        if keep {
            max_count = hits;
            selected.clone_from(&weights)
        }
        println!(
            "{lang} epoch {epoch} fitted {fitted} support {} dev {hits}/{} keep {keep}",
            support.len(),
            dev.len()
        )
    }
    if selected.is_empty() {
        return Err("no decoder".into());
    }
    let mut measures = vec![];
    for (q, a, items) in &dev {
        let mut top = None;
        let mut negative = f32::NEG_INFINITY;
        for &(s, z, positive) in items {
            let (m, k) = q.overlap(s);
            if m < k.min(2) || 2 * m < k || m == 0 {
                continue;
            }
            let Some((i, j, p)) = Sample::new(q, s).prediction(&selected) else {
                continue;
            };
            let value = logit(&verify, &z) + 1.2 * p.max(1e-6).ln();
            if !positive {
                negative = negative.max(value)
            }
            if top.is_none_or(|(v, _): (f32, bool)| value > v) {
                top = Some((value, norm(&s[i..j]) == *a))
            }
        }
        measures.push((top, negative))
    }
    let mut choice = None;
    for step in -40..=200 {
        let t = step as f32 / 10.;
        let (mut exact, mut other, mut false_alarm) = (0i64, 0i64, 0usize);
        for &(best, neg) in &measures {
            if let Some((v, ok)) = best {
                if v >= t {
                    if ok {
                        exact += 1
                    } else {
                        other += 1
                    }
                }
            }
            false_alarm += usize::from(neg >= t)
        }
        if false_alarm * 20 <= dev.len() {
            choice = choice.max(Some((
                10 * exact - 3 * other,
                exact,
                step,
                other,
                false_alarm,
            )))
        }
    }
    let (_, exact, step, other, alarms) = choice.ok_or("no admissible cutoff")?;
    let t = step as f32 / 10.;
    println!("{lang} dev cutoff {t} exact {exact} other {other} same_article_decoy {alarms}");
    for w in selected.into_iter().chain(verify).chain([t]) {
        if !w.is_finite() || w.abs() > 1000. {
            return Err("bad weight".into());
        }
        buf.extend(w.to_le_bytes())
    }
    Ok(())
}
fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let [input, out] = args.as_slice() else {
        return Err("TRAIN_DEV.tsv NEW_OUTPUT".into());
    };
    let text = std::fs::read_to_string(input)?;
    let rows = text
        .lines()
        .map(|l| l.split('\t').collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let mut seen = std::collections::BTreeSet::new();
    for row in &rows {
        if row.len() != 5
            || !matches!(row[0], "fr" | "en")
            || !matches!(row[1], "T" | "D")
            || row[3].len() > 16000
            || !seen.insert(norm(row[2]))
        {
            return Err("bad training split".into());
        }
    }
    let mut buf = b"SML13J01".to_vec();
    for lang in ["fr", "en"] {
        train(&rows, lang, &mut buf)?
    }
    std::fs::File::create_new(out)?.write_all(&buf)?;
    Ok(())
}
