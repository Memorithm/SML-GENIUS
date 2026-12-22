//! Frozen native text-evidence trial. No fit, no threshold and no labels
//! during prediction. Only aggregates and receipts appear in the job log.
use super::abstention::{encode, labels, same_route, Counts, Study, BANK, ORDER, REL};
use super::{peak, pinned, read, save, Arm, Digest, Path, Result, STEMS};
use sml_core::posit::nli::progressive::relations::Variant;
use std::{collections::BTreeMap, io::Write, ops::Range, time::Instant};

const NEW: [&str; 6] = [
    "study-en",
    "study-fr",
    "contrast-en",
    "contrast-fr",
    "outside-en",
    "outside-fr",
];
type Times = [Vec<u64>; 4];

fn latency(id: &str, data: &mut Times) {
    for (mode, ns) in ["full", "shadow", "relations", "justified"]
        .into_iter()
        .zip(data)
    {
        ns.sort_unstable();
        let n = ns.len();
        println!(
            "cpu={id} mode={mode} n={n} p50_ns={} p95_ns={}",
            ns[n / 2],
            ns[n * 95 / 100]
        );
    }
}

struct Seal {
    n: usize,
    digest: Digest,
}

// Same byte layout as the #1298 route audit, including both ordered selections.
fn predict(study: &Study, stem: &str, pool: &mut Times) -> Result<Seal> {
    let input = pinned(&format!("{stem}.input"))?;
    let n = input.lines().count();
    let new = NEW.contains(&stem);
    if n == 0 || (stem.starts_with("study-") && n != 50000) {
        return Err("invalid panel size".into());
    }
    let mut full = Digest::of(input.as_bytes()).0.to_vec();
    full.extend(Digest::from_hex(BANK).unwrap().0);
    let mut rel = full.clone();
    rel.extend(Digest::from_hex(REL).unwrap().0);
    let mut times = Times::default();
    let mut log = Vec::new();
    let (model, bank, policy) = (&study.model, &study.bank, &study.policy);
    for (i, line) in input.lines().enumerate() {
        let (p, h) = line.split_once('\t').ok_or("bad input")?;
        let (mut original, mut shadow, mut raw, mut justified) = (None, None, None, None);
        for mode in ORDER[i % 4] {
            let start = Instant::now();
            match mode {
                0 => original = Some(model.predict_progressive(p, h, bank, 25000, Arm::Full)?),
                1 => {
                    shadow = Some(model.predict_relations(p, h, bank, policy, Variant::Observe)?)
                }
                2 => raw = Some(model.predict_relations(p, h, bank, policy, Variant::Relations)?),
                _ => justified = Some(model.predict_justified(p, h, bank, policy)?),
            }
            if new {
                times[mode].push(start.elapsed().as_nanos() as u64);
            }
        }
        let a = original.ok_or("full")?;
        let s = shadow.ok_or("shadow")?;
        let b = raw.ok_or("relations")?;
        let c = justified.ok_or("justified")?;
        if !same_route(&s, &b)
            || !same_route(&b, &c.raw)
            || a.page != b.page
            || a.units != b.original
            || a.class != s.class
            || s.applied
            || s.switched
            || b.switched
            || c.raw.switched
            || !b.applied
            || !c.raw.applied
            || c.raw.class != b.class
        {
            return Err("unmatched route or decision".into());
        }
        let old = encode(&a.units)?;
        full.extend([a.class, a.page as u8]);
        full.extend(old);
        rel.extend([b.class, b.page as u8, b.direct.unwrap_or(255), 0, 1]);
        rel.extend(old);
        rel.extend(encode(&b.learned)?);
        // Private TSV indexed by the line number of the pinned .input.
        // A B C start end rule. Rechecking the citation is outside timing.
        write!(log, "{}\t{}\t{}\t", a.class, b.class, c.class)?;
        match (c.class, c.proof) {
            (1, None) => writeln!(log, "0\t0\t-")?,
            (0 | 2, Some(proof))
                if proof.class == c.class && proof.compatible(b.class) && proof.verify(p, h) =>
            {
                span(p, proof.start, proof.end)?;
                writeln!(log, "{}\t{}\t{:?}", proof.start, proof.end, proof.rule)?;
            }
            _ => return Err("decision without a matching verified citation".into()),
        }
    }
    if new {
        latency(stem, &mut times);
        if stem.starts_with("study-") {
            for (dest, src) in pool.iter_mut().zip(times) {
                dest.extend(src);
            }
        }
    } else if !stem.starts_with("unseen-") {
        study.check(stem, "full", &full)?;
        study.check(stem, "relations", &rel)?;
    }
    save(format!("{stem}.proofs"), &log)?;
    let digest = Digest::of(&log);
    println!(
        "frozen={stem} n={n} bytes={} proofs={}",
        log.len(),
        digest.to_hex()
    );
    Ok(Seal { n, digest })
}

