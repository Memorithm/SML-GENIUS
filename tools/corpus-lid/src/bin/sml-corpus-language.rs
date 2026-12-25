#![forbid(unsafe_code)]
use whatlang::{detect, Lang, Script};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Fr,
    En,
    Other,
    Mixed,
    Unknown,
    CodeOnly,
    Malformed,
}
fn label(s: &str) -> (Verdict, f64) {
    match detect(s) {
        Some(v) if v.is_reliable() => (
            match (v.lang(), v.script()) {
                (Lang::Fra, Script::Latin) => Verdict::Fr,
                (Lang::Eng, Script::Latin) => Verdict::En,
                _ => Verdict::Other,
            },
            v.confidence(),
        ),
        Some(v) => (Verdict::Unknown, v.confidence()),
        None => (Verdict::Unknown, 0.0),
    }
}
fn inline(line: &str) -> Result<String, Verdict> {
    let mut out = String::new();
    let mut active: Option<usize> = None;
    let mut it = line.chars().peekable();
    while let Some(c) = it.next() {
        if c == '`' {
            let mut n = 1;
            while it.peek() == Some(&'`') {
                it.next();
                n += 1;
            }
            match active {
                None => {
                    active = Some(n);
                    out.push(' ');
                }
                Some(k) if k == n => {
                    active = None;
                    out.push(' ');
                }
                Some(_) => {}
            }
        } else if active.is_none() {
            out.push(c);
        }
    }
    if active.is_some() {
        Err(Verdict::Malformed)
    } else {
        Ok(out)
    }
}
fn extract(text: &str) -> Result<(Vec<String>, usize), Verdict> {
    let mut fence: Option<(u8, usize)> = None;
    let mut clean = Vec::new();
    let mut code_lines = 0;
    for raw in text.lines() {
        let t = raw.trim_start();
        let b = t.as_bytes();
        let marker = b.first().copied().unwrap_or(0);
        let run = b.iter().take_while(|&&x| x == marker).count();
        if (marker == b'`' || marker == b'~') && run >= 3 {
            if let Some((m, n)) = fence {
                if marker == m && run >= n && t[run..].trim().is_empty() {
                    fence = None;
                }
            } else {
                fence = Some((marker, run));
            }
            code_lines += 1;
            continue;
        }
        if fence.is_some() {
            code_lines += 1;
            continue;
        }
        let clean_line = inline(t)?;
        let t = clean_line.trim();
        if t.starts_with('|')
            || t.starts_with("$ ")
            || t.starts_with("//")
            || t.starts_with("#include")
            || (t.starts_with("fn ") && t.contains('('))
            || (t.starts_with("def ") && t.contains('('))
            || (t.starts_with("SELECT ") && t.contains(" FROM "))
            || t.contains("=>")
            || t.contains("::")
            || t.contains('{')
            || t.contains('}')
            || t.ends_with(';')
        {
            code_lines += 1;
            continue;
        }
        for word in t.split_whitespace() {
            let cp = word.chars().count();
            let letters = word.chars().filter(|c| c.is_alphabetic()).count();
            if cp > 0
                && letters >= 2
                && letters * 4 >= cp * 3
                && !word.contains("http")
                && !word.contains('_')
                && !word.contains('/')
                && cp <= 64
            {
                clean.push(word.to_string());
            }
        }
    }
    if fence.is_some() {
        return Err(Verdict::Malformed);
    }
    Ok((clean, code_lines))
}
fn guarded(text: &str) -> (Verdict, usize, usize) {
    let (words, code) = match extract(text) {
        Ok(x) => x,
        Err(v) => return (v, 0, 0),
    };
    if words.len() < 48 {
        return (
            if code > 0 && words.len() < 16 {
                Verdict::CodeOnly
            } else {
                Verdict::Unknown
            },
            words.len(),
            code,
        );
    }
    let full = label(&words.join(" ")).0;
    let mut labels = Vec::new();
    let mut at = 0;
    while at < words.len() {
        let end = if words.len() - at <= 60 {
            words.len()
        } else {
            at + 40
        };
        let v = label(&words[at..end].join(" ")).0;
        labels.push(v);
        at = end;
    }
    let has_fr = labels.contains(&Verdict::Fr);
    let has_en = labels.contains(&Verdict::En);
    let has_other = labels.contains(&Verdict::Other);
    let result = if (has_fr && has_en) || (has_other && (has_fr || has_en)) {
        Verdict::Mixed
    } else if matches!(full, Verdict::Fr | Verdict::En) && labels.iter().all(|v| *v == full) {
        full
    } else if full == Verdict::Other && labels.iter().all(|v| *v == Verdict::Other) {
        Verdict::Other
    } else {
        Verdict::Unknown
    };
    (result, words.len(), code)
}
use sha::{hex, sha256};
use sml_core::elastic_ngram_paged_sha as sha;
use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{env, fs};
type R<T> = Result<T, Box<dyn std::error::Error>>;
const HEADER:&str="document\tpath\tbytes\tsha256\tsource\trevision\turl\ttitle\tcreator\tauthor_group\tsource_family\ttranslation_group\tlanguage\tdomain\tlicense\n";
const POLICY:&str="SML_CORPUS_LANGUAGE_R3\nwhatlang=0.18.0;crate_sha256=f5e8f38b596e2a359b755342473520a99421e43658548c79489ee221b728c107;profile_sha256=4cd95030307b7987a20f2e805d84e270d0e4e79938383901ef5e717ca86164bf;all_languages;strict_guard_reliable_gt_0.9;prose_min_words_48;window_40_tail_max_60;all_windows_agree;fence_inline_code_and_obvious_logs_excluded;language_only;no_split_or_rights_admission\n";
const MAX_ROWS: usize = 8192;
const MAX_BODY: u64 = 256 * 1024;
const MAX_TOTAL: u64 = 64 * 1024 * 1024;
const MAX_TABLE: u64 = 16 * 1024 * 1024;
fn fail<T>(s: &str) -> R<T> {
    Err(s.into())
}
fn digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        && s.bytes().any(|c| c != b'0')
        && sha::parse_hex(s).is_some()
}
fn token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        && s != "."
        && s != ".."
}
fn file(path: &Path) -> R<fs::File> {
    if !path.is_absolute() || path.canonicalize()? != path || !fs::symlink_metadata(path)?.is_file()
    {
        return fail("nonregular or alias input");
    }
    let f = fs::File::open(path)?;
    if !f.metadata()?.is_file() {
        return fail("nonregular opened input");
    }
    Ok(f)
}
fn read(path: &Path, cap: u64) -> R<Vec<u8>> {
    let mut b = Vec::new();
    file(path)?.take(cap + 1).read_to_end(&mut b)?;
    if b.is_empty() || b.len() as u64 > cap {
        return fail("empty or bounded input exceeded");
    }
    Ok(b)
}
fn stage(out: &Path) -> R<PathBuf> {
    if !out.is_absolute()
        || out.exists()
        || out.is_symlink()
        || out.parent().ok_or("output parent")?.canonicalize()? != out.parent().unwrap()
    {
        return fail("output alias or already exists");
    }
    let id = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let p = out
        .parent()
        .unwrap()
        .join(format!(".sml-lid-{}-{id}", std::process::id()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(&p)?;
    }
    #[cfg(not(unix))]
    fs::create_dir(&p)?;
    Ok(p)
}
fn write(path: &Path, data: &[u8]) -> R<()> {
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    f.write_all(data)?;
    f.sync_all()?;
    Ok(())
}
fn check(root: &Path, pin: &str, out: &Path, max_rows: usize, cap: u64) -> R<()> {
    if !digest(pin)
        || max_rows == 0
        || max_rows > MAX_ROWS
        || cap == 0
        || cap > MAX_TOTAL
        || !root.is_absolute()
        || root.canonicalize()? != root
        || !root.is_dir()
        || out.starts_with(root)
        || root.starts_with(out)
    {
        return fail("candidate bounds or alias/overlap");
    }
    let table = read(&root.join("candidates.tsv"), MAX_TABLE)?;
    if hex(&sha256(&table)) != pin {
        return fail("candidate table pin mismatch before body read");
    }
    let text = std::str::from_utf8(&table)?;
    if !text.starts_with(HEADER) || !text.ends_with('\n') || text.contains('\r') {
        return fail("candidate table framing");
    }
    let mut ids = BTreeSet::new();
    let mut paths = BTreeSet::new();
    let mut count = 0;
    let mut total = 0;
    let mut matched = 0;
    let mut refused = 0;
    let mut body_output = Vec::new();
    body_output.extend_from_slice(b"document\trow_sha256\tbody_sha256\tdeclared_language\traw_verdict\traw_confidence\tguarded_verdict\tprose_words\tcode_lines\tstatus\n");
    for row in text[HEADER.len()..].lines() {
        count += 1;
        if count > max_rows {
            return fail("candidate row limit");
        }
        let c = row.split('\t').collect::<Vec<_>>();
        if c.len() != 15 || !token(c[0]) || !token(c[12]) || !digest(c[3]) {
            return fail("candidate row metadata");
        }
        if !ids.insert(c[0])
            || !paths.insert(c[1])
            || c[1].is_empty()
            || c[1].chars().any(|x| x.is_control() || x == '\\')
            || c[1]
                .split('/')
                .any(|p| p.is_empty() || p == "." || p == "..")
            || Path::new(c[1]).is_absolute()
        {
            return fail("duplicate or unsafe body path");
        }
        let bytes = c[2].parse::<u64>()?;
        if !(128..=MAX_BODY).contains(&bytes) || bytes > cap - total {
            return fail("candidate body budget");
        }
        let data = read(&root.join(c[1]), bytes)?;
        if data.len() as u64 != bytes || hex(&sha256(&data)) != c[3] {
            return fail("candidate body pin mismatch");
        }
        total += bytes;
        let prose = std::str::from_utf8(&data)?;
        let (raw, conf) = label(prose);
        let (guard, words, code) = guarded(prose);
        let agrees =
            (c[12] == "fr" && guard == Verdict::Fr) || (c[12] == "en" && guard == Verdict::En);
        let status = if agrees {
            matched += 1;
            "LANGUAGE_MATCH_PENDING_RIGHTS_AND_DOMAIN"
        } else {
            refused += 1;
            "LANGUAGE_ABSTAIN_OR_MISMATCH"
        };
        writeln!(
            &mut body_output,
            "{}\t{}\t{}\t{}\t{raw:?}\t{conf:.6}\t{guard:?}\t{words}\t{code}\t{status}",
            c[0],
            hex(&sha256(row.as_bytes())),
            c[3],
            c[12]
        )?;
    }
    if count == 0 || count != matched + refused {
        return fail("empty or incomplete result");
    }
    let t = stage(out)?;
    write(&t.join("observations.tsv"), &body_output)?;
    write(&t.join("policy.txt"), POLICY.as_bytes())?;
    let receipt=format!("schema\tSML_CORPUS_LANGUAGE_OBSERVATION_R3\ninput_sha256\t{pin}\npolicy_sha256\t{}\nobservations_sha256\t{}\ndocuments\t{count}\nbody_bytes\t{total}\nmatched\t{matched}\nrefused\t{refused}\nrights_admitted\tfalse\ndomain_admitted\tfalse\nsplit_admitted\tfalse\ntraining_started\tfalse\n",hex(&sha256(POLICY.as_bytes())),hex(&sha256(&body_output)));
    write(&t.join("receipt.tsv"), receipt.as_bytes())?;
    fs::File::open(&t)?.sync_all()?;
    if out.exists() || out.is_symlink() {
        return fail("output appeared");
    }
    fs::rename(&t, out)?;
    fs::File::open(out.parent().ok_or("parent")?)?.sync_all()?;
    println!("LANGUAGE_OBSERVATION_COMMITTED documents={count} matched={matched} refused={refused} bytes={total} no_admission=true");
    Ok(())
}
fn main() -> R<()> {
    let a = env::args().skip(1).collect::<Vec<_>>();
    match a.first().map(String::as_str) {
        Some("--policy") if a.len() == 1 => {
            print!("{POLICY}");
            Ok(())
        }
        Some("check") if a.len() == 6 => check(
            Path::new(&a[1]),
            &a[2],
            Path::new(&a[3]),
            a[4].parse()?,
            a[5].parse()?,
        ),
        _ => fail("check ROOT CANDIDATE_SHA OUT MAX_ROWS BYTE_CAP | --policy"),
    }
}
