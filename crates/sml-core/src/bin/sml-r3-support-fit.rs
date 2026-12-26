//! Private TRAIN/DEV support residual preparation. Never opens sealed TEST.
use sml_core::{
    elastic_ngram_paged_sha::{hex, Sha256},
    r3_context_residual::FrozenR3Prior,
    r3_support::{
        admitted_lanes, support_lane, Binding, Case, Decision, DecisionSignal, Examination, Fit,
        Language, Limits, Pair, Receipt, Result, LANES,
    },
};
use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Read, Write},
    path::Path,
};

fn digest(b: &[u8]) -> String {
    let mut sha = Sha256::default();
    sha.update(b);
    hex(&sha.finish())
}
fn pin(p: &str) -> bool {
    p.len() == 64
        && p.bytes().any(|b| b != b'0')
        && p.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn texthex(raw: &str) -> Result<String> {
    if raw.len() % 2 != 0 {
        return Err("support hex length".into());
    }
    fn nibble(b: u8) -> Result<u8> {
        match b {
            b'0'..=b'9' => Ok(b - b'0'),
            b'a'..=b'f' => Ok(b - b'a' + 10),
            _ => Err("support hex encoding".into()),
        }
    }
    let bytes: Vec<u8> = raw
        .as_bytes()
        .chunks_exact(2)
        .map(|w| Ok(nibble(w[0])? * 16 + nibble(w[1])?))
        .collect::<Result<_>>()?;
    let text = String::from_utf8(bytes)?;
    if text.chars().any(|c| c.is_control() && c != '\n') {
        return Err("support record controls".into());
    }
    Ok(text)
}
struct OwnedPair {
    group: String,
    language: Language,
    decision: Decision,
    query: String,
    answer: String,
    yes: Vec<String>,
    no: Vec<String>,
}
impl OwnedPair {
    fn parse(row: &str) -> Result<Self> {
        let c: Vec<_> = row.split('\t').collect();
        let [group, lang, kind, query, answer, yes, no] = c.as_slice() else {
            return Err(
                "expected support group/lang/kind/query/answer/evidence-pair fields".into(),
            );
        };
        if !pin(group) {
            return Err("support family digest".into());
        }
        let language = match *lang {
            "fr" => Language::Fr,
            "en" => Language::En,
            _ => return Err("support language".into()),
        };
        let decision = match *kind {
            "q" => Decision::Answer,
            "follows" => Decision::Follows,
            "open" => Decision::Open,
            "contradicts" => Decision::Contradicts,
            _ => return Err("support decision".into()),
        };
        Ok(Self {
            group: (*group).to_owned(),
            language,
            decision,
            query: texthex(query)?,
            answer: texthex(answer)?,
            yes: yes.split(',').map(texthex).collect::<Result<_>>()?,
            no: no.split(',').map(texthex).collect::<Result<_>>()?,
        })
    }
    fn apply<T>(&self, f: impl FnOnce(Pair<'_>) -> Result<T>) -> Result<T> {
        let yes: Vec<_> = self.yes.iter().map(String::as_str).collect();
        let no: Vec<_> = self.no.iter().map(String::as_str).collect();
        let support = Case {
            language: self.language,
            decision: self.decision,
            query: &self.query,
            answer: &self.answer,
            evidence: &yes,
        };
        f(Pair {
            support,
            nonsupport: Case {
                evidence: &no,
                ..support
            },
        })
    }
    fn case_digests(&self) -> [String; 2] {
        let hash = |evidence: &[String]| {
            let mut s = Sha256::default();
            // The group and support label do not distinguish duplicate cases.
            s.update(&[self.language as u8, self.decision as u8]);
            for text in std::iter::once(&self.query)
                .chain(std::iter::once(&self.answer))
                .chain(evidence)
            {
                s.update(&(text.len() as u64).to_le_bytes());
                s.update(text.as_bytes());
            }
            hex(&s.finish())
        };
        [hash(&self.yes), hash(&self.no)]
    }
}
fn panel(
    path: &Path,
    expected: &str,
    limits: Limits,
    mut visit: impl FnMut(OwnedPair) -> Result<()>,
) -> Result<u64> {
    if !pin(expected) || !path.symlink_metadata()?.file_type().is_file() {
        return Err("support panel identity".into());
    }
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err("support regular file required".into());
    }
    let mut reader = BufReader::new(file);
    let mut hash = Sha256::default();
    let mut rows = 0u64;
    let max_line = limits
        .case_bytes
        .checked_mul(4)
        .and_then(|n| n.checked_add(1024))
        .ok_or("support row bound")?;
    loop {
        let mut row = Vec::new();
        let n = Read::by_ref(&mut reader)
            .take(max_line as u64 + 1)
            .read_until(b'\n', &mut row)?;
        if n == 0 {
            break;
        }
        if n > max_line || !row.ends_with(b"\n") || rows == limits.pairs {
            return Err("support panel bounds/truncated row".into());
        }
        hash.update(&row);
        let text = std::str::from_utf8(&row[..row.len() - 1])?;
        visit(OwnedPair::parse(text)?)?;
        rows += 1;
    }
    if rows == 0 || hex(&hash.finish()) != expected {
        return Err("support panel digest/empty".into());
    }
    Ok(rows)
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut f = OpenOptions::new().create_new(true).write(true).open(path)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(())
}
fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [root, q4, metrics, manifest, image, lessons, train, train_pin, dev, dev_pin, out, case_bytes, features, pairs, passes] =
        args.as_slice()
    else {
        return Err("expected ROOT Q4 METRICS MANIFEST IMAGE_PIN LESSON_PIN TRAIN TRAIN_PIN DEV DEV_PIN NEW_OUT CASE_BYTES FEATURES PAIR_UPDATES PASSES".into());
    };
    if train_pin == dev_pin || Path::new(out).exists() {
        return Err("support TRAIN/DEV/output scopes".into());
    }
    let limits = Limits {
        case_bytes: case_bytes.parse()?,
        features: features.parse()?,
        pairs: pairs.parse()?,
    }
    .check()?;
    let passes: u64 = passes.parse()?;
    if passes == 0 || passes > limits.pairs {
        return Err("support pass budget".into());
    }
    let mut prior = FrozenR3Prior::open(Path::new(root), q4, metrics, manifest)?;
    let binding = Binding {
        image: image.clone(),
        lessons: lessons.clone(),
        prior: prior.binding(),
        train: train_pin.clone(),
    };
    binding.check()?;
    let mut on = Fit::new(binding.clone(), limits, true)?;
    let mut off = Fit::new(binding.clone(), limits, false)?;
    let mut train_groups = BTreeSet::new();
    let mut train_cases = BTreeSet::new();
    for pass in 0..passes {
        panel(Path::new(train), train_pin, limits, |row| {
            if pass == 0 {
                train_groups.insert(row.group.clone());
                for case in row.case_digests() {
                    if !train_cases.insert(case) {
                        return Err("duplicate TRAIN support case".into());
                    }
                }
            }
            row.apply(|pair| {
                on.observe(pair, Some(&mut prior))?;
                off.observe(pair, None)
            })
        })?;
    }
    let mut on = on.freeze();
    let mut off = off.freeze();
    panel(Path::new(train), train_pin, limits, |row| {
        row.apply(|pair| {
            on.observe(pair, Some(&mut prior))?;
            off.observe(pair, None)
        })
    })?;
    let on = on.finish()?;
    let off = off.finish()?;
    let mut dev_groups = BTreeSet::new();
    let mut dev_cases = BTreeSet::new();
    let mut exam_on = Examination::default();
    let mut exam_off = Examination::default();
    let mut incremental: [BTreeSet<String>; LANES] = std::array::from_fn(|_| BTreeSet::new());
    panel(Path::new(dev), dev_pin, limits, |row| {
        if train_groups.contains(&row.group) {
            return Err("support TRAIN/DEV family overlap".into());
        }
        dev_groups.insert(row.group.clone());
        for case in row.case_digests() {
            if train_cases.contains(&case) || !dev_cases.insert(case) {
                return Err("support case reuse".into());
            }
        }
        row.apply(|pair| {
            let (_, a) = exam_on.observe(&on, pair, Some(&mut prior))?;
            let (_, b) = exam_off.observe(&off, pair, None)?;
            if a == DecisionSignal::Veto && b != DecisionSignal::Veto {
                incremental[support_lane(pair.support.language, pair.support.decision)]
                    .insert(row.group.clone());
            }
            Ok(())
        })
    })?;
    prior.verify_unchanged()?;
    let incremental_families = incremental.map(|groups| groups.len() as u64);
    let mask = admitted_lanes(&exam_on, &exam_off, &incremental_families)?;
    let a = on.encode()?;
    let b = off.encode()?;
    let receipt = Receipt {
        model: digest(&a),
        control: digest(&b),
        dev: dev_pin.clone(),
        groups: dev_groups.len(),
        binding,
        mask,
        incremental_families,
        on: exam_on,
        off: exam_off,
    };
    let encoded = receipt.encode()?;
    let out = Path::new(out);
    fs::create_dir(out)?;
    // A caller must use a private path. File permissions are independent of
    // inherited umask and no existing artifact can be overwritten.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(out, fs::Permissions::from_mode(0o700))?;
    }
    write_new(&out.join("support.r3s"), &a)?;
    write_new(&out.join("control.r3s"), &b)?;
    write_new(&out.join("dev.receipt"), &encoded)?;
    println!("SUPPORT_DEV_COMPLETE model={} control={} receipt={} mask={} learned_features_on={} learned_features_off={} pairs={} parent_page_loads={} NOT_PROMOTED", receipt.model, receipt.control, digest(&encoded), mask, on.learned_features(), off.learned_features(), on.pairs, prior.page_loads());
    Ok(())
}
fn main() -> Result<()> {
    run()
}