// Compare byte positions, not just equal substrings elsewhere in the premise.
fn span(p: &str, start: usize, end: usize) -> Result<Range<usize>> {
    let text = p.get(start..end).ok_or("invalid UTF-8 citation bounds")?;
    let left = text.trim_start();
    let content = left.trim_end_matches(|c: char| c.is_whitespace() || ".!?…".contains(c));
    if content.is_empty() {
        return Err("empty citation".into());
    }
    let offset = end - left.len();
    Ok(offset..offset + content.len())
}

#[derive(Default)]
struct Evidence {
    issued: usize,
    right: usize,
    annotated: usize,
    overlap: usize,
    exact: usize,
}

impl Evidence {
    fn add(&mut self, hit: bool, actual: Option<Range<usize>>, expected: Option<Range<usize>>) {
        self.issued += usize::from(actual.is_some());
        self.right += usize::from(actual.is_some() && hit);
        self.annotated += usize::from(expected.is_some());
        if let (true, Some(a), Some(b)) = (hit, actual, expected) {
            self.overlap += usize::from(a.start < b.end && b.start < a.end);
            self.exact += usize::from(a == b);
        }
    }
}

type Hit = [bool; 3];
type Tables = BTreeMap<String, Counts>;
type ByRule = BTreeMap<(String, String), (usize, usize)>;
fn both(first: Hit, second: Hit) -> Hit {
    std::array::from_fn(|k| first[k] && second[k])
}

fn score(stem: &str, seal: &Seal, tables: &mut Tables, rules: &mut ByRule) -> Result<()> {
    let data = read(format!("{stem}.proofs"), 16 << 20)?;
    if Digest::of(&data) != seal.digest {
        return Err("modified predictions".into());
    }
    let rows = std::str::from_utf8(&data)?;
    let gold = labels(stem, seal.n)?;
    let new = NEW.contains(&stem);
    let input = pinned(&format!("{stem}.input"))?;
    let meta = if new {
        pinned(&format!("{stem}.meta"))?
    } else {
        String::new()
    };
    if rows.lines().count() != seal.n
        || input.lines().count() != seal.n
        || (new && meta.lines().count() != seal.n)
    {
        return Err("unaligned targets".into());
    }
    let hans = stem.starts_with("hans-");
    let group = stem.split_once('-').map_or(stem, |v| v.0);
    let mut metadata = meta.lines();
    let mut stats = Evidence::default();
    let mut pending = None;
    for (i, ((line, y), source)) in rows.lines().zip(gold).zip(input.lines()).enumerate() {
        let p = source.split_once('\t').ok_or("missing premise")?.0;
        let mut cols = line.split('\t');
        let mut classes = [0u8; 3];
        for value in &mut classes {
            *value = cols.next().ok_or("missing prediction")?.parse()?;
            if *value > 2 {
                return Err("bad prediction".into());
            }
        }
        let hit = classes.map(|v| if hans { v.min(1) == y } else { v == y });
        let start = cols.next().ok_or("start")?.parse()?;
        let end = cols.next().ok_or("end")?.parse()?;
        let rule = cols.next().ok_or("rule")?;
        if cols.next().is_some()
            || (classes[2] == 1) != (rule == "-")
            || (classes[2] == 1 && (start, end) != (0, 0))
        {
            return Err("malformed proof".into());
        }
        let actual = if classes[2] == 1 {
            None
        } else {
            let panel = if new { stem } else { "retention" };
            let key = (panel.to_owned(), rule.to_owned());
            let counts = rules.entry(key).or_default();
            counts.0 += 1;
            counts.1 += usize::from(hit[2]);
            Some(span(p, start, end)?)
        };
        let mut add = |id: String| tables.entry(id).or_default().add(hit);
        add(stem.to_owned());
        if !new {
            add("retention".into());
            if !stem.starts_with("unseen-") {
                add("legacy".into());
            }
            if hans {
                add("hans".into());
            }
            if matches!(stem, "diag-cause" | "diag-polarity") {
                add(format!("{stem}-{}", ["en", "fr"][i / 3 % 2]));
            }
            stats.add(hit[2], actual, None);
            continue;
        }
        let line = metadata.next().ok_or("metadata")?;
        let (family, offsets) = line.split_once('\t').ok_or("family")?;
        // Family suffixes must not alias class IDs or introduce log fields.
        if !family.starts_with(|c: char| c.is_ascii_alphabetic())
            || !family
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err("invalid family".into());
        }
        let (l, r) = offsets.split_once('\t').ok_or("citation")?;
        let expected = match (l.parse()?, r.parse()?) {
            (0, 0) if y == 1 || group == "outside" => None,
            (l, r) if y != 1 => Some(span(p, l, r)?),
            _ => return Err("invalid gold citation".into()),
        };
        stats.add(hit[2], actual, expected);
        add(group.to_owned());
        add(format!("{stem}-{y}"));
        add(format!("{group}-{y}"));
        add(format!("{stem}-{family}"));
        if group == "contrast" {
            if let Some((prior, prior_y, prior_family)) = pending.take() {
                if prior_y == y || family != prior_family {
                    return Err("invalid minimal pair".into());
                }
                for id in [
                    format!("both-{group}"),
                    format!("both-{stem}"),
                    format!("both-{stem}-{family}"),
                ] {
                    tables.entry(id).or_default().add(both(prior, hit));
                }
            } else {
                pending = Some((hit, y, family));
            }
        }
    }
    if pending.is_some() {
        return Err("incomplete minimal pair".into());
    }
    println!(
        "citations={stem} n={} issued={} right={} annotated={} overlap={} exact={}",
        seal.n, stats.issued, stats.right, stats.annotated, stats.overlap, stats.exact
    );
    Ok(())
}

