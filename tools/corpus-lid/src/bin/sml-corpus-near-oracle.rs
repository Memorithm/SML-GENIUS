#![forbid(unsafe_code)]
use sml_core::elastic_ngram_paged_sha::{hex, sha256};
use std::{
    collections::{BTreeSet, HashMap},
    env, fs,
    path::{Path, PathBuf},
    time::Instant,
};
type D = [u8; 32];
type R<T> = Result<T, Box<dyn std::error::Error>>;
const MAX_DOCS: usize = 1024;
const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_SHINGLES: usize = 3_000_000;
const MAX_CANDIDATES: usize = MAX_DOCS * (MAX_DOCS - 1) / 2;
const MAX_VISITS: u64 = 300_000_000;
fn fail<T>(s: &str) -> R<T> {
    Err(s.into())
}
fn read(path: &Path, cap: usize) -> R<Vec<u8>> {
    use std::io::Read;
    if !path.is_absolute() || path.canonicalize()? != path || !fs::symlink_metadata(path)?.is_file()
    {
        return fail("nonregular input");
    }
    let mut b = Vec::new();
    fs::File::open(path)?
        .take(cap as u64 + 1)
        .read_to_end(&mut b)?;
    if b.is_empty() || b.len() > cap {
        return fail("read bound");
    }
    Ok(b)
}
fn idhash(id: &str) -> String {
    let mut b = b"SML_CORPUS_INDEX_KEY_V1\0\x00".to_vec();
    b.extend_from_slice(id.as_bytes());
    hex(&sha256(&b))
}
fn prefix_len(n: usize) -> usize {
    n - (4 * n).div_ceil(5) + 1
}
fn length_ok(a: usize, b: usize) -> bool {
    5 * a.min(b) >= 4 * a.max(b)
}
fn inter<T: Ord>(a: &[T], b: &[T], work: &mut u64) -> R<usize> {
    let (mut i, mut j, mut n) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        *work += 1;
        if *work > MAX_VISITS {
            return fail("intersection work cap");
        }
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                n += 1;
                i += 1;
                j += 1;
            }
        }
    }
    Ok(n)
}
fn positive<T: Ord>(a: &[T], b: &[T], work: &mut u64) -> R<bool> {
    if !length_ok(a.len(), b.len()) {
        return Ok(false);
    }
    let n = inter(a, b, work)?;
    Ok(5 * n >= 4 * (a.len() + b.len() - n))
}
fn candidates<T: Ord + std::hash::Hash + Copy + Eq>(
    sets: &[Vec<T>],
) -> R<(BTreeSet<(usize, usize)>, u64)> {
    let mut postings: HashMap<T, Vec<usize>> = HashMap::new();
    let mut result = BTreeSet::new();
    let mut visits = 0u64;
    for (i, doc) in sets.iter().enumerate() {
        if doc.is_empty() {
            return fail("empty shingle set");
        }
        for &key in &doc[..prefix_len(doc.len())] {
            let prior = postings.entry(key).or_default();
            for &j in prior.iter() {
                visits += 1;
                if visits > MAX_VISITS {
                    return fail("prefix work bound");
                }
                if length_ok(doc.len(), sets[j].len()) {
                    result.insert((j, i));
                    if result.len() > MAX_CANDIDATES {
                        return fail("candidate cap");
                    }
                }
            }
            prior.push(i);
        }
    }
    Ok((result, visits))
}
fn selftest() -> R<usize> {
    let sets: Vec<Vec<u8>> = (1u16..256)
        .map(|mask| (0..8).filter(|i| mask & (1 << i) != 0).collect())
        .collect();
    let (c, _) = candidates(&sets)?;
    let mut w = 0;
    let mut checks = 0;
    for i in 0..sets.len() {
        for j in 0..i {
            if positive(&sets[i], &sets[j], &mut w)? && !c.contains(&(j, i)) {
                return fail("missed exact positive in exhaustive subset control");
            }
            checks += 1;
        }
    }
    Ok(checks)
}
fn main() -> R<()> {
    let a = env::args().skip(1).collect::<Vec<_>>();
    if a.len() != 5 {
        return fail("candidate-root candidate-pin proposal-tsv proposal-pin exact-output");
    };
    let root = Path::new(&a[0]);
    let table = read(&root.join("candidates.tsv"), MAX_BYTES)?;
    if hex(&sha256(&table)) != a[1] {
        return fail("candidate pin");
    }
    let mut sets = Vec::new();
    let mut ids = Vec::new();
    let mut total = 0;
    let mut shingles = 0;
    let mut seen = BTreeSet::new();
    let header="document\tpath\tbytes\tsha256\tsource\trevision\turl\ttitle\tcreator\tauthor_group\tsource_family\ttranslation_group\tlanguage\tdomain\tlicense\n";
    let txt = std::str::from_utf8(&table)?;
    if !txt.starts_with(header) || !txt.ends_with('\n') {
        return fail("candidate header");
    }
    for row in txt[header.len()..].lines() {
        let p = row.split('\t').collect::<Vec<_>>();
        if p.len() != 15
            || sets.len() >= MAX_DOCS
            || !seen.insert(p[0])
            || p[1]
                .split('/')
                .any(|x| x.is_empty() || x == ".." || x == ".")
            || Path::new(p[1]).is_absolute()
        {
            return fail("candidate identity/path");
        }
        let n = p[2].parse::<usize>()?;
        if n == 0 || n > 262144 || n > MAX_BYTES - total {
            return fail("body bound");
        }
        let b = read(&root.join(p[1]), n)?;
        if b.len() != n || hex(&sha256(&b)) != p[3] {
            return fail("body hash");
        }
        total += n;
        let text = std::str::from_utf8(&b)?;
        let norm = text
            .split_whitespace()
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
            .join(" ");
        let words = norm.split(' ').collect::<Vec<_>>();
        if words.len() < 5 {
            return fail("too few words");
        }
        let mut s: Vec<D> = words
            .windows(5)
            .map(|w| sha256(w.join(" ").as_bytes()))
            .collect();
        s.sort_unstable();
        s.dedup();
        shingles += s.len();
        if shingles > MAX_SHINGLES {
            return fail("shingle cap");
        }
        sets.push(s);
        ids.push(idhash(p[0]));
    }
    let checked = selftest()?;
    let start = Instant::now();
    let (cand, prefix_visits) = candidates(&sets)?;
    let mut work = 0;
    let mut exact = BTreeSet::new();
    for &(i, j) in &cand {
        if positive(&sets[i], &sets[j], &mut work)? {
            let mut p = [ids[i].clone(), ids[j].clone()];
            p.sort();
            exact.insert(p);
        }
    }
    // Independent exhaustive scalar parity on a fixed first 64 rows; full corpus
    // completeness follows the prefix lemma, not approximation.
    let mut oracle_sample = 0;
    for i in 0..sets.len().min(64) {
        for j in 0..i {
            let truth = positive(&sets[i], &sets[j], &mut work)?;
            let mut p = [ids[i].clone(), ids[j].clone()];
            p.sort();
            if exact.contains(&p) != truth {
                return fail("sample exhaustive parity");
            }
            oracle_sample += 1;
        }
    }
    let prop = read(Path::new(&a[2]), 4 * 1024 * 1024)?;
    if hex(&sha256(&prop)) != a[3] {
        return fail("proposals pin");
    }
    let t = std::str::from_utf8(&prop)?;
    let mut lines = t.lines();
    if lines.next() != Some("left_document_sha256\tright_document_sha256") {
        return fail("proposals header");
    }
    let mut candidates_set = BTreeSet::new();
    for line in lines {
        let p = line.split('\t').collect::<Vec<_>>();
        if p.len() != 2
            || p[0] >= p[1]
            || !ids.iter().any(|x| x == p[0])
            || !ids.iter().any(|x| x == p[1])
            || !candidates_set.insert([p[0].to_owned(), p[1].to_owned()])
        {
            return fail("proposal identity");
        }
    }
    let found = exact.intersection(&candidates_set).count();
    let missed = exact.len() - found;
    let dest = PathBuf::from(&a[4]);
    if !dest.is_absolute() || dest.exists() || dest.is_symlink() {
        return fail("output exists or alias");
    }
    let parent = dest.parent().ok_or("output parent")?;
    if parent.canonicalize()? != parent {
        return fail("output alias");
    }
    let tmp = parent.join(format!(
        ".sml-near-oracle-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)?;
    use std::io::Write;
    writeln!(f, "left_document_sha256\tright_document_sha256")?;
    for [a, b] in &exact {
        writeln!(f, "{a}\t{b}")?;
    }
    f.sync_all()?;
    drop(f);
    if dest.exists() || dest.is_symlink() {
        return fail("output appeared");
    }
    fs::rename(&tmp, &dest)?;
    fs::File::open(parent)?.sync_all()?;
    println!("DILA_EXACT_PREFIX_ORACLE_OK documents={} logical_pairs={} shingle_entries={shingles} prefix_candidates={} prefix_visits={prefix_visits} intersection_work={work} exact_positive={} minhash_candidates={} found={found} missed={missed} subset_checks={checked} sample_exhaustive_pairs={oracle_sample} exact_cpu_seconds={:.3} rights_admitted=false training_started=false",sets.len(),sets.len()*(sets.len()-1)/2,cand.len(),exact.len(),candidates_set.len(),start.elapsed().as_secs_f64());
    Ok(())
}
