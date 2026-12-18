//! Shared, metadata-only admission for the Wikimedia research pilot.
//! Actual byte custody and plan validation are separate stages.
use crate::elastic_ngram_paged_sha::{hex, parse_hex, sha256};
use std::collections::{HashMap, HashSet};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub const VERSION: &str = "SML_WIKIMEDIA_FR_EN_PILOT_V1";
pub const HEADER: &str = "role\tlanguage\tpage\trevision\tgroup\tbytes\tsha256\tlicense";
pub const MAX_MANIFEST: u64 = 128 * 1024;
const MAX_ROWS: usize = 512;
const MAX_TOTAL: u64 = 2 * 1024 * 1024;
pub const LICENSE: &str = "CC-BY-SA-4.0";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Train,
    Dev,
}

pub struct Row {
    pub role: Role,
    pub length: u64,
    pub digest: [u8; 32],
}

pub fn canonical_hex(s: &str, chars: usize) -> bool {
    s.len() == chars
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && s.bytes().any(|b| b != b'0')
}

fn wiki_id(s: &str) -> Result<u64> {
    let n: u64 = s.parse()?;
    if n == 0 || n.to_string() != s {
        return Err("invalid canonical Wikimedia identifier".into());
    }
    Ok(n)
}

pub fn parse(manifest: &str, manifest_pin: &str, revision_pin: &str) -> Result<Vec<Row>> {
    if manifest.len() as u64 > MAX_MANIFEST
        || !canonical_hex(manifest_pin, 64)
        || hex(&sha256(manifest.as_bytes())) != manifest_pin
        || !canonical_hex(revision_pin, 40)
    {
        return Err("Wikimedia manifest or source revision is not independently pinned".into());
    }
    let mut lines = manifest
        .strip_suffix('\n')
        .ok_or("Wikimedia manifest lacks final newline")?
        .split('\n');
    if lines.next() != Some(VERSION)
        || lines.next() != Some(revision_pin)
        || lines.next() != Some(HEADER)
    {
        return Err("unsupported Wikimedia manifest, header or source revision".into());
    }
    let mut rows = Vec::new();
    let mut pages = HashSet::new();
    let mut revisions = HashSet::new();
    let mut groups = HashMap::new();
    let mut seen_digest = HashSet::new();
    let mut lanes = [[0u32; 2]; 2];
    let mut dev_started = false;
    let mut total = 0u64;
    for line in lines {
        if rows.len() >= MAX_ROWS {
            return Err("too many Wikimedia documents".into());
        }
        let fields: Vec<_> = line.split('\t').collect();
        let [role, lang, page, revision, group, length, digest, license] = fields.as_slice() else {
            return Err("malformed Wikimedia manifest record".into());
        };
        let (role, split) = match *role {
            "TRAIN" if !dev_started => (Role::Train, 0),
            "DEV" => {
                dev_started = true;
                (Role::Dev, 1)
            }
            _ => return Err("Wikimedia allows only TRAIN then DEV".into()),
        };
        let language = match *lang {
            "fr" => 0,
            "en" => 1,
            _ => return Err("Wikimedia language must be FR or EN".into()),
        };
        if *license != LICENSE
            || !matches!(group.strip_prefix('Q'), Some(n) if wiki_id(n).is_ok())
            || !canonical_hex(digest, 64)
        {
            return Err("invalid Wikimedia license, QID or content digest".into());
        }
        let length: u64 = length.parse()?;
        if !(128..=16_384).contains(&length) {
            return Err("Wikimedia document size outside pilot budget".into());
        }
        // Keep revision-linked attribution; neither emit links nor open paths
        // from the manifest. Equal QIDs can stay in the same split.
        if !pages.insert((language, wiki_id(page)?))
            || !revisions.insert((language, wiki_id(revision)?))
            || groups
                .insert(*group, role)
                .is_some_and(|prior| prior != role)
            || !seen_digest.insert(*digest)
        {
            return Err("Wikimedia overlap: page, revision, group or content".into());
        }
        lanes[split][language] += 1;
        total += length;
        if total > MAX_TOTAL {
            return Err("Wikimedia byte budget exceeded".into());
        }
        rows.push(Row {
            role,
            length,
            digest: parse_hex(digest).ok_or("invalid Wikimedia SHA256")?,
        });
    }
    if lanes.into_iter().flatten().any(|n| n < 2) {
        return Err("each split needs at least two documents in each language".into());
    }
    Ok(rows)
}
