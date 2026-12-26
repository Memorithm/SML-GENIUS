//! Optional A10. Candidate generation is shared with A9. All paths use the
//! same passage budget. Sentence selection is extractive, never a truth test.
use super::*;
#[path = "vector.rs"]
mod vector;
use vector::*;
type Projection = [f64; DIM];
struct Bank {
    bytes: Vec<u8>,
}
pub(crate) struct Reader {
    banks: [Bank; 2],
}
fn dot(a: &Projection, b: &Projection) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
impl Bank {
    fn cost(&self, s: &str) -> f64 {
        let b = s.as_bytes();
        let total = b
            .windows(3)
            .map(|x| {
                let p = (usize::from(x[0]) << 16) + (usize::from(x[1]) << 8) + usize::from(x[2]);
                u64::from(self.bytes[40 + p])
            })
            .sum::<u64>();
        total as f64 / (8. * b.len().saturating_sub(2).max(1) as f64)
    }
    fn embed(&self, s: &str) -> Projection {
        let mut sum = [0.; DIM];
        for w in words(s).filter(|w| informative(w)).take(80) {
            let i = 40 + TRI + index(key(&w)) * DIM;
            for (x, &c) in sum.iter_mut().zip(&self.bytes[i..i + DIM]) {
                *x += f64::from(c as i8);
            }
        }
        let norm = dot(&sum, &sum).sqrt().max(1.);
        for x in &mut sum {
            *x /= norm
        }
        sum
    }
}
pub(crate) struct Output {
    pub(crate) ids: Vec<u64>,
    pub(super) no_vector: Vec<u64>,
    pub(super) no_cost: Vec<u64>,
    pub(super) plain: String,
    pub(crate) text: String,
}
impl Reader {
    pub(crate) fn load(root: &Path, pin: &str) -> Result<Self> {
        let mut seal = String::new();
        let mut read = |name: &str| -> Result<Bank> {
            let p = root.join(name);
            if fs::metadata(&p)?.len() != (40 + TRI + N * DIM) as u64 {
                return Err("bad A10 size".into());
            }
            let b = fs::read(p)?;
            if b.len() != 40 + TRI + N * DIM || &b[..8] != b"SML10V01" {
                return Err("bad A10 format".into());
            }
            seal.push_str(&Digest::of(&b).to_hex());
            Ok(Bank { bytes: b })
        };
        let banks = [read("fr.bin")?, read("en.bin")?];
        if Digest::of(seal.as_bytes()).to_hex() != pin {
            return Err("A10 weight pin mismatch".into());
        }
        Ok(Self { banks })
    }
    pub(crate) fn related(&self, x: &Index, q: &str) {
        let bank = if self.banks[1].cost(suffix(q)) < self.banks[0].cost(suffix(q)) {
            &self.banks[1]
        } else {
            &self.banks[0]
        };
        let query = bank.embed(q);
        let mut scores = x
            .docs
            .iter()
            .rev()
            .take(2048)
            .map(|(&id, doc)| (id, dot(&query, &bank.embed(&doc.text))))
            .filter(|(_, sim)| *sim > 0.)
            .collect::<Vec<_>>();
        scores.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (id, sim) in scores.into_iter().take(5) {
            println!("{id} {sim:.4} {}", x.docs[&id].text);
        }
        println!(".");
    }
    pub(crate) fn run(&self, x: &Index, q: &str, ids: &[u64]) -> Output {
        self.run_inner(x, q, ids, None)
    }
    /// A separately reviewed residual can affect ranking, never overwrite the
    /// parent bank. Zero strength takes the exact legacy execution path.
    pub(crate) fn run_residual(
        &self,
        other: &Reader,
        strength: u16,
        x: &Index,
        q: &str,
        ids: &[u64],
    ) -> Output {
        if strength == 0 {
            return self.run(x, q, ids);
        }
        self.run_inner(x, q, ids, Some((other, f64::from(strength) / 1000., None)))
    }
    /// Only the parent-selected language may use a one-language addition.
    /// A question routed to the preserved opposite bank is byte-for-byte OFF.
    pub(crate) fn run_single_residual(
        &self,
        other: &Reader,
        strength: u16,
        lane: usize,
        x: &Index,
        q: &str,
        ids: &[u64],
    ) -> Output {
        let local = suffix(q);
        let selected = usize::from(self.banks[1].cost(local) < self.banks[0].cost(local));
        if strength == 0 || selected != lane {
            return self.run(x, q, ids);
        }
        self.run_inner(
            x,
            q,
            ids,
            Some((other, f64::from(strength) / 1000., Some(lane))),
        )
    }
    fn run_inner(
        &self,
        x: &Index,
        q: &str,
        ids: &[u64],
        residual: Option<(&Reader, f64, Option<usize>)>,
    ) -> Output {
        let local = suffix(q);
        let bank = if self.banks[1].cost(local) < self.banks[0].cost(local) {
            &self.banks[1]
        } else {
            &self.banks[0]
        };
        let t = focus(q);
        let query = bank.embed(&t.join(" "));
        let residual = residual.map(|(other, w, lane)| {
            let index = lane.unwrap_or_else(|| {
                usize::from(other.banks[1].cost(local) < other.banks[0].cost(local))
            });
            let b = &other.banks[index];
            (b, b.embed(&t.join(" ")), w)
        });
        let mut scores = Vec::new();
        for (rank, &id) in ids.iter().enumerate() {
            let s = &x.docs[&id].text;
            let tf = overlap(&t, s);
            let personal = if user_message(s) { 0.32 } else { 0. };
            let base = -0.16 * rank as f64 + 0.35 * tf as f64 + personal;
            let semantic = 1.6 * dot(&query, &bank.embed(s));
            let lm = -0.09 * bank.cost(s);
            let (semantic, lm) = match residual.as_ref() {
                None => (semantic, lm),
                Some((b, q, w)) => (
                    (1. - w) * semantic + w * 1.6 * dot(q, &b.embed(s)),
                    (1. - w) * lm + w * (-0.09 * b.cost(s)),
                ),
            };
            scores.push((id, [base + semantic + lm, base + lm, base + semantic]));
        }
        let order = |column: usize| {
            let mut v = scores.clone();
            v.sort_by(|a, b| b.1[column].total_cmp(&a.1[column]));
            v.into_iter().map(|(id, _)| id).collect::<Vec<_>>()
        };
        let ranked = order(0);
        Output {
            plain: synthesize(x, q, &t, ids),
            text: synthesize(x, q, &t, &ranked),
            ids: ranked,
            no_vector: order(1),
            no_cost: order(2),
        }
    }
}
pub(crate) fn protect<'a>(baseline: &'a str, candidate: &'a str) -> &'a str {
    if baseline == "Je ne sais pas." || candidate == "Je ne sais pas." {
        baseline
    } else {
        candidate
    }
}
fn focus(q: &str) -> Vec<String> {
    let all = keywords(q);
    let focus = all
        .iter()
        .filter(|w| {
            !matches!(
                w.as_str(),
                "dernière"
                    | "dernier"
                    | "premier"
                    | "première"
                    | "actuelle"
                    | "actuel"
                    | "actuellement"
                    | "maintenant"
                    | "first"
                    | "latest"
                    | "currently"
                    | "current"
                    | "last"
                    | "now"
                    | "previous"
                    | "originally"
            )
        })
        .cloned()
        .collect::<Vec<_>>();
    if focus.len() >= 2 {
        focus
    } else {
        all
    }
}
fn user_message(s: &str) -> bool {
    s.split_whitespace().nth(3) == Some("user")
}
fn overlap(keys: &[String], s: &str) -> usize {
    let bag = words(s).collect::<BTreeSet<_>>();
    keys.iter()
        .filter(|w| bag.contains(*w) || variants(w).iter().any(|v| bag.contains(v)))
        .count()
}
fn dated(s: &str) -> Option<&str> {
    let date = s.get(..10)?;
    if date.bytes().enumerate().all(|(i, b)| {
        if i == 4 || i == 7 {
            b == b'/' || b == b'-'
        } else {
            b.is_ascii_digit()
        }
    }) {
        Some(date)
    } else {
        None
    }
}
fn extract(s: &str, keys: &[String]) -> String {
    let body = if dated(s).is_some()
        && (user_message(s) || s.split_whitespace().nth(3) == Some("assistant"))
    {
        s.splitn(5, ' ').nth(4).unwrap_or(s)
    } else {
        s
    };
    body.split_inclusive(['.', '!', '?', '。'])
        .map(str::trim)
        .filter(|z| !z.is_empty())
        .max_by_key(|z| {
            (
                overlap(keys, z),
                usize::from(!z.ends_with('?')),
                std::cmp::Reverse(z.len()),
            )
        })
        .unwrap_or(body)
        .to_string()
}
fn synthesize(x: &Index, q: &str, t: &[String], ids: &[u64]) -> String {
    let unknown = || "Je ne sais pas.".to_owned();
    if t.is_empty() || ids.is_empty() {
        return unknown();
    }
    let threshold = if t.len() < 3 {
        t.len()
    } else {
        2.max(t.len().div_ceil(2))
    };
    let mut excerpts = Vec::new();
    let mut seen = BTreeSet::new();
    for &id in ids.iter().take(6) {
        let s = &x.docs[&id].text;
        if overlap(t, s) < threshold {
            continue;
        }
        let line = extract(s, t);
        if overlap(t, &line) == 0 || line.ends_with('?') || !seen.insert(line.to_lowercase()) {
            continue;
        }
        let date = dated(s).unwrap_or("").replace('/', "-");
        excerpts.push((date, id, line));
        if excerpts.len() == 3 {
            break;
        }
    }
    if excerpts.is_empty() {
        return unknown();
    }
    let temporal = words(q).any(|w| {
        matches!(
            w.as_str(),
            "first"
                | "latest"
                | "current"
                | "currently"
                | "now"
                | "last"
                | "before"
                | "after"
                | "première"
                | "premier"
                | "actuelle"
                | "actuel"
                | "actuellement"
                | "dernière"
                | "dernier"
                | "avant"
                | "après"
                | "maintenant"
        )
    });
    if temporal && excerpts.iter().all(|v| !v.0.is_empty()) {
        excerpts.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
        if words(q).any(|w| {
            matches!(
                w.as_str(),
                "latest"
                    | "current"
                    | "currently"
                    | "now"
                    | "last"
                    | "actuelle"
                    | "actuel"
                    | "actuellement"
                    | "dernière"
                    | "dernier"
                    | "maintenant"
            )
        }) {
            excerpts.reverse();
        }
    }
    excerpts
        .into_iter()
        .map(|(d, id, s)| {
            if d.is_empty() {
                format!("{s} [#{id}]")
            } else {
                format!("{s} [{d} #{id}]")
            }
        })
        .collect::<Vec<_>>()
        .join(" • ")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sources_and_time() -> Result<()> {
        let mut x = Index::default();
        for s in [
            "2024/03/01 (Fri) 11:00 user My bicycle color was blue.",
            "2025/03/01 (Sat) 11:00 user My bicycle color is red.",
        ] {
            x.restore(frame(s, "OK", false))?;
        }
        let t = keywords("my bicycle color");
        let a = synthesize(&x, "current bicycle color", &t, &[0, 1]);
        assert!(a.starts_with("My bicycle color is red.") && a.contains("2024-03-01 #0"));
        assert!(synthesize(&x, "first", &t, &[1, 0]).starts_with("My bicycle color was blue."));
        assert_eq!(
            synthesize(&x, "where", &keywords("train ticket price"), &[1, 0]),
            "Je ne sais pas."
        );
        Ok(())
    }
    #[test]
    fn francais() -> Result<()> {
        let mut x = Index::default();
        for s in [
            "2024-04-04 La mission Orion se déroule à Lyon.",
            "2026-04-04 La mission Orion se déroule à Nice.",
        ] {
            x.restore(frame(s, "OK", false))?
        }
        let q = "Quelle est la dernière ville de la mission Orion ?";
        let a = synthesize(&x, q, &focus(q), &[0, 1]);
        assert!(a.find("Nice").unwrap() < a.find("Lyon").unwrap());
        Ok(())
    }
    #[test]
    fn conservative_mode() {
        let unknown = "Je ne sais pas.";
        assert_eq!(protect(unknown, "guess"), unknown);
        assert_eq!(protect("extrait", unknown), "extrait");
        assert_eq!(protect("extrait", "synthèse"), "synthèse");
    }
    #[test]
    fn residual_zero_retains_exact_rank_and_full_strength_matches_new_bank() -> Result<()> {
        let make = |patch: bool| {
            let bank = || {
                let mut b = vec![0; 40 + TRI + N * DIM];
                if patch {
                    let x = b"red";
                    let i =
                        (usize::from(x[0]) << 16) + (usize::from(x[1]) << 8) + usize::from(x[2]);
                    b[40 + i] = 255;
                }
                Bank { bytes: b }
            };
            Reader {
                banks: [bank(), bank()],
            }
        };
        let base = make(false);
        let other = make(true);
        let mut x = Index::default();
        for s in [
            "2024/03/01 (Fri) 11:00 user My bicycle color was blue.",
            "2025/03/01 (Sat) 11:00 user My bicycle color is red red red red red red red red red red red red red red red red red red red red.",
        ] {
            x.restore(frame(s, "OK", false))?;
        }
        let ids = [1, 0];
        let q = "current bicycle color";
        let orig = base.run(&x, q, &ids);
        let zero = base.run_residual(&other, 0, &x, q, &ids);
        assert_eq!(orig.ids, zero.ids);
        assert_eq!(orig.text, zero.text);
        assert_eq!(orig.no_vector, zero.no_vector);
        assert_eq!(orig.no_cost, zero.no_cost);
        assert_eq!(orig.plain, zero.plain);
        let full = base.run_residual(&other, 1000, &x, q, &ids);
        let alternative = other.run(&x, q, &ids);
        assert_eq!(full.ids, alternative.ids);
        assert_eq!(full.text, alternative.text);
        assert_ne!(orig.ids, full.ids);
        // Tied parent language costs choose FR. An EN-only bank must not
        // influence this question, even when the new bank has larger scores.
        let opposite = base.run_single_residual(&other, 1000, 1, &x, q, &ids);
        assert_eq!(orig.ids, opposite.ids);
        assert_eq!(orig.text, opposite.text);
        let same = base.run_single_residual(&other, 1000, 0, &x, q, &ids);
        assert_eq!(same.ids, full.ids);
        assert_eq!(same.text, full.text);
        Ok(())
    }

    #[test]
    fn zero_safe() {
        assert_eq!(dot(&[0.; DIM], &[0.; DIM]), 0.);
    }
}
