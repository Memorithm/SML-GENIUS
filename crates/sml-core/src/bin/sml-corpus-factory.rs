#![forbid(unsafe_code)]
//! Bounded, offline corpus admission/export witness. DataTrove is an upstream adapter only.
//! No network, training, weights, credentials, or TEST consumption by the learner.
use sml_core::elastic_ngram_paged_sha::{hex, sha256};
use sml_core::next_byte_eval::{load_verified_document, FrozenManifest};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Read;
#[cfg(unix)]
use std::os::unix::fs::DirBuilderExt;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
#[path = "sml-corpus-factory/global_fixture.rs"]
mod global_fixture;

type R<T> = Result<T, Box<dyn std::error::Error>>;
const MAX_ROWS: usize = 1024;
const MAX_INPUT_BYTES: usize = 16 * 1024 * 1024;
const MIN_DOC_BYTES: usize = 128;
const MAX_DOC_BYTES: usize = 256 * 1024;
const MAX_SHINGLES: usize = 200_000;
const MAX_PAIR_CHECKS: usize = 524_288;
const MAX_PAIR_SHINGLE_WORK: usize = 10_000_000;
const POLICY: &str = "SML_CORPUS_FACTORY_R0\nbounded-synthetic-admission; approved-row-sha; FR or technical EN; raw UTF-8; lower-case+space normalization (not NFKC); 5-word shingles Jaccard>=0.8; transitive dedup; complete component split; historical metadata keys only; no training approval\n";
const INPUT_HEADER: &str = "document\tpath\tbytes\tsha256\tsource\trevision\turl\ttitle\tcreator\tauthor_group\tsource_family\ttranslation_group\tlanguage\tdomain\tlicense";
const REVIEW_HEADER: &str =
    "row_sha256\tlicense\trights_review\tpersonal_review\treviewer\tevidence";
const COHORT_HEADER: &str = "document\tsource_family\tauthor_group\tcontent_sha256\tnormalized_sha256\tnear_duplicate_group\trights_review\tbytes";
const NATIVE_HEADER: &str = "role\tpath\tbytes\tsha256\trights_review";

fn fail<T>(msg: &str) -> R<T> {
    Err(msg.into())
}
fn h(data: &[u8]) -> String {
    hex(&sha256(data))
}
fn token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}
fn digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && s.bytes().any(|b| b != b'0')
}
fn revision(s: &str) -> bool {
    matches!(s.len(), 40 | 64)
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && s.bytes().any(|b| b != b'0')
}
fn good_path(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 1024
        && !s.chars().any(|c| c.is_control() || c == '\\')
        && s.split('/').all(|c| !c.is_empty() && c != "." && c != "..")
        && Path::new(s)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}
