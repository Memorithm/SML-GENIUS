#![forbid(unsafe_code)]

// Metadata-only research witness. This file never opens a corpus or model.
use sml_tutor::hash::Digest;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
// Sized for the existing 262,144-row budget: a typical row (opaque ids plus two
// SHA-256 fields) is ~250-300 bytes, so 8 MiB refused cohorts above ~29k
// documents while the native trainer admits 100,000 files.
const MAX_RECEIPT_BYTES: usize = 64 * 1024 * 1024;
const MAX_NATIVE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Split {
    Train,
    Dev,
    Test,
    Seen, // historical exposure; never a source of prospective TEST
}

impl Split {
    fn label(self) -> &'static str {
        match self {
            Self::Train => "TRAIN",
            Self::Dev => "DEV",
            Self::Test => "TEST",
            Self::Seen => "SEEN",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Train => 0,
            Self::Dev => 1,
            Self::Test => 2,
            Self::Seen => 3,
        }
    }
}

#[derive(Clone, Debug)]
struct Row<'a> {
    split: Split,
    document: &'a str,
    source_family: &'a str,
    author_group: &'a str,
    content_sha256: &'a str,
    normalized_sha256: &'a str,
    near_duplicate_group: &'a str,
    rights_review: &'a str,
    bytes: u64,
}

#[derive(Debug, Eq, PartialEq)]
enum Reject {
    EmptySplit,
    Metadata,
    DuplicateDocument,
    DuplicateContent,
    CrossSplit,
    HistoricalTestOverlap,
    Budget,
    Receipt,
    Pin,
    Io,
}

#[derive(Debug, Eq, PartialEq)]
struct Summary {
    documents: [usize; 4],
    bytes: [u64; 4],
}

fn id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}
fn sha(s: &str) -> bool {
    s.len() == 64
        && s.bytes().any(|b| b != b'0')
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn check(rows: &[Row<'_>]) -> Result<Summary, Reject> {
    if rows.len() > 262_144 {
        return Err(Reject::Budget);
    }
    let mut result = Summary {
        documents: [0; 4],
        bytes: [0; 4],
    };
    let mut documents = BTreeSet::new();
    let mut prospective_hashes = BTreeSet::new();
    let mut groups = BTreeMap::<(usize, &str), u8>::new();
    for row in rows {
        if !id(row.document)
            || !id(row.source_family)
            || !id(row.author_group)
            || !sha(row.content_sha256)
            || !sha(row.normalized_sha256)
            || !id(row.near_duplicate_group)
            || !id(row.rights_review)
            || row.bytes == 0
        {
            return Err(Reject::Metadata);
        }
        let split = row.split.index();
        if !documents.insert((row.split == Split::Seen, row.document)) {
            return Err(Reject::DuplicateDocument);
        }
        if row.split != Split::Seen && !prospective_hashes.insert(row.content_sha256) {
            return Err(Reject::DuplicateContent);
        }
        result.documents[split] += 1;
        result.bytes[split] = result.bytes[split]
            .checked_add(row.bytes)
            .ok_or(Reject::Budget)?;
        for (domain, key) in [
            row.document,
            row.source_family,
            row.author_group,
            row.content_sha256,
            row.normalized_sha256,
            row.near_duplicate_group,
        ]
        .into_iter()
        .enumerate()
        {
            *groups.entry((domain, key)).or_default() |= 1 << split;
        }
    }
    if result.documents[..3].contains(&0) || result.documents[3] == 0 {
        return Err(Reject::EmptySplit);
    }
    let test = 1 << Split::Test.index();
    let seen = 1 << Split::Seen.index();
    for mask in groups.values() {
        if mask & (test | seen) == (test | seen) {
            return Err(Reject::HistoricalTestOverlap);
        }
        if (mask & !seen).count_ones() > 1 {
            return Err(Reject::CrossSplit);
        }
    }
    Ok(result)
}

const COLUMNS: &str = "document	source_family	author_group	content_sha256	normalized_sha256	near_duplicate_group	rights_review	bytes";

fn canonical_pin(raw: &str) -> Result<[u8; 32], Reject> {
    if !sha(raw) {
        return Err(Reject::Pin);
    }
    let pin = Digest::from_hex(raw).ok_or(Reject::Pin)?.0;
    if pin == [0; 32] {
        return Err(Reject::Pin);
    }
    Ok(pin)
}

fn parse_receipt<'a>(
    input: &'a [u8],
    pinned: [u8; 32],
    policy: &str,
    split: Split,
) -> Result<Vec<Row<'a>>, Reject> {
    if input.is_empty() || input.len() > MAX_RECEIPT_BYTES {
        return Err(Reject::Budget);
    }
    if Digest::of(input).0 != pinned {
        return Err(Reject::Pin);
    }
    let text = std::str::from_utf8(input).map_err(|_| Reject::Receipt)?;
    let mut lines = text.strip_suffix('\n').ok_or(Reject::Receipt)?.split('\n');
    let header = format!("SML_COHORT_METADATA_V1	{}	{policy}", split.label());
    if lines.next() != Some(header.as_str()) || lines.next() != Some(COLUMNS) {
        return Err(Reject::Receipt);
    }
    let mut result = Vec::new();
    let mut last = "";
    for line in lines {
        let mut f = line.split('\t');
        let (
            Some(document),
            Some(source_family),
            Some(author_group),
            Some(content_sha256),
            Some(normalized_sha256),
            Some(near_duplicate_group),
            Some(rights_review),
            Some(bytes),
            None,
        ) = (
            f.next(),
            f.next(),
            f.next(),
            f.next(),
            f.next(),
            f.next(),
            f.next(),
            f.next(),
            f.next(),
        )
        else {
            return Err(Reject::Receipt);
        };
        if document <= last
            || bytes.starts_with('0')
            || bytes.is_empty()
            || !bytes.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(Reject::Receipt);
        }
        let bytes = bytes.parse().map_err(|_| Reject::Receipt)?;
        result.push(Row {
            split,
            document,
            source_family,
            author_group,
            content_sha256,
            normalized_sha256,
            near_duplicate_group,
            rights_review,
            bytes,
        });
        last = document;
    }
    Ok(result)
}

