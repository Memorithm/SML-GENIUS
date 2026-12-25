#![forbid(unsafe_code)]
//! Audit a supplied exposure roster; a structural pass never establishes historical completeness.
use sml_core::elastic_ngram_paged_sha::{hex, sha256, Sha256};
use std::{
    env, fs,
    io::{BufRead, BufReader, Read},
    path::Path,
};
const HEADER: &str = "document\tsource_family\tauthor_group\tcontent_sha256\tnormalized_sha256\tnear_duplicate_group\trights_review\tbytes";
const MAX_ROWS: usize = 2_000_000;
const MAX_LINE: u64 = 4096;
const MAX_BYTES: u64 = 768 * 1024 * 1024;
type R<T> = Result<T, Box<dyn std::error::Error>>;
fn fail<T>(s: &str) -> R<T> {
    Err(s.into())
}
fn pin(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && s.bytes().any(|b| b != b'0')
}
fn token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}
fn hash(s: &str) -> String {
    hex(&sha256(s.as_bytes()))
}
#[derive(Default, Debug, PartialEq, Eq)]
struct Audit {
    rows: usize,
    placeholder_content: usize,
    placeholder_normalized: usize,
    one_byte: usize,
    usable_hash_rows: usize,
    total_read: u64,
}
impl Audit {
    fn complete_content_shape(&self) -> bool {
        self.rows > 0 && self.rows == self.usable_hash_rows
    }
}
fn line(reader: &mut impl BufRead, h: &mut Sha256, n: &mut u64, buf: &mut String) -> R<bool> {
    buf.clear();
    let read = reader.take(MAX_LINE + 1).read_line(buf)?;
    if read == 0 {
        return Ok(false);
    }
    if read as u64 > MAX_LINE || !buf.ends_with('\n') || buf.contains('\r') {
        return fail("invalid line bound or newline");
    }
    *n = n.checked_add(read as u64).ok_or("read overflow")?;
    if *n > MAX_BYTES {
        return fail("byte cap");
    }
    h.update(buf.as_bytes());
    buf.pop();
    Ok(true)
}
fn audit(reader: &mut impl BufRead, expected: &str, policy: &str) -> R<Audit> {
    if !pin(expected) || !pin(policy) {
        return fail("invalid independently supplied pin");
    }
    let mut out = Audit::default();
    let mut h = Sha256::default();
    let mut buf = String::new();
    if !line(reader, &mut h, &mut out.total_read, &mut buf)?
        || buf != format!("SML_COHORT_METADATA_V1\tSEEN\t{policy}")
    {
        return fail("role or policy mismatch");
    }
    if !line(reader, &mut h, &mut out.total_read, &mut buf)? || buf != HEADER {
        return fail("header mismatch");
    }
    let mut prev = String::new();
    while line(reader, &mut h, &mut out.total_read, &mut buf)? {
        out.rows += 1;
        if out.rows > MAX_ROWS {
            return fail("row cap");
        }
        let c: Vec<_> = buf.split('\t').collect();
        if c.len() != 8
            || ![c[0], c[1], c[2], c[5], c[6]].iter().all(|s| token(s))
            || !pin(c[3])
            || !pin(c[4])
            || c[0] <= prev.as_str()
            || !c[7].bytes().all(|b| b.is_ascii_digit())
        {
            return fail("invalid, duplicate or unsorted history row");
        }
        let size: u64 = c[7].parse()?;
        if size == 0 {
            return fail("zero history bytes");
        }
        prev = c[0].to_owned();
        // SMD-1 v1.3's historical compatibility export used these exact domain strings
        // for family-only matches, and wrote 1 in the byte field for every row.
        let content = c[3] == hash(&format!("seen-content|{}", c[0]));
        let normalized = c[4] == hash(&format!("seen-norm|{}", c[0]));
        out.placeholder_content += usize::from(content);
        out.placeholder_normalized += usize::from(normalized);
        out.one_byte += usize::from(size == 1);
        out.usable_hash_rows += usize::from(!content && !normalized && size > 1);
    }
    if hex(&h.finish()) != expected || out.rows == 0 {
        return fail("digest mismatch or empty roster");
    }
    Ok(out)
}
fn run() -> R<()> {
    let a: Vec<_> = env::args().skip(1).collect();
    if a.len() != 3 {
        return fail("usage: sml-corpus-history-audit SEEN.tsv SEEN_SHA POLICY_SHA");
    }
    let p = Path::new(&a[0]);
    if !p.is_absolute() || p.canonicalize()? != p || !fs::symlink_metadata(p)?.is_file() {
        return fail("nonregular input");
    }
    let f = fs::File::open(p)?;
    let meta = f.metadata()?;
    if meta.len() == 0 || meta.len() > MAX_BYTES {
        return fail("file bound");
    }
    let mut reader = BufReader::new(f);
    let result = audit(&mut reader, &a[1], &a[2])?;
    if meta.len() != result.total_read
        || reader.get_ref().metadata()?.modified()? != meta.modified()?
    {
        return fail("file changed");
    }
    println!("schema\tSML_CORPUS_HISTORY_AUDIT_R4\nseen_sha256\t{}\npolicy_sha256\t{}\nrows\t{}\nplaceholder_content\t{}\nplaceholder_normalized\t{}\nunit_byte_rows\t{}\nusable_content_shape_rows\t{}\ncontent_roster_shape_complete\t{}\nhistory_coverage_verified\tfalse\nnear_history_verified\tfalse\nsplit_admitted\tfalse\ntraining_started\tfalse",a[1],a[2],result.rows,result.placeholder_content,result.placeholder_normalized,result.one_byte,result.usable_hash_rows,result.complete_content_shape());
    if !result.complete_content_shape() {
        return fail("partial exposure roster; refuse admission");
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("CORPUS_HISTORY_REFUSED: {e}");
        std::process::exit(2);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    fn make(id: &str, c: &str, n: &str, bytes: u64) -> String {
        format!("{id}\tfamily\tauthor\t{c}\t{n}\tnear\tOWNED_REVIEWED\t{bytes}\n")
    }
    fn ledger(rows: &str) -> String {
        format!(
            "SML_COHORT_METADATA_V1\tSEEN\t{}\n{HEADER}\n{rows}",
            hash("policy")
        )
    }
    fn check(text: &str) -> R<Audit> {
        audit(&mut Cursor::new(text), &hash(text), &hash("policy"))
    }
    #[test]
    fn partial_legacy_never_passes() {
        let id = "seen-example";
        let t = ledger(&make(
            id,
            &hash(&format!("seen-content|{id}")),
            &hash(&format!("seen-norm|{id}")),
            1,
        ));
        let r = check(&t).unwrap();
        assert_eq!(
            (
                r.rows,
                r.placeholder_content,
                r.placeholder_normalized,
                r.one_byte,
                r.usable_hash_rows
            ),
            (1, 1, 1, 1, 0)
        );
        assert!(!r.complete_content_shape());
        let t = ledger(&make(id, &hash("actual"), &hash("normalized"), 1));
        assert!(!check(&t).unwrap().complete_content_shape());
    }
    #[test]
    fn actual_shape_is_not_coverage() {
        let t = ledger(&make("d1", &hash("actual"), &hash("norm"), 128));
        assert!(check(&t).unwrap().complete_content_shape());
        assert!(audit(&mut Cursor::new(&t), &hash("wrong"), &hash("policy")).is_err());
        assert!(audit(&mut Cursor::new(&t), &hash(&t), &hash("wrong")).is_err());
    }
    #[test]
    fn malformed_duplicates_order_and_bounds_refused() {
        let a = make("a", &hash("a"), &hash("A"), 128);
        let b = make("b", &hash("b"), &hash("B"), 128);
        assert!(check(&ledger(&format!("{a}{a}"))).is_err());
        assert!(check(&ledger(&format!("{b}{a}"))).is_err());
        assert!(check(&ledger(&make("a", &hash("a"), &hash("A"), 0))).is_err());
        assert!(check(&ledger("")).is_err());
        assert!(check(&ledger(&a.replace('\n', ""))).is_err());
        assert!(check(&ledger(&format!("{}\n", "x".repeat(4097)))).is_err());
    }
}