fn safe_text(s: &str) -> bool {
    !s.is_empty() && s.len() <= 4096 && !s.chars().any(char::is_control)
}
fn valid_url(s: &str) -> bool {
    safe_text(s)
        && s.starts_with("https://")
        && s.len() > "https://".len()
        && !s.chars().any(char::is_whitespace)
}
fn exact_existing(path: &Path) -> R<()> {
    if !path.is_absolute() || path.canonicalize()?.as_os_str() != path.as_os_str() {
        return fail("noncanonical path or alias");
    }
    Ok(())
}
fn bound_read(path: &Path, max: usize) -> R<Vec<u8>> {
    exact_existing(path)?;
    let meta = fs::symlink_metadata(path)?;
    if !meta.file_type().is_file() || meta.len() == 0 || meta.len() > max as u64 {
        return fail("invalid regular file/size");
    }
    let mut file = File::open(path)?;
    let opened = file.metadata()?;
    if !opened.is_file() || opened.len() != meta.len() || opened.modified()? != meta.modified()? {
        return fail("changed input before read");
    }
    let mut bytes = Vec::with_capacity(opened.len() as usize);
    file.by_ref().take(max as u64 + 1).read_to_end(&mut bytes)?;
    let end = file.metadata()?;
    if bytes.len() as u64 != meta.len()
        || bytes.len() > max
        || end.len() != opened.len()
        || end.modified()? != opened.modified()?
    {
        return fail("changed file size or metadata");
    }
    exact_existing(path)?;
    Ok(bytes)
}
fn pinned(path: &Path, pin: &str) -> R<String> {
    if !digest(pin) {
        return fail("bad input pin");
    }
    let bytes = bound_read(path, MAX_INPUT_BYTES)?;
    if h(&bytes) != pin {
        return fail("input pin mismatch");
    }
    let s = String::from_utf8(bytes)?;
    if !s.ends_with('\n') || s.contains('\r') {
        return fail("canonical LF required");
    }
    Ok(s)
}
fn table<'a>(text: &'a str, header: &str, width: usize) -> R<Vec<&'a str>> {
    let mut lines = text.lines();
    if lines.next() != Some(header) {
        return fail("bad header");
    }
    let rows = lines.collect::<Vec<_>>();
    if rows.is_empty()
        || rows.len() > MAX_ROWS
        || rows.iter().any(|r| r.split('\t').count() != width)
    {
        return fail("invalid row count/width");
    }
    Ok(rows)
}
fn reviewed_label(license: &str) -> Option<&'static str> {
    Some(match license {
        "OWNED" => "OWNED_REVIEWED",
        "PUBLIC-DOMAIN" => "PUBLIC_DOMAIN_REVIEWED",
        "CC0-1.0" => "CC0_REVIEWED",
        "CC-BY-3.0" | "CC-BY-4.0" => "CC_BY_ATTRIBUTION_REVIEWED",
        "LO-2.0" => "FR_OPEN_LICENSE_V2_ATTRIBUTION_REVIEWED",
        "Apache-2.0" => "APACHE_2_0_ATTRIBUTION_REVIEWED",
        "MIT" => "MIT_ATTRIBUTION_REVIEWED",
        _ => return None,
    })
}
#[derive(Clone, Debug)]
struct Review {
    licence: String,
    label: String,
    personal: String,
    reviewer: String,
    evidence: String,
}
fn reviews(text: &str) -> R<BTreeMap<String, Review>> {
    let mut out = BTreeMap::new();
    for r in table(text, REVIEW_HEADER, 6)? {
        let c = r.split('\t').collect::<Vec<_>>();
        if !digest(c[0])
            || !token(c[1])
            || !token(c[2])
            || !token(c[3])
            || !token(c[4])
            || !safe_text(c[5])
        {
            return fail("malformed review");
        }
        if out
            .insert(
                c[0].to_owned(),
                Review {
                    licence: c[1].into(),
                    label: c[2].into(),
                    personal: c[3].into(),
                    reviewer: c[4].into(),
                    evidence: c[5].into(),
                },
            )
            .is_some()
        {
            return fail("duplicate review");
        }
    }
    Ok(out)
}
#[derive(Debug)]
struct Doc {
    row: String,
    keys: Vec<String>,
    body: Vec<u8>,
    digest: String,
    norm: String,
    shingles: BTreeSet<[u8; 32]>,
    label: String,
    reviewer: String,
    evidence: String,
}
impl Doc {
    fn id(&self) -> &str {
        &self.keys[0]
    }
    fn author(&self) -> &str {
        &self.keys[9]
    }
    fn family(&self) -> &str {
        &self.keys[10]
    }
    fn translation(&self) -> &str {
        &self.keys[11]
    }
}
fn normalized(s: &str) -> String {
    s.split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}