fn read_metadata(path: &Path, max_bytes: usize) -> Result<Vec<u8>, Reject> {
    if !fs::symlink_metadata(path)
        .map_err(|_| Reject::Io)?
        .is_file()
    {
        return Err(Reject::Io);
    }
    let f = File::open(path).map_err(|_| Reject::Io)?;
    if !f.metadata().map_err(|_| Reject::Io)?.is_file() {
        return Err(Reject::Io);
    }
    let mut input = Vec::new();
    f.take((max_bytes + 1) as u64)
        .read_to_end(&mut input)
        .map_err(|_| Reject::Io)?;
    if input.len() > max_bytes {
        return Err(Reject::Budget);
    }
    Ok(input)
}

fn verify(input: [&[u8]; 4], pins: [&str; 4], policy: &str) -> Result<Summary, Reject> {
    canonical_pin(policy)?;
    let mut used = BTreeSet::new();
    let mut all = Vec::new();
    for ((split, bytes), pin) in [Split::Train, Split::Dev, Split::Test, Split::Seen]
        .into_iter()
        .zip(input)
        .zip(pins)
    {
        let pinned = canonical_pin(pin)?;
        if !used.insert(pinned) {
            return Err(Reject::Pin);
        }
        all.extend(parse_receipt(bytes, pinned, policy, split)?);
    }
    check(&all)
}