pub(super) fn run(dir: &Path) -> Result<()> {
    let study = Study::open(dir)?;
    let mut pool = Times::default();
    let mut sealed = BTreeMap::new();
    for stem in NEW
        .into_iter()
        .chain(STEMS)
        .chain(["paired", "unseen-en", "unseen-fr"])
    {
        sealed.insert(stem, predict(&study, stem, &mut pool)?);
    }
    latency("study", &mut pool);
    println!("prior_traces=34 parity=exact sealed={}", sealed.len());
    // Gold and citation metadata are only opened once every panel is sealed.
    let mut tables = Tables::default();
    let mut rules = ByRule::default();
    for (stem, seal) in sealed {
        score(stem, &seal, &mut tables, &mut rules)?;
    }
    // For the two additional #1299 panels, check the published A/B counts.
    for (id, n, a, b, g, l) in [
        ("legacy", 354848, 181570, 191399, 26271, 16442),
        ("unseen-en", 50000, 24489, 25177, 2067, 1379),
        ("unseen-fr", 50000, 23837, 24545, 2135, 1427),
    ] {
        let x = tables.get(id).ok_or("missing previous panel")?;
        if (x.n, x.correct[0], x.correct[1], x.gains[0], x.losses[0]) != (n, a, b, g, l) {
            return Err("historical A/B drift".into());
        }
    }
    for ((panel, rule), (issued, right)) in rules {
        println!("rule={rule} panel={panel} issued={issued} right={right}");
    }
    for (id, x) in tables {
        let [a, b, c] = x.correct;
        let [d, e, f] = x.gains;
        let [g, h, i] = x.losses;
        println!("score={id} n={} full={a} relations={b} justified={c} gain_ab={d} loss_ab={g} gain_bc={e} loss_bc={h} gain_ac={f} loss_ac={i} lost_union={}",x.n,x.missing);
    }
    println!(
        "complete=pass peak_kib={} qualified=0 promotion=none",
        peak()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_evidence_requires_a_correct_class_and_the_same_byte_interval() {
        let p = "Été. Été.";
        assert!(span(p, 1, 5).is_err());
        assert!(span(p, 5, 7).is_err());
        assert!(span(p, 0, 15).is_err());
        let mut s = Evidence::default();
        for (hit, a) in [(true, 0..6), (false, 0..6), (true, 7..13), (true, 0..2)] {
            s.add(
                hit,
                Some(span(p, a.start, a.end).unwrap()),
                Some(span(p, 0, 5).unwrap()),
            );
        }
        assert_eq!(
            (s.issued, s.right, s.annotated, s.overlap, s.exact),
            (4, 3, 4, 2, 1)
        );
    }
    #[test]
    fn a_pair_requires_both_predictions_on_the_same_arm() {
        assert_eq!(
            both([true, false, true], [false, true, true]),
            [false, false, true]
        );
    }
}