fn shingles(s: &str) -> BTreeSet<[u8; 32]> {
    let w: Vec<_> = s.split(' ').collect();
    w.windows(5)
        .map(|p| sha256(p.join(" ").as_bytes()))
        .collect()
}
#[derive(Default)]
struct Intake {
    docs: Vec<Doc>,
    rejected: Vec<(String, String)>,
}
fn intake(
    root: &Path,
    text: &str,
    review: &BTreeMap<String, Review>,
    language_matches: Option<&BTreeSet<String>>,
) -> R<Intake> {
    let mut result = Intake::default();
    let mut bytes = 0usize;
    let mut ngrams = 0usize;
    let mut seen_id = BTreeSet::new();
    let mut seen_path = BTreeSet::new();
    for line in table(text, INPUT_HEADER, 15)? {
        let c = line.split('\t').map(str::to_owned).collect::<Vec<_>>();
        // Bounded metadata shape is mandatory even for denied rows. The raw body remains unopened if rights fail.
        if !token(&c[0]) || !good_path(&c[1]) || !digest(&c[3]) || !token(&c[4]) || !revision(&c[5])
        {
            return fail("malformed input identity");
        }
        if !seen_id.insert(c[0].clone()) || !seen_path.insert(c[1].clone()) {
            return fail("duplicate candidate identity or path");
        }
        let n = c[2].parse::<usize>()?;
        if n == 0 || n > MAX_DOC_BYTES {
            return fail("document size bound");
        }
        let row_pin = h(line.as_bytes());
        let decision = match (reviewed_label(&c[14]), review.get(&row_pin)) {
            (None, _) => Some("unsupported_or_missing_license"),
            (_, None) => Some("review_missing"),
            (Some(label), Some(r)) if r.licence != c[14] || r.label != label => {
                Some("rights_review_mismatch")
            }
            (_, Some(r)) if r.personal != "CLEAR" => Some("personal_review_not_clear"),
            _ if !valid_url(&c[6])
                || !safe_text(&c[7])
                || !safe_text(&c[8])
                || !token(&c[9])
                || !token(&c[10])
                || !token(&c[11]) =>
            {
                Some("provenance_missing")
            }
            _ if !(c[12] == "fr" || (c[12] == "en" && c[13] == "technical")) => {
                Some("language_domain_mismatch")
            }
            _ if language_matches.is_some_and(|matches| !matches.contains(&c[0])) => {
                Some("language_observation_refused")
            }
            _ if n < MIN_DOC_BYTES => Some("too_short"),
            _ => None,
        };
        if let Some(reason) = decision {
            result.rejected.push((row_pin, reason.into()));
            continue;
        }
        bytes = bytes.checked_add(n).ok_or("byte budget overflow")?;
        if bytes > MAX_INPUT_BYTES {
            return fail("batch byte budget");
        }
        let path = root.join(&c[1]);
        if path.canonicalize()? != path {
            return fail("source path alias or escape");
        }
        let body = bound_read(&path, MAX_DOC_BYTES)?;
        if body.len() != n || h(&body) != c[3] {
            return fail("candidate bytes/hash mismatch");
        }
        let s = match std::str::from_utf8(&body) {
            Ok(s)
                if !s
                    .chars()
                    .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\t')) =>
            {
                s
            }
            _ => {
                result
                    .rejected
                    .push((row_pin, "invalid_utf8_or_control".into()));
                continue;
            }
        };
        let norm = normalized(s);
        if norm.split_whitespace().count() < 5 {
            result.rejected.push((row_pin, "too_few_words".into()));
            continue;
        }
        let sh = shingles(&norm);
        ngrams = ngrams
            .checked_add(sh.len())
            .ok_or("shingle budget overflow")?;
        if ngrams > MAX_SHINGLES {
            return fail("shingle budget");
        }
        let r = review.get(&row_pin).expect("already admitted review");
        result.docs.push(Doc {
            row: line.into(),
            digest: c[3].clone(),
            norm: h(norm.as_bytes()),
            keys: c,
            body,
            shingles: sh,
            label: r.label.clone(),
            reviewer: r.reviewer.clone(),
            evidence: r.evidence.clone(),
        });
    }
    result.docs.sort_by(|a, b| a.id().cmp(b.id()));
    result.rejected.sort();
    Ok(result)
}
struct Dsu(Vec<usize>);
impl Dsu {
    fn new(n: usize) -> Self {
        Self((0..n).collect())
    }
    fn find(&mut self, mut i: usize) -> usize {
        let orig = i;
        while self.0[i] != i {
            i = self.0[i];
        }
        self.0[orig] = i;
        i
    }
    fn link(&mut self, a: usize, b: usize) {
        let a = self.find(a);
        let b = self.find(b);
        if a != b {
            self.0[a.max(b)] = a.min(b);
        }
    }
}
fn near(a: &Doc, b: &Doc) -> bool {
    let n = a.shingles.intersection(&b.shingles).count();
    let union = a.shingles.len() + b.shingles.len() - n;
    union > 0 && 5 * n >= 4 * union
}
fn partition(docs: &[Doc]) -> R<(Dsu, Dsu)> {
    let n = docs.len();
    if n.checked_mul(n.saturating_sub(1)).ok_or("pair overflow")? / 2 > MAX_PAIR_CHECKS {
        return fail("near-pair budget");
    }
    let mut grouping = Dsu::new(n);
    let mut dedup = Dsu::new(n);
    let mut seen = BTreeMap::<(usize, &str), usize>::new();
    let mut shingle_work = 0usize;
    for (i, d) in docs.iter().enumerate() {
        for (kind, key) in [d.author(), d.family(), d.translation()]
            .into_iter()
            .enumerate()
        {
            if let Some(&j) = seen.get(&(kind, key)) {
                grouping.link(i, j);
            } else {
                seen.insert((kind, key), i);
            }
        }
        for (j, prior) in docs.iter().take(i).enumerate() {
            shingle_work = shingle_work
                .checked_add(d.shingles.len() + prior.shingles.len())
                .ok_or("pair shingle work overflow")?;
            if shingle_work > MAX_PAIR_SHINGLE_WORK {
                return fail("pair shingle work budget");
            }
            if d.digest == prior.digest || d.norm == prior.norm || near(d, prior) {
                grouping.link(i, j);
                dedup.link(i, j);
            }
        }
    }
    Ok((grouping, dedup))
}
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Role {
    Train,
    Dev,
    Test,
}
impl Role {
    fn label(self) -> &'static str {
        match self {
            Self::Train => "TRAIN",
            Self::Dev => "DEV",
            Self::Test => "TEST",
        }
    }
}
#[derive(Default)]
struct History {
    keys: BTreeSet<(usize, String)>,
}
fn history(text: &str, policy: &str) -> R<History> {
    let mut lines = text.lines();
    let header = format!("SML_COHORT_METADATA_V1\tSEEN\t{policy}");
    if lines.next() != Some(header.as_str()) || lines.next() != Some(COHORT_HEADER) {
        return fail("history policy/header mismatch");
    }
    let mut h = History::default();
    let mut ids = BTreeSet::new();
    let mut prev = "";
    for line in lines {
        let c = line.split('\t').collect::<Vec<_>>();
        if c.len() != 8
            || !token(c[0])
            || !token(c[1])
            || !token(c[2])
            || !digest(c[3])
            || !digest(c[4])
            || !token(c[5])
            || !token(c[6])
            || c[7].parse::<u64>()? == 0
            || !ids.insert(c[0])
            || c[0] <= prev
            || ids.len() > MAX_ROWS
        {
            return fail("bad historical row");
        }
        prev = c[0];
        for (i, v) in c[..6].iter().enumerate() {
            h.keys.insert((i, (*v).to_owned()));
        }
    }
    if ids.is_empty() {
        return fail("nonempty independently supplied history required");
    }
    Ok(h)
}
struct Selection {
    index: usize,
    role: Role,
    group: String,
}
type DuplicateRecord = (String, String);
type SelectionResult = (Vec<Selection>, Vec<DuplicateRecord>);
fn select(docs: &[Doc], history: &History) -> R<SelectionResult> {
    let (mut components, mut dedup) = partition(docs)?;
    let mut members = BTreeMap::<usize, Vec<usize>>::new();
    for i in 0..docs.len() {
        members.entry(components.find(i)).or_default().push(i);
    }
    // Pick DEV/TEST only from groups without known exposure. Hash-sort groups; all remaining TRAIN.
    let mut safe = Vec::new();
    let mut output = Vec::new();
    let mut duplicate = Vec::new();
    for (&root, m) in &members {
        let group = format!("c-{}", h(docs[root].digest.as_bytes()));
        let seen = m.iter().any(|&i| {
            let d = &docs[i];
            [d.id(), d.family(), d.author(), &d.digest, &d.norm, &group]
                .into_iter()
                .enumerate()
                .any(|(k, key)| history.keys.contains(&(k, key.into())))
        });
        if !seen {
            safe.push((h(group.as_bytes()), root));
        }
    }
    safe.sort();
    if safe.len() < 3 {
        return fail("not enough unexposed independent components");
    }
    let total_groups = members.len();
    let target = (total_groups / 10).max(1).min((safe.len() - 1) / 2);
    let devs = safe
        .iter()
        .take(target)
        .map(|r| r.1)
        .collect::<BTreeSet<_>>();
    let tests = safe
        .iter()
        .skip(target)
        .take(target)
        .map(|r| r.1)
        .collect::<BTreeSet<_>>();
    for (&root, m) in &members {
        let role = if tests.contains(&root) {
            Role::Test
        } else if devs.contains(&root) {
            Role::Dev
        } else {
            Role::Train
        };
        let group = format!("c-{}", h(docs[root].digest.as_bytes()));
        for &idx in m {
            let rep = dedup.find(idx);
            if rep == idx {
                output.push(Selection {
                    index: idx,
                    role,
                    group: group.clone(),
                });
            } else {
                duplicate.push((docs[idx].id().into(), docs[rep].id().into()));
            }
        }
    }
    output.sort_by_key(|s| s.index);
    duplicate.sort();
    if [Role::Train, Role::Dev, Role::Test]
        .iter()
        .any(|r| !output.iter().any(|s| s.role == *r))
    {
        return fail("one split empty after dedup");
    }
    Ok((output, duplicate))
}
fn write_file(base: &Path, rel: &str, body: &[u8]) -> R<()> {
    let p = base.join(rel);
    if let Some(par) = p.parent() {
        fs::create_dir_all(par)?;
    }
    fs::write(p, body)?;
    Ok(())
}
struct InputPins<'a> {
    candidate: &'a str,
    review: &'a str,
    seen: &'a str,
}
fn export(
    base: &Path,
    intake: &Intake,
    selected: &[Selection],
    duplicates: &[DuplicateRecord],
    hist: &str,
    pins: InputPins<'_>,
) -> R<()> {
    let InputPins {
        candidate: candidate_pin,
        review: review_pin,
        seen: seen_pin,
    } = pins;
    let mut native = format!("{NATIVE_HEADER}\n");
    let policy = h(POLICY.as_bytes());
    let mut prov = format!("row_sha256\treviewer\tevidence\t{INPUT_HEADER}\trole\tgroup\n");
    let mut receipt=format!("schema\tSML_CORPUS_FACTORY_R0\npolicy_sha256\t{policy}\ninput_sha256\t{candidate_pin}\nreview_sha256\t{review_pin}\nseen_sha256\t{seen_pin}\nqualification\tBOUNDED_OFFLINE_ONLY\n");
    write_file(base, "cohort/POLICY.txt", POLICY.as_bytes())?;
    write_file(base, "cohort/SEEN.tsv", hist.as_bytes())?;
    for role in [Role::Train, Role::Dev, Role::Test] {
        let label = role.label();
        let mut cohort = format!("SML_COHORT_METADATA_V1\t{label}\t{policy}\n{COHORT_HEADER}\n");
        let mut count = 0;
        let mut bytes = 0;
        for s in selected.iter().filter(|s| s.role == role) {
            let d = &intake.docs[s.index];
            let name = format!("{}.txt", d.id());
            let path = if role == Role::Test {
                format!("evaluator-only-test/docs/{name}")
            } else {
                format!("data/{}/{name}", label.to_lowercase())
            };
            write_file(base, &path, &d.body)?;
            if role != Role::Test {
                native.push_str(&format!(
                    "{label}\t{}\t{}\t{}\t{}\n",
                    &path[5..],
                    d.body.len(),
                    d.digest,
                    d.label
                ));
            }
            cohort.push_str(&format!(
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                d.id(),
                d.family(),
                d.author(),
                d.digest,
                d.norm,
                s.group,
                d.label,
                d.body.len()
            ));
            prov.push_str(&format!(
                "{}\t{}\t{}\t{}\t{label}\t{}\n",
                h(d.row.as_bytes()),
                d.reviewer,
                d.evidence,
                d.row,
                s.group
            ));
            count += 1;
            bytes += d.body.len();
        }
        write_file(base, &format!("cohort/{label}.tsv"), cohort.as_bytes())?;
        receipt.push_str(&format!(
            "{label}_docs\t{count}\n{label}_bytes\t{bytes}\n{label}_sha256\t{}\n",
            h(cohort.as_bytes())
        ));
    }
    let mut rejected = String::from("row_sha256\treason\n");
    for (row, reason) in &intake.rejected {
        rejected.push_str(&format!("{row}\t{reason}\n"));
    }
    let mut removed = format!("representative\trow_sha256\treviewer\tevidence\t{INPUT_HEADER}\n");
    for (id, rep) in duplicates {
        let d = intake
            .docs
            .iter()
            .find(|d| d.id() == id)
            .ok_or("missing duplicate provenance")?;
        removed.push_str(&format!(
            "{rep}\t{}\t{}\t{}\t{}\n",
            h(d.row.as_bytes()),
            d.reviewer,
            d.evidence,
            d.row
        ));
    }
    for (name, data) in [
        ("native-manifest.tsv", &native),
        ("provenance.tsv", &prov),
        ("rejected.tsv", &rejected),
        ("duplicates.tsv", &removed),
    ] {
        write_file(base, name, data.as_bytes())?;
        receipt.push_str(&format!("{name}_sha256\t{}\n", h(data.as_bytes())));
    }
    // Exact destination entry point: actual native FrozenManifest and verified file loader.
    let checked = FrozenManifest::load(
        &base.join("data"),
        &base.join("native-manifest.tsv"),
        Some(&h(native.as_bytes())),
    )?;
    for entry in &checked.entries {
        load_verified_document(entry)?;
    }
    receipt.push_str(&format!("native_verified_docs\t{}\nrejected_docs\t{}\nduplicate_docs\t{}\ntraining_started\tfalse\n",checked.entries.len(),intake.rejected.len(),duplicates.len()));
    write_file(base, "receipt.tsv", receipt.as_bytes())?;
    Ok(())
}
fn tree(base: &Path, path: &Path, out: &mut BTreeMap<PathBuf, String>) -> R<()> {
    if path.strip_prefix(base)?.components().count() > 4 {
        return fail("output depth bound");
    }
    for e in fs::read_dir(path)? {
        if out.len() > MAX_ROWS + 32 {
            return fail("output file count bound");
        }
        let e = e?;
        let p = e.path();
        let ty = e.file_type()?;
        if ty.is_dir() {
            tree(base, &p, out)?;
        } else if ty.is_file() {
            out.insert(
                p.strip_prefix(base)?.to_owned(),
                h(&bound_read(&p, MAX_INPUT_BYTES)?),
            );
        } else {
            return fail("nonregular output");
        }
    }
    Ok(())
}
fn identical(a: &Path, b: &Path) -> R<bool> {
    let mut am = BTreeMap::new();
    let mut bm = BTreeMap::new();
    tree(a, a, &mut am)?;
    tree(b, b, &mut bm)?;
    Ok(am == bm)
}
fn run(args: &[String]) -> R<()> {
    let global = args.first().is_some_and(|s| s == "--global-fixture");
    let args = if global { &args[1..] } else { args };
    if args.len() != (if global { 12 } else { 8 }) {
        return fail(
            "usage: corpus_factory [--global-fixture] ROOT CANDIDATES.tsv SHA REVIEWS.tsv SHA SEEN.tsv SHA OUT_DIR [OBS.tsv SHA RECON.tsv SHA]",
        );
    }
    let root = PathBuf::from(&args[0]);
    exact_existing(&root)?;
    if !root.is_dir() {
        return fail("invalid root");
    }
    let candidate = pinned(Path::new(&args[1]), &args[2])?;
    let rev = pinned(Path::new(&args[3]), &args[4])?;
    let hist = pinned(Path::new(&args[5]), &args[6])?;
    let hist_meta = history(&hist, &h(POLICY.as_bytes()))?;
    let (intake, chosen, removed, alias_witness) = if global {
        let obs = pinned(Path::new(&args[8]), &args[9])?;
        let recon = pinned(Path::new(&args[10]), &args[11])?;
        let selected = global_fixture::select_witness(
            &root,
            &candidate,
            &reviews(&rev)?,
            &hist,
            &hist_meta,
            &obs,
            &recon,
        )?;
        (
            selected.intake,
            selected.selected,
            selected.duplicates,
            Some(selected.aliases),
        )
    } else {
        let intake = intake(&root, &candidate, &reviews(&rev)?, None)?;
        let (chosen, removed) = select(&intake.docs, &hist_meta)?;
        (intake, chosen, removed, None)
    };
    let out = PathBuf::from(&args[7]);
    let parent = out.parent().ok_or("missing parent")?;
    let parent = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    exact_existing(parent)?;
    if !out.is_absolute()
        || out.file_name().is_none()
        || out.starts_with(&root)
        || root.starts_with(&out)
        || parent.join(out.file_name().unwrap()).as_os_str() != out.as_os_str()
    {
        return fail("output root overlaps input, or path alias");
    }
    if !parent.is_dir() {
        return fail("parent must exist");
    }
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let temp = parent.join(format!(".corpus-r0-partial-{}-{stamp}", std::process::id()));
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    builder.mode(0o700);
    builder.create(&temp)?;
    // Only the stage newly created by this invocation can be cleaned. Interrupted stages never count as committed.
    let result = (|| -> R<()> {
        export(
            &temp,
            &intake,
            &chosen,
            &removed,
            &hist,
            InputPins {
                candidate: &args[2],
                review: &args[4],
                seen: &args[6],
            },
        )?;
        if let Some(aliases) = alias_witness.as_ref() {
            write_file(&temp, "global-aliases.tsv", aliases.as_bytes())?;
            let witness=format!("schema\tSML_CORPUS_FACTORY_GLOBAL_FIXTURE_R4\ninput_sha256\t{}\nlanguage_sha256\t{}\nreconciliation_sha256\t{}\nall_aliases_sha256\t{}\nindependent_complete_graph_bounded\ttrue\nhistory_coverage_verified\tfalse\nproduction_admitted\tfalse\ntraining_started\tfalse\n",args[2],args[9],args[11],h(aliases.as_bytes()));
            write_file(&temp, "global-receipt.tsv", witness.as_bytes())?;
        }
        match fs::symlink_metadata(&out) {
            Ok(meta) => {
                if !meta.is_dir() || !identical(&temp, &out)? {
                    return fail("existing committed output differs");
                }
                fs::remove_dir_all(&temp)?;
                println!("CORPUS_FACTORY_REUSED");
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                fs::rename(&temp, &out)?;
                println!("CORPUS_FACTORY_COMMITTED");
            }
            Err(e) => return Err(e.into()),
        };
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&temp);
    }
    result
}
fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args == ["--policy"] {
        print!("{POLICY}");
        return;
    }
    if let Err(err) = run(&args) {
        eprintln!("CORPUS_FACTORY_REFUSED: {err}");
        std::process::exit(2)
    }
}