fn cross_check_native_manifest(
    metadata: [&[u8]; 4],
    pins: [&str; 4],
    policy: &str,
    native: &[u8],
    native_pin: &str,
) -> Result<(), Reject> {
    const NATIVE_COLUMNS: &str = "role\tpath\tbytes\tsha256\trights_review";
    verify(metadata, pins, policy)?;
    if native.is_empty() || native.len() > MAX_NATIVE_BYTES {
        return Err(Reject::Budget);
    }
    if Digest::of(native).0 != canonical_pin(native_pin)? {
        return Err(Reject::Pin);
    }
    let mut expected = BTreeMap::new();
    for (i, split) in [Split::Train, Split::Dev].into_iter().enumerate() {
        for row in parse_receipt(metadata[i], canonical_pin(pins[i])?, policy, split)? {
            expected.insert(row.content_sha256, (split, row.bytes, row.rights_review));
        }
    }
    let source = std::str::from_utf8(native).map_err(|_| Reject::Receipt)?;
    let mut lines = source
        .strip_suffix('\n')
        .ok_or(Reject::Receipt)?
        .split('\n');
    if lines.next() != Some(NATIVE_COLUMNS) {
        return Err(Reject::Receipt);
    }
    let mut dev_started = false;
    let mut source_paths = BTreeSet::new();
    for line in lines {
        let f = line.split('\t').take(6).collect::<Vec<_>>();
        let [role, path, size, content, rights] = f.as_slice() else {
            return Err(Reject::Receipt);
        };
        let split = match *role {
            "TRAIN" if !dev_started => Split::Train,
            "DEV" => {
                dev_started = true;
                Split::Dev
            }
            _ => return Err(Reject::Receipt),
        };
        if !matches!(
            *rights,
            "OWNED_REVIEWED"
                | "PUBLIC_DOMAIN_REVIEWED"
                | "CC0_REVIEWED"
                | "CC_BY_ATTRIBUTION_REVIEWED"
                | "FR_OPEN_LICENSE_V2_ATTRIBUTION_REVIEWED"
                | "APACHE_2_0_ATTRIBUTION_REVIEWED"
                | "MIT_ATTRIBUTION_REVIEWED"
        ) || path.is_empty()
            || path.len() > 1024
            || path.chars().any(char::is_control)
            || path.contains(['\\', ':'])
            || path
                .split('/')
                .any(|p| p.is_empty() || p == "." || p == "..")
            || !source_paths.insert(*path)
        {
            return Err(Reject::Receipt);
        }
        let length: u64 = size.parse().map_err(|_| Reject::Receipt)?;
        if length.to_string() != *size
            || !(128..=2 * 1024 * 1024).contains(&length)
            || expected.remove(content) != Some((split, length, *rights))
        {
            return Err(Reject::Metadata);
        }
    }
    if !expected.is_empty() {
        return Err(Reject::Metadata);
    }
    Ok(())
}

fn run(args: &[String]) -> Result<bool, Reject> {
    let (meta, bind) = if let [flag, roster, pin, meta @ ..] = args {
        if flag == "--bind-native" {
            canonical_pin(pin)?;
            (meta, Some((roster, pin)))
        } else {
            (args, None)
        }
    } else {
        (args, None)
    };
    let [policy, t, tp, d, dp, s, sp, h, hp] = meta else {
        return Err(Reject::Receipt);
    };
    canonical_pin(policy)?;
    let mut expected = BTreeSet::new();
    for pin in [tp, dp, sp, hp] {
        if !expected.insert(canonical_pin(pin)?) {
            return Err(Reject::Pin);
        }
    }
    let [a, b, c, d] = [t, d, s, h].map(|p| read_metadata(Path::new(p), MAX_RECEIPT_BYTES));
    let input = [&a?[..], &b?[..], &c?[..], &d?[..]];
    if let Some((path, pin)) = bind {
        let roster = read_metadata(Path::new(path), MAX_NATIVE_BYTES)?;
        cross_check_native_manifest(input, [tp, dp, sp, hp], policy, &roster, pin)?;
    } else {
        verify(input, [tp, dp, sp, hp], policy)?;
    }
    Ok(bind.is_some())
}

