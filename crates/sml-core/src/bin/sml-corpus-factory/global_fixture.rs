//! Bounded global witness. No production admission or sealed TEST access.
use super::*;

const LANG_HEADER: &str = "document\trow_sha256\tbody_sha256\tdeclared_language\traw_verdict\traw_confidence\tguarded_verdict\tprose_words\tcode_lines\tstatus";
const RECON_HEADER: &str = "document_sha256\tcomponent_sha256\thistory_mask\tdecision";
fn global_id(id: &str) -> String {
    let mut b = b"SML_CORPUS_INDEX_KEY_V1\0\x00".to_vec();
    b.extend_from_slice(id.as_bytes());
    h(&b)
}
fn all_originals(root: &Path, candidates: &str) -> R<Vec<Doc>> {
    let mut docs = Vec::new();
    let mut paths = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let (mut bytes, mut ngrams) = (0usize, 0usize);
    for row in table(candidates, INPUT_HEADER, 15)? {
        let c: Vec<_> = row.split('\t').map(str::to_owned).collect();
        if !token(&c[0])
            || !good_path(&c[1])
            || !digest(&c[3])
            || ![&c[9], &c[10], &c[11]].into_iter().all(|s| token(s))
            || !paths.insert(c[1].clone())
            || !ids.insert(c[0].clone())
        {
            return fail("bad global candidate identity or group");
        }
        let n: usize = c[2].parse()?;
        bytes = bytes.checked_add(n).ok_or("global byte overflow")?;
        if !(MIN_DOC_BYTES..=MAX_DOC_BYTES).contains(&n) || bytes > MAX_INPUT_BYTES {
            return fail("global body cap");
        }
        let body = bound_read(&root.join(&c[1]), MAX_DOC_BYTES)?;
        if body.len() != n || h(&body) != c[3] {
            return fail("global body hash mismatch");
        }
        let text = std::str::from_utf8(&body)?;
        let norm = normalized(text);
        if norm.split_whitespace().count() < 5 {
            return fail("global candidate has too few words");
        }
        let sh = shingles(&norm);
        ngrams = ngrams
            .checked_add(sh.len())
            .ok_or("global shingle overflow")?;
        if ngrams > MAX_SHINGLES {
            return fail("global shingle cap");
        }
        docs.push(Doc {
            row: row.into(),
            digest: c[3].clone(),
            norm: h(norm.as_bytes()),
            keys: c,
            body,
            shingles: sh,
            label: String::new(),
            reviewer: String::new(),
            evidence: String::new(),
        });
    }
    docs.sort_by(|a, b| a.id().cmp(b.id()));
    Ok(docs)
}
fn language_roster(docs: &[Doc], obs: &str) -> R<BTreeSet<String>> {
    let index: BTreeMap<_, _> = docs.iter().map(|d| (d.id(), d)).collect();
    let mut seen = BTreeSet::new();
    let mut matches = BTreeSet::new();
    for row in table(obs, LANG_HEADER, 10)? {
        let c: Vec<_> = row.split('\t').collect();
        let d = index.get(c[0]).ok_or("unknown language identity")?;
        if !seen.insert(c[0])
            || c[1] != h(d.row.as_bytes())
            || c[2] != d.digest
            || c[3] != d.keys[12]
        {
            return fail("language roster mismatch");
        }
        let agrees = matches!((c[3], c[6]), ("fr", "Fr") | ("en", "En"));
        if agrees && c[9] == "LANGUAGE_MATCH_PENDING_RIGHTS_AND_DOMAIN" {
            matches.insert(c[0].to_owned());
        } else if agrees || c[9] != "LANGUAGE_ABSTAIN_OR_MISMATCH" {
            return fail("inconsistent language verdict");
        }
    }
    if seen.len() != docs.len() {
        return fail("language roster incomplete");
    }
    Ok(matches)
}
fn global_components(
    docs: &[Doc],
    components: &mut Dsu,
    reconcile: &str,
) -> R<BTreeMap<usize, String>> {
    let mut minima = BTreeMap::<usize, String>::new();
    let mut expected = BTreeMap::<String, usize>::new();
    for (i, d) in docs.iter().enumerate() {
        let id = global_id(d.id());
        let root = components.find(i);
        minima
            .entry(root)
            .and_modify(|m| {
                if id < *m {
                    *m = id.clone();
                }
            })
            .or_insert_with(|| id.clone());
        expected.insert(id, root);
    }
    let mut previous = "";
    for row in table(reconcile, RECON_HEADER, 4)? {
        let c: Vec<_> = row.split('\t').collect();
        if c[0] <= previous || c[2] != "0" || c[3] != "PENDING_REVIEW" {
            return fail("historical or conflicting reconciliation; fixture cannot reassign roles");
        }
        previous = c[0];
        let root = expected
            .remove(c[0])
            .ok_or("unknown or duplicate reconciliation identity")?;
        if c[1] != minima[&root] {
            return fail("global reconciliation differs from independent complete graph");
        }
    }
    if !expected.is_empty() {
        return fail("global reconciliation incomplete");
    }
    Ok(minima)
}
fn validate_fixture_history(text: &str) -> R<()> {
    // Legacy SMD-1 placeholder format is known to be partial. Structural success is not historical coverage.
    for row in text.lines().skip(2) {
        let c: Vec<_> = row.split('\t').collect();
        if c.len() != 8
            || c[7].parse::<u64>()? <= 1
            || c[3] == h(format!("seen-content|{}", c[0]).as_bytes())
            || c[4] == h(format!("seen-norm|{}", c[0]).as_bytes())
        {
            return fail("partial exposure roster; fixture export refused");
        }
    }
    Ok(())
}
pub(super) struct GlobalSelection {
    pub intake: Intake,
    pub selected: Vec<Selection>,
    pub duplicates: Vec<DuplicateRecord>,
    pub aliases: String,
}
fn select_global(
    original: &[Doc],
    intake: Intake,
    history: &History,
    reconcile: &str,
) -> R<GlobalSelection> {
    // Independently compute the exact graph over all originals, including denied aliases.
    let (mut components, mut dedup) = partition(original)?;
    let minima = global_components(original, &mut components, reconcile)?;
    let approved: BTreeMap<_, _> = intake
        .docs
        .iter()
        .enumerate()
        .map(|(i, d)| (d.id(), i))
        .collect();
    let mut members = BTreeMap::<usize, Vec<usize>>::new();
    let mut reps = BTreeMap::<usize, usize>::new();
    let mut seen_groups = BTreeSet::new();
    for (i, d) in original.iter().enumerate() {
        let root = components.find(i);
        let group = format!("c-{}", minima[&root]);
        if [d.id(), d.family(), d.author(), &d.digest, &d.norm, &group]
            .into_iter()
            .enumerate()
            .any(|(k, key)| history.keys.contains(&(k, key.into())))
        {
            seen_groups.insert(root);
        }
        if approved.contains_key(d.id()) {
            members.entry(root).or_default().push(i);
            reps.entry(dedup.find(i)).or_insert(i);
        }
    }
    let mut safe: Vec<_> = members
        .keys()
        .filter(|r| !seen_groups.contains(r))
        .map(|&r| (h(minima[&r].as_bytes()), r))
        .collect();
    safe.sort();
    if safe.len() < 3 {
        return fail("not enough unexposed independent global components");
    }
    let target = (members.len() / 10).max(1).min((safe.len() - 1) / 2);
    let devs: BTreeSet<_> = safe.iter().take(target).map(|p| p.1).collect();
    let tests: BTreeSet<_> = safe.iter().skip(target).take(target).map(|p| p.1).collect();
    let role_for = |root| {
        if tests.contains(&root) {
            Role::Test
        } else if devs.contains(&root) {
            Role::Dev
        } else {
            Role::Train
        }
    };
    let (mut selected, mut duplicates) = (Vec::new(), Vec::new());
    let mut aliases =
        String::from("document\trow_sha256\tcomponent\tapproved_representative\trole\n");
    for (i, d) in original.iter().enumerate() {
        let root = components.find(i);
        let group = format!("c-{}", minima[&root]);
        let rep = reps
            .get(&dedup.find(i))
            .map(|&j| original[j].id())
            .unwrap_or("-");
        let role = role_for(root);
        let assigned = if let Some(&j) = approved.get(d.id()) {
            if rep == d.id() {
                selected.push(Selection {
                    index: j,
                    role,
                    group: group.clone(),
                });
            } else {
                duplicates.push((d.id().into(), rep.into()));
            }
            role.label()
        } else {
            "WITHHELD"
        };
        aliases.push_str(&format!(
            "{}\t{}\t{group}\t{rep}\t{assigned}\n",
            d.id(),
            h(d.row.as_bytes())
        ));
    }
    selected.sort_by_key(|s| s.index);
    duplicates.sort();
    if [Role::Train, Role::Dev, Role::Test]
        .iter()
        .any(|r| !selected.iter().any(|s| s.role == *r))
    {
        return fail("empty global split after dedup");
    }
    Ok(GlobalSelection {
        intake,
        selected,
        duplicates,
        aliases,
    })
}
pub(super) fn select_witness(
    root: &Path,
    candidate: &str,
    reviews: &BTreeMap<String, Review>,
    hist_text: &str,
    hist: &History,
    observations: &str,
    reconcile: &str,
) -> R<GlobalSelection> {
    validate_fixture_history(hist_text)?;
    let originals = all_originals(root, candidate)?;
    let language = language_roster(&originals, observations)?;
    let admitted = intake(root, candidate, reviews, Some(&language))?;
    select_global(&originals, admitted, hist, reconcile)
}