fn main() -> std::process::ExitCode {
    let args: Vec<_> = std::env::args().skip(1).take(13).collect();
    match run(&args) {
        Ok(true) => {
            println!("SML_COHORT_NATIVE_MANIFEST_MATCH corpus_opened=false weights_opened=false training_started=false");
            std::process::ExitCode::SUCCESS
        }
        Ok(false) => {
            println!("SML_COHORT_METADATA_CONSISTENT corpus_opened=false weights_opened=false training_started=false");
            std::process::ExitCode::SUCCESS
        }
        Err(_) => {
            eprintln!("SML_COHORT_METADATA_REFUSED");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const RAW: [&str; 4] = [
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc",
        "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd",
    ];
    const IDS: [&str; 4] = ["unique-a", "unique-b", "unique-c", "unique-d"];
    fn rows() -> Vec<Row<'static>> {
        [Split::Train, Split::Dev, Split::Test, Split::Seen]
            .into_iter()
            .enumerate()
            .map(|(i, split)| Row {
                split,
                document: IDS[i],
                source_family: IDS[i],
                author_group: IDS[i],
                content_sha256: RAW[i],
                normalized_sha256: RAW[i],
                near_duplicate_group: IDS[i],
                rights_review: "synthetic-only-v1",
                bytes: 257,
            })
            .collect()
    }
    #[test]
    fn receipt_larger_than_eight_mib_within_row_budget_is_parsed() {
        let policy = RAW[0];
        let mut body = format!("SML_COHORT_METADATA_V1\tTRAIN\t{policy}\n{COLUMNS}\n");
        for i in 0..50_000u32 {
            let h = Digest::of(&i.to_le_bytes()).to_hex();
            let n = Digest::of(&(i + 1_000_000).to_le_bytes()).to_hex();
            body.push_str(&format!(
                "doc-{i:08}\tsf-{i:08}\tau-{i:08}\t{h}\t{n}\tnd-{i:08}\tOWNED_REVIEWED\t4096\n"
            ));
        }
        assert!(body.len() > 8 * 1024 * 1024);
        let pin = Digest::of(body.as_bytes()).0;
        let rows = parse_receipt(body.as_bytes(), pin, policy, Split::Train).unwrap();
        assert_eq!(rows.len(), 50_000);
    }
    #[test]
    fn native_manifest_must_match_exact_audited_membership_not_just_totals() {
        let policy = RAW[0];
        let split = [Split::Train, Split::Dev, Split::Test, Split::Seen];
        let rights = "OWNED_REVIEWED";
        let a: [String; 4] = std::array::from_fn(|i| {
            format!(
                "SML_COHORT_METADATA_V1\t{}\t{policy}\n{COLUMNS}\n{}\t{}\t{}\t{}\t{}\t{}\t{rights}\t257\n",
                split[i].label(), IDS[i], IDS[i], IDS[i], RAW[i], RAW[i], IDS[i],
            )
        });
        let receipt_pins = a.each_ref().map(|s| Digest::of(s.as_bytes()).to_hex());
        let refs = a.each_ref().map(|s| s.as_bytes());
        let pins = receipt_pins.each_ref().map(String::as_str);
        let sample = |training, dev, size, label| {
            format!("role\tpath\tbytes\tsha256\trights_review\nTRAIN\ttrain.txt\t{size}\t{training}\t{label}\nDEV\tdev.txt\t257\t{dev}\t{rights}\n")
        };
        let good = sample(RAW[0], RAW[1], 257, rights);
        let exact_pin = Digest::of(good.as_bytes()).to_hex();
        let verify = |native: &str, pin: &str| {
            cross_check_native_manifest(refs, pins, policy, native.as_bytes(), pin)
        };
        assert_eq!(verify(&good, &exact_pin), Ok(()));
        assert_eq!(verify(&good, RAW[0]), Err(Reject::Pin));
        for candidate in [
            sample(RAW[1], RAW[0], 257, rights), // same files/counts, swapped roles
            sample(RAW[2], RAW[1], 257, rights), // independent TEST document
            sample(RAW[3], RAW[1], 257, rights), // historical cohort substitution
            sample(RAW[0], RAW[1], 256, rights), // wrong size
            sample(RAW[0], RAW[1], 257, "CC0_REVIEWED"), // different rights attestation
            good.replace("train.txt", "dev.txt"), // duplicate path
            good.replace("train.txt", "../train.txt"), // traversal not even interpreted
            good.replace("TRAIN", "TEST"),       // forbidden role
            good.lines().take(2).collect::<Vec<_>>().join("\n") + "\n", // missing DEV
        ] {
            let pin = Digest::of(candidate.as_bytes()).to_hex();
            assert!(verify(&candidate, &pin).is_err());
        }
    }

    fn pairwise_oracle(rows: &[Row<'_>]) -> bool {
        for (i, a) in rows.iter().enumerate() {
            for b in &rows[i + 1..] {
                let both_prospective = a.split != Split::Seen && b.split != Split::Seen;
                let test_against_any = a.split == Split::Test || b.split == Split::Test;
                if a.split != b.split
                    && (both_prospective || test_against_any)
                    && (a.source_family == b.source_family
                        || a.author_group == b.author_group
                        || a.content_sha256 == b.content_sha256
                        || a.normalized_sha256 == b.normalized_sha256
                        || a.near_duplicate_group == b.near_duplicate_group)
                {
                    return false;
                }
            }
        }
        true
    }

    #[test]
    fn exact_against_independent_pairwise_oracle_for_four_partitions() {
        // Deterministic three-way grouping grid over four independent metadata axes.
        let mut accepted = 0;
        for mask in 0..6561usize {
            let mut list = rows();
            for (i, r) in list.iter_mut().enumerate() {
                let choice = |axis: usize| {
                    let trit = (mask / 3usize.pow((i + 2 * axis) as u32)) % 3;
                    if i < 2 {
                        trit
                    } else {
                        (trit + i) % 4
                    }
                };
                r.source_family = IDS[choice(0)];
                r.author_group = IDS[choice(1)];
                r.normalized_sha256 = RAW[choice(2)];
                r.near_duplicate_group = IDS[choice(3)];
            }
            let valid = check(&list).is_ok();
            assert_eq!(valid, pairwise_oracle(&list));
            accepted += usize::from(valid);
        }
        assert!(accepted > 0 && accepted < 6561);
        eprintln!(
            "checked=6561 accepted={accepted} rejected={}",
            6561 - accepted
        );
    }

    #[test]
    fn positive_and_independent_negative_axes() {
        assert_eq!(check(&rows()).unwrap().bytes, [257; 4]);
        for split in [0, 1, 3] {
            for field in 0..5 {
                let mut m = rows();
                match field {
                    0 => m[2].source_family = m[split].source_family,
                    1 => m[2].author_group = m[split].author_group,
                    2 => m[2].content_sha256 = m[split].content_sha256,
                    3 => m[2].normalized_sha256 = m[split].normalized_sha256,
                    _ => m[2].near_duplicate_group = m[split].near_duplicate_group,
                }
                assert!(check(&m).is_err());
            }
        }
        let mut m = rows();
        m[3].source_family = m[0].source_family;
        assert!(check(&m).is_ok());
        m[3].document = m[2].document;
        assert_eq!(check(&m), Err(Reject::HistoricalTestOverlap));
    }

    #[test]
    fn missing_history_unreviewed_and_overflow_do_not_pass() {
        let mut m = rows();
        assert_eq!(check(&m[..3]), Err(Reject::EmptySplit));
        m[2].rights_review = "";
        assert_eq!(check(&m), Err(Reject::Metadata));
        let mut m = rows();
        let mut extra = m[3].clone();
        extra.bytes = u64::MAX;
        extra.document = "another-exposure";
        m.push(extra);
        assert_eq!(check(&m), Err(Reject::Budget));
    }
}

#[cfg(test)]
mod seal_tests {
    use super::*;
    fn digest(p: &[u8]) -> String {
        Digest::of(p).to_hex()
    }
    #[test]
    fn exact_pins_and_role_policy_bindings_are_independent() {
        let policy = digest(b"synthetic-grouping-policy");
        let labels = ["TRAIN", "DEV", "TEST", "SEEN"];
        let docs = ["one", "two", "three", "four"];
        let receipts: [String; 4] = std::array::from_fn(|i| {
            let d = docs[i];
            let h = digest(d.as_bytes());
            format!("SML_COHORT_METADATA_V1	{}	{policy}\n{COLUMNS}\n{d}	{d}	{d}	{h}	{h}	{d}	synthetic-only	128\n", labels[i])
        });
        let file = receipts.each_ref().map(|s| s.as_bytes());
        let hash = file.map(digest);
        let pins = hash.each_ref().map(String::as_str);
        assert!(verify(file, pins, &policy).is_ok());
        let mut swapped = file;
        swapped.swap(0, 2);
        assert_eq!(verify(swapped, pins, &policy), Err(Reject::Pin));
        let mut swapped_pins = pins;
        swapped_pins.swap(0, 2);
        assert_eq!(verify(swapped, swapped_pins, &policy), Err(Reject::Receipt));
        assert_eq!(
            verify(file, pins, &digest(b"other-policy")),
            Err(Reject::Receipt)
        );
        let mut altered = file;
        altered[2] = &file[2][..file[2].len() - 1];
        assert_eq!(verify(altered, pins, &policy), Err(Reject::Pin));
        let mut rebound = hash.clone();
        rebound[2] = digest(altered[2]);
        assert_eq!(
            verify(altered, rebound.each_ref().map(String::as_str), &policy),
            Err(Reject::Receipt)
        );
        let mut repeats = pins;
        repeats[3] = repeats[2];
        assert_eq!(verify(file, repeats, &policy), Err(Reject::Pin));
    }
}
