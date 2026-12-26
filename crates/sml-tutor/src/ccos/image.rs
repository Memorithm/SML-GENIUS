//! SMGCC001 through SMGCC003. Fixed section order, no arbitrary archive entries.
//! Pin must be supplied by a trusted caller independently of the image.
use super::{
    a10_delta, chronology::Chronology, initial, rebind_language_scope, scalar::Tutor, Digest,
    Memory,
};
use sml_core::{
    posit::nli::Inference,
    tutor::{
        hash::Canonical,
        posit_nli::{restore, TRIAL_BYTES},
    },
};
use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const MAGIC: &[u8] = b"SMGCC001:93939a1d91a39d582a4338cfbc10e127bde14ffc";
const FACETS: &[u8] = b"SMGCC002:36b20924793fcf13c6ee2312709634fcd66ef93c";
const TIME: &[u8] = b"SMGCC003:36b20924793fcf13c6ee2312709634fcd66ef93c";
const LANGUAGE: &[u8] = b"SMGCC004:language-candidate-v1";
const RESIDUAL: &[u8] = b"SMGCC005:language-residual-v1";
const RESIDUAL_SINGLE: &[u8] = b"SMGCC006:language-residual-single-v1";
const RESIDUAL_RESEARCH: &[u8] = b"SMGCC007:language-residual-research-v1";
const RESIDUAL_RESEARCH_LINEAGE: &str = "SML_A26_LANGUAGE_RESIDUAL_RESEARCH_V1";
const RESIDUAL_SINGLE_LINEAGE: &str = "SML_A26_LANGUAGE_RESIDUAL_SINGLE_V1";
const RESIDUAL_LIMIT: usize = 240 << 20;
const RESIDUAL_LINEAGE: &str = "SML_A26_LANGUAGE_RESIDUAL_V1";
const LINEAGE: &str = "SML_A26_LANGUAGE_CANDIDATE_V1";
const PROFILE:&[u8]=br#"{"facets_schema":1,"capabilities":["episodic","procedural","analogical"],"expert_addresses":25000,"max_body_bytes":1024,"max_pages":16,"activation":"off","authority":"external","private_history":"external"}"#;
const FILES: [&str; 15] = [
    "fr.bin",
    "en.bin",
    "pointer.bin",
    "selector.bin",
    "spans.bin",
    "anchors.bin",
    "judge.bin",
    "discourse.bin",
    "editor.bin",
    "reason.bin",
    "align.bin",
    "plan.bin",
    "experts.bin",
    "graph.tsv",
    "ccos.v1",
];
const LIMIT: usize = 160 << 20;
const PIN: &str = "75dabd789ee08b70fc375b181572189c134ba142f2071168334df0d31662bc5d";

fn bounded(path: &Path, n: usize) -> Result<Vec<u8>> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err("regular file required".into());
    }
    let mut b = vec![];
    File::open(path)?.take(n as u64 + 1).read_to_end(&mut b)?;
    if b.is_empty() || b.len() > n {
        return Err("section bounds".into());
    }
    Ok(b)
}
fn add(out: &mut Vec<u8>, b: &[u8]) {
    out.extend((b.len() as u64).to_le_bytes());
    out.extend(Digest::of(b).0);
    out.extend(b);
}
fn checkpoint(sections: &[&[u8]]) -> Digest {
    let mut id = Canonical::new("SMGCC001_WEIGHTS");
    for b in &sections[..13] {
        id.bytes(b);
    }
    id.finish()
}
fn bank_pin(fr: &[u8], en: &[u8]) -> String {
    Digest::of(format!("{}{}", Digest::of(fr).to_hex(), Digest::of(en).to_hex()).as_bytes())
        .to_hex()
}
fn verify_lineage(raw: &[u8], sections: &[&[u8]]) -> Result<()> {
    let text = std::str::from_utf8(raw)?;
    if !text.ends_with('\n') || text.contains('\r') || !text.is_ascii() {
        return Err("language lineage framing".into());
    }
    let mut lines = text.lines();
    if lines.next() != Some(LINEAGE) {
        return Err("language lineage schema".into());
    }
    for key in [
        "parent_image",
        "fr_delta_catalog",
        "en_delta_catalog",
        "source_evidence",
        "fr_bank",
        "en_bank",
    ] {
        let (actual, value) = lines
            .next()
            .and_then(|line| line.split_once('\t'))
            .ok_or("missing language lineage pin")?;
        let pin = Digest::from_hex(value).ok_or("language lineage digest")?;
        if actual != key || pin == Digest::ZERO || pin.to_hex() != value {
            return Err("invalid language lineage pin".into());
        }
        if (key == "fr_bank" && pin != Digest::of(sections.first().ok_or("missing FR bank")?))
            || (key == "en_bank" && pin != Digest::of(sections.get(1).ok_or("missing EN bank")?))
        {
            return Err("language lineage bank mismatch".into());
        }
    }
    if lines.next() != Some("status\tCANDIDATE_NOT_PROMOTED") || lines.next().is_some() {
        return Err("language lineage scope".into());
    }
    for bank in &sections[..2] {
        if bank.len() != a10_delta::BANK_BYTES || !bank.starts_with(a10_delta::BANK_MAGIC) {
            return Err("language bank layout".into());
        }
    }
    Ok(())
}

fn parse(mut raw: &[u8]) -> Result<Vec<&[u8]>> {
    let language_candidate = raw.starts_with(LANGUAGE);
    let time = language_candidate || raw.starts_with(TIME);
    let extended = time || raw.starts_with(FACETS);
    raw = raw
        .strip_prefix(if language_candidate {
            LANGUAGE
        } else if time {
            TIME
        } else if extended {
            FACETS
        } else {
            MAGIC
        })
        .ok_or("schema")?;
    let mut sections = vec![];
    for _ in 0..FILES.len()
        + 2 * usize::from(extended)
        + usize::from(time)
        + usize::from(language_candidate)
    {
        let header = raw.get(..40).ok_or("short frame")?;
        let n = usize::try_from(u64::from_le_bytes(header[..8].try_into()?))?;
        let b = raw[40..].get(..n).ok_or("truncated section")?;
        if n == 0 || Digest::of(b).0 != header[8..] {
            return Err("section identity".into());
        }
        sections.push(b);
        raw = &raw[40 + n..];
    }
    if language_candidate {
        let lineage = sections.pop().ok_or("missing candidate lineage")?;
        verify_lineage(lineage, &sections)?;
    }
    if time && sections.pop() != Some(Chronology::profile()?.manifest().as_bytes()) {
        return Err("unreviewed time lessons".into());
    }
    if extended && sections.pop() != Some(Tutor::profile()?.manifest().as_bytes()) {
        return Err("unreviewed lessons".into());
    }
    if extended && sections.pop() != Some(PROFILE) {
        return Err("incompatible facet profile".into());
    }
    if !raw.is_empty() {
        return Err("trailing data".into());
    }
    Ok(sections)
}
/// Upgrade an independently pinned A23 image without modifying a weight,
/// graph byte or dormant link. Private bodies, tenants and grants stay out.
pub fn upgrade(path: &Path, pin: Digest, out: &Path) -> Result<Digest> {
    extend(path, pin, out, false)
}
/// Preserve all 17 A24 sections. No dialogue, credential or control data
/// from the deployment is packaged with the clock selector.
pub fn upgrade_time(path: &Path, pin: Digest, out: &Path) -> Result<Digest> {
    extend(path, pin, out, true)
}
fn extend(path: &Path, pin: Digest, out: &Path, time: bool) -> Result<Digest> {
    let mut raw = bounded(path, LIMIT)?;
    if Digest::of(&raw) != pin || !raw.starts_with(if time { FACETS } else { MAGIC }) {
        return Err("source image identity or generation".into());
    }
    let s = parse(&raw)?;
    let _ = Memory::restore(s[13], checkpoint(&s), s[14])?;
    if s[12].len() != TRIAL_BYTES {
        return Err("expert size".into());
    }
    let _ = restore(s[12], Digest::of(s[12]))?;
    if time {
        raw[..FACETS.len()].copy_from_slice(TIME);
        add(&mut raw, Chronology::profile()?.manifest().as_bytes());
    } else {
        raw[..MAGIC.len()].copy_from_slice(FACETS);
        add(&mut raw, PROFILE);
        add(&mut raw, Tutor::profile()?.manifest().as_bytes());
    }
    if raw.len() > LIMIT {
        return Err("image size".into());
    }
    let mut file = File::create_new(out)?;
    file.write_all(&raw)?;
    file.sync_all()?;
    Ok(Digest::of(&raw))
}
pub fn pack(lab: &Path, experts: &Path, out: &Path) -> Result<Digest> {
    let mut raw = MAGIC.to_vec();
    let mut id = Canonical::new("SMGCC001_WEIGHTS");
    for (i, name) in FILES[..13].iter().enumerate() {
        let path = match i {
            0 | 1 => lab.join("a10/full").join(name),
            2 => lab.join("a11/fit").join(name),
            3 => lab.join("a12").join(name),
            12 => experts.into(),
            _ => lab.join("a18/weights").join(name),
        };
        let b = bounded(&path, (34 << 20).min(LIMIT.saturating_sub(raw.len())))?;
        if i == 12 && b.len() != TRIAL_BYTES {
            return Err("expert size".into());
        }
        id.bytes(&b);
        add(&mut raw, &b);
    }
    let graph = bounded(&lab.join("a9/graph.tsv"), 1 << 20)?;
    add(&mut raw, &graph);
    add(&mut raw, &initial(&graph, id.finish())?);
    if raw.len() > LIMIT {
        return Err("image size".into());
    }
    let pin = Digest::of(&raw);
    let mut f = File::create_new(out)?;
    f.write_all(&raw)?;
    f.sync_all()?;
    Ok(pin)
}

/// Native A26 language continuation from separately pinned sufficient-statistic
/// catalogs. The original image is never modified, no old delta is re-learned,
/// and the candidate keeps every non-language section byte-for-byte, except the
/// canonical CCOS transport scope which is re-bound to the new checkpoint.
/// The independent source-evidence pin is recorded, not independently minted.
pub struct LanguageUpdate<'a> {
    pub source: &'a Path,
    pub source_pin: Digest,
    pub root: &'a Path,
    pub fr_catalog: &'a Path,
    pub fr_catalog_pin: Digest,
    pub en_catalog: &'a Path,
    pub en_catalog_pin: Digest,
    pub source_evidence_pin: Digest,
    pub output: &'a Path,
}

fn repack_language_sections(
    old: &[&[u8]],
    fr: &[u8],
    en: &[u8],
    snapshot: &[u8],
    lineage: &[u8],
) -> Result<Vec<u8>> {
    if old.len() != FILES.len() {
        return Err("unexpected parent section roster".into());
    }
    let mut sections = old.to_vec();
    sections[0] = fr;
    sections[1] = en;
    sections[14] = snapshot;
    verify_lineage(lineage, &sections)?;
    let mut raw = LANGUAGE.to_vec();
    for body in sections {
        add(&mut raw, body);
    }
    add(&mut raw, PROFILE);
    add(&mut raw, Tutor::profile()?.manifest().as_bytes());
    add(&mut raw, Chronology::profile()?.manifest().as_bytes());
    add(&mut raw, lineage);
    if raw.len() > LIMIT {
        return Err("language candidate image size".into());
    }
    let parsed = parse(&raw)?;
    if parsed[2..14] != old[2..14] {
        return Err("non-language organ drift".into());
    }
    Ok(raw)
}

pub fn continue_language(i: LanguageUpdate<'_>) -> Result<Digest> {
    if [
        i.source_pin,
        i.fr_catalog_pin,
        i.en_catalog_pin,
        i.source_evidence_pin,
    ]
    .contains(&Digest::ZERO)
    {
        return Err("independent nonzero pins required".into());
    }
    if fs::symlink_metadata(i.output).is_ok() {
        return Err("candidate output exists".into());
    }
    let raw = bounded(i.source, LIMIT)?;
    if Digest::of(&raw) != i.source_pin || !(raw.starts_with(TIME) || raw.starts_with(LANGUAGE)) {
        return Err("expected pinned A26 or language candidate parent".into());
    }
    let old = parse(&raw)?;
    let old_checkpoint = checkpoint(&old);
    Memory::restore(old[13], old_checkpoint, old[14])?;
    if old[12].len() != TRIAL_BYTES {
        return Err("expert size".into());
    }
    let _ = restore(old[12], Digest::of(old[12]))?;
    let fr = a10_delta::continue_bank(old[0], i.root, i.fr_catalog, i.fr_catalog_pin, "FR")?;
    let en = a10_delta::continue_bank(old[1], i.root, i.en_catalog, i.en_catalog_pin, "EN")?;
    let mut changed = old.clone();
    changed[0] = &fr;
    changed[1] = &en;
    let new_checkpoint = checkpoint(&changed);
    let snapshot = rebind_language_scope(old[13], old_checkpoint, old[14], new_checkpoint)?;
    let lineage=format!("{LINEAGE}\nparent_image\t{}\nfr_delta_catalog\t{}\nen_delta_catalog\t{}\nsource_evidence\t{}\nfr_bank\t{}\nen_bank\t{}\nstatus\tCANDIDATE_NOT_PROMOTED\n",i.source_pin.to_hex(),i.fr_catalog_pin.to_hex(),i.en_catalog_pin.to_hex(),i.source_evidence_pin.to_hex(),Digest::of(&fr).to_hex(),Digest::of(&en).to_hex());
    let candidate = repack_language_sections(&old, &fr, &en, &snapshot, lineage.as_bytes())?;
    let mut output = File::create_new(i.output)?;
    output.write_all(&candidate)?;
    output.sync_all()?;
    Ok(Digest::of(&candidate))
}

// A second independent bank pair is kept beside the complete, byte-identical
// parent image. It is an opt-in ablation candidate, not an exact continuation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResidualLane {
    French,
    English,
}
impl ResidualLane {
    pub fn index(self) -> usize {
        match self {
            Self::French => 0,
            Self::English => 1,
        }
    }
    pub fn tag(self) -> &'static str {
        match self {
            Self::French => "FR",
            Self::English => "EN",
        }
    }
}
struct ResidualParts<'a> {
    parent: &'a [u8],
    fr: &'a [u8],
    en: &'a [u8],
    lane: Option<ResidualLane>,
}
fn residual_parts(mut raw: &[u8]) -> Result<ResidualParts<'_>> {
    let research = raw.starts_with(RESIDUAL_RESEARCH);
    let single = research || raw.starts_with(RESIDUAL_SINGLE);
    raw = raw
        .strip_prefix(if research {
            RESIDUAL_RESEARCH
        } else if single {
            RESIDUAL_SINGLE
        } else {
            RESIDUAL
        })
        .ok_or("residual schema")?;
    let mut frames = Vec::new();
    for _ in 0..4 {
        let header = raw.get(..40).ok_or("residual short frame")?;
        let n = usize::try_from(u64::from_le_bytes(header[..8].try_into()?))?;
        let body = raw[40..].get(..n).ok_or("residual truncated frame")?;
        if n == 0 || Digest::of(body).0 != header[8..] {
            return Err("residual frame digest".into());
        }
        frames.push(body);
        raw = &raw[40 + n..];
    }
    if !raw.is_empty() {
        return Err("residual trailing data".into());
    }
    let [parent, fr, en, lineage] = frames.as_slice() else {
        return Err("residual frame roster".into());
    };
    if parent.len() > LIMIT || !(parent.starts_with(TIME) || parent.starts_with(LANGUAGE)) {
        return Err("residual parent type".into());
    }
    let parent_sections = parse(parent)?;
    for bank in [*fr, *en] {
        if bank.len() != a10_delta::BANK_BYTES || !bank.starts_with(a10_delta::BANK_MAGIC) {
            return Err("residual bank layout".into());
        }
    }
    let text = std::str::from_utf8(lineage)?;
    if !text.ends_with('\n') || text.contains('\r') || !text.is_ascii() {
        return Err("residual lineage framing".into());
    }
    let mut rows = text.lines();
    if rows.next()
        != Some(if research {
            RESIDUAL_RESEARCH_LINEAGE
        } else if single {
            RESIDUAL_SINGLE_LINEAGE
        } else {
            RESIDUAL_LINEAGE
        })
    {
        return Err("residual lineage schema".into());
    }
    let lane = if single {
        let lane = match rows.next() {
            Some("lane\tFR") => ResidualLane::French,
            Some("lane\tEN") => ResidualLane::English,
            _ => return Err("residual lane".into()),
        };
        let banks = [*fr, *en];
        if banks[1 - lane.index()] != parent_sections[1 - lane.index()] {
            return Err("preserved opposite language bank drift".into());
        }
        Some(lane)
    } else {
        None
    };
    let keys: &[&str] = if single {
        &[
            "parent_image",
            "new_catalog",
            "source_evidence",
            "fr_bank",
            "en_bank",
        ]
    } else {
        &[
            "parent_image",
            "fr_new_catalog",
            "en_new_catalog",
            "source_evidence",
            "fr_bank",
            "en_bank",
        ]
    };
    for &key in keys {
        let (k, v) = rows
            .next()
            .and_then(|l| l.split_once('\t'))
            .ok_or("missing residual pin")?;
        let d = Digest::from_hex(v).ok_or("residual pin")?;
        if k != key || d == Digest::ZERO || d.to_hex() != v {
            return Err("invalid residual pin".into());
        }
        if (key == "parent_image" && d != Digest::of(parent))
            || (key == "fr_bank" && d != Digest::of(fr))
            || (key == "en_bank" && d != Digest::of(en))
        {
            return Err("residual lineage asset mismatch".into());
        }
    }
    if research && rows.next() != Some("history_status\tUNKNOWN_NOT_QUALIFIED") {
        return Err("research history scope".into());
    }
    if rows.next() != Some("status\tOPT_IN_NOT_PROMOTED") || rows.next().is_some() {
        return Err("residual promotion or scope".into());
    }
    Ok(ResidualParts {
        parent,
        fr,
        en,
        lane,
    })
}

fn build_residual(parent: &[u8], fr: &[u8], en: &[u8], lineage: &[u8]) -> Result<Vec<u8>> {
    build_residual_frame(RESIDUAL, parent, fr, en, lineage)
}
fn build_residual_frame(
    magic: &[u8],
    parent: &[u8],
    fr: &[u8],
    en: &[u8],
    lineage: &[u8],
) -> Result<Vec<u8>> {
    let mut out = magic.to_vec();
    for body in [parent, fr, en, lineage] {
        add(&mut out, body);
    }
    if out.len() > RESIDUAL_LIMIT {
        return Err("residual image bound".into());
    }
    let parsed = residual_parts(&out)?;
    if parsed.parent != parent {
        return Err("parent image drift".into());
    }
    Ok(out)
}

/// Build a new, independent language organ from NEW-only deltas. The source
/// parent stays byte-for-byte identical and active by default. No promotion.
pub fn attach_language_residual(i: LanguageUpdate<'_>) -> Result<Digest> {
    if [
        i.source_pin,
        i.fr_catalog_pin,
        i.en_catalog_pin,
        i.source_evidence_pin,
    ]
    .contains(&Digest::ZERO)
    {
        return Err("independent residual pins required".into());
    }
    if fs::symlink_metadata(i.output).is_ok() {
        return Err("residual output exists".into());
    }
    let parent = bounded(i.source, LIMIT)?;
    if Digest::of(&parent) != i.source_pin
        || !(parent.starts_with(TIME) || parent.starts_with(LANGUAGE))
    {
        return Err("expected exact A26 parent image".into());
    }
    let s = parse(&parent)?;
    Memory::restore(s[13], checkpoint(&s), s[14])?;
    if s[12].len() != TRIAL_BYTES {
        return Err("expert size".into());
    }
    let _ = restore(s[12], Digest::of(s[12]))?;
    let fr = a10_delta::residual_bank(i.root, i.fr_catalog, i.fr_catalog_pin, "FR")?;
    let en = a10_delta::residual_bank(i.root, i.en_catalog, i.en_catalog_pin, "EN")?;
    let lineage=format!("{RESIDUAL_LINEAGE}\nparent_image\t{}\nfr_new_catalog\t{}\nen_new_catalog\t{}\nsource_evidence\t{}\nfr_bank\t{}\nen_bank\t{}\nstatus\tOPT_IN_NOT_PROMOTED\n",i.source_pin.to_hex(),i.fr_catalog_pin.to_hex(),i.en_catalog_pin.to_hex(),i.source_evidence_pin.to_hex(),Digest::of(&fr).to_hex(),Digest::of(&en).to_hex());
    let raw = build_residual(&parent, &fr, &en, lineage.as_bytes())?;
    let mut f = File::create_new(i.output)?;
    f.write_all(&raw)?;
    f.sync_all()?;
    Ok(Digest::of(&raw))
}

/// Single-language additive training candidate. The other bank and all parent
/// bytes stay exactly intact. The approved NEW-only catalog is not fabricated.
pub struct SingleLanguageUpdate<'a> {
    pub source: &'a Path,
    pub source_pin: Digest,
    pub root: &'a Path,
    pub catalog: &'a Path,
    pub catalog_pin: Digest,
    pub source_evidence_pin: Digest,
    pub lane: ResidualLane,
    pub output: &'a Path,
}
pub fn attach_single_language_residual(i: SingleLanguageUpdate<'_>) -> Result<Digest> {
    attach_single(i, false)
}
pub fn attach_single_language_research(i: SingleLanguageUpdate<'_>) -> Result<Digest> {
    attach_single(i, true)
}
fn attach_single(i: SingleLanguageUpdate<'_>, research: bool) -> Result<Digest> {
    if [i.source_pin, i.catalog_pin, i.source_evidence_pin].contains(&Digest::ZERO)
        || fs::symlink_metadata(i.output).is_ok()
    {
        return Err("single residual pins or output".into());
    }
    let parent = bounded(i.source, LIMIT)?;
    if Digest::of(&parent) != i.source_pin
        || !(parent.starts_with(TIME) || parent.starts_with(LANGUAGE))
    {
        return Err("expected exact A26 parent image".into());
    }
    let s = parse(&parent)?;
    Memory::restore(s[13], checkpoint(&s), s[14])?;
    if s[12].len() != TRIAL_BYTES {
        return Err("expert size".into());
    }
    let _ = restore(s[12], Digest::of(s[12]))?;
    let bank = if research {
        a10_delta::research_residual_bank(i.root, i.catalog, i.catalog_pin, i.lane.tag())?
    } else {
        a10_delta::residual_bank(i.root, i.catalog, i.catalog_pin, i.lane.tag())?
    };
    let mut banks = [s[0], s[1]];
    banks[i.lane.index()] = &bank;
    let lineage=format!("{RESIDUAL_SINGLE_LINEAGE}\nlane\t{}\nparent_image\t{}\nnew_catalog\t{}\nsource_evidence\t{}\nfr_bank\t{}\nen_bank\t{}\nstatus\tOPT_IN_NOT_PROMOTED\n",i.lane.tag(),i.source_pin.to_hex(),i.catalog_pin.to_hex(),i.source_evidence_pin.to_hex(),Digest::of(banks[0]).to_hex(),Digest::of(banks[1]).to_hex());
    let lineage = if research {
        lineage
            .replace(RESIDUAL_SINGLE_LINEAGE, RESIDUAL_RESEARCH_LINEAGE)
            .replace(
                "status\tOPT_IN_NOT_PROMOTED",
                "history_status\tUNKNOWN_NOT_QUALIFIED\nstatus\tOPT_IN_NOT_PROMOTED",
            )
    } else {
        lineage
    };
    let raw = build_residual_frame(
        if research {
            RESIDUAL_RESEARCH
        } else {
            RESIDUAL_SINGLE
        },
        &parent,
        banks[0],
        banks[1],
        lineage.as_bytes(),
    )?;
    let mut f = File::create_new(i.output)?;
    f.write_all(&raw)?;
    f.sync_all()?;
    Ok(Digest::of(&raw))
}

struct Stage(PathBuf);
impl Stage {
    fn create(pin: Digest) -> Result<Self> {
        let path = std::env::temp_dir().join(format!("sml-{}-{}", std::process::id(), pin.short()));
        let mut dir = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            dir.mode(0o700);
        }
        // PID namespaces can share a temporary filesystem. Never adopt
        // another decoder's directory even when the pid and image match.
        for slot in 0..128 {
            let candidate = path.with_extension(slot.to_string());
            match dir.create(&candidate) {
                Ok(()) => return Ok(Self(candidate)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        }
        Err("private staging slots exhausted".into())
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
// OFF keeps only verified file offsets and digests. The extra banks are not
// materialized into the working directory or loaded as a Reader until ON.
struct ResidualLocator {
    fr: (u64, Digest),
    en: (u64, Digest),
    pin: String,
    loaded: bool,
    lane: Option<ResidualLane>,
}
impl ResidualLocator {
    fn load(&mut self, file: &mut File, stage: &Path) -> Result<(PathBuf, String)> {
        let dest = stage.join("residual");
        if self.loaded {
            return Ok((dest, self.pin.clone()));
        }
        let mut dir = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            dir.mode(0o700);
        }
        dir.create(&dest)?;
        let mut hashes = String::new();
        for (name, (offset, expected)) in [("fr.bin", self.fr), ("en.bin", self.en)] {
            file.seek(SeekFrom::Start(offset))?;
            let mut body = vec![0; a10_delta::BANK_BYTES];
            file.read_exact(&mut body)?;
            if Digest::of(&body) != expected || !body.starts_with(a10_delta::BANK_MAGIC) {
                return Err("residual bank changed after verification".into());
            }
            File::create_new(dest.join(name))?.write_all(&body)?;
            hashes.push_str(&expected.to_hex());
        }
        if Digest::of(hashes.as_bytes()).to_hex() != self.pin {
            return Err("residual pair pin mismatch".into());
        }
        self.loaded = true;
        Ok((dest, self.pin.clone()))
    }
}
pub struct Image {
    pub memory: Memory,
    pub experts: Inference,
    pub tutor: Option<Tutor>,
    pub chronology: Option<Chronology>,
    file: File,
    offset: u64,
    stage: Stage,
    language_pin: Option<String>,
    residual: Option<ResidualLocator>,
}
impl Image {
    pub fn open(path: &Path, pin: Digest) -> Result<Self> {
        let mut file = File::open(path)?;
        if !file.metadata()?.is_file() {
            return Err("expected model file".into());
        }
        let mut raw = vec![];
        Read::by_ref(&mut file)
            .take(RESIDUAL_LIMIT as u64 + 1)
            .read_to_end(&mut raw)?;
        if raw.len() > RESIDUAL_LIMIT
            || Digest::of(&raw) != pin
            || (raw.len() > LIMIT
                && !(raw.starts_with(RESIDUAL)
                    || raw.starts_with(RESIDUAL_SINGLE)
                    || raw.starts_with(RESIDUAL_RESEARCH)))
        {
            return Err("model identity".into());
        }
        let residual = (raw.starts_with(RESIDUAL)
            || raw.starts_with(RESIDUAL_SINGLE)
            || raw.starts_with(RESIDUAL_RESEARCH))
        .then(|| residual_parts(&raw))
        .transpose()?;
        let base = residual.as_ref().map_or(raw.as_slice(), |r| r.parent);
        let s = parse(base)?;
        let offset = (s[13].as_ptr() as usize - raw.as_ptr() as usize) as u64;
        let memory = Memory::restore(s[13], checkpoint(&s), s[14])?;
        if s[12].len() != TRIAL_BYTES {
            return Err("expected two experts".into());
        }
        let experts = restore(s[12], Digest::of(s[12]))?;
        // Legacy decoders pin and open fixed paths. No journal, credentials or
        // access grants in this private, short-lived weights directory.
        let stage = Stage::create(pin)?;
        for (name, b) in FILES[..12].iter().zip(&s) {
            File::create_new(stage.0.join(name))?.write_all(b)?;
        }
        let residual = residual.map(|r| ResidualLocator {
            fr: (
                (r.fr.as_ptr() as usize - raw.as_ptr() as usize) as u64,
                Digest::of(r.fr),
            ),
            en: (
                (r.en.as_ptr() as usize - raw.as_ptr() as usize) as u64,
                Digest::of(r.en),
            ),
            pin: bank_pin(r.fr, r.en),
            loaded: false,
            lane: r.lane,
        });
        Ok(Self {
            memory,
            experts,
            tutor: (!base.starts_with(MAGIC))
                .then(Tutor::profile)
                .transpose()?,
            chronology: (base.starts_with(TIME) || base.starts_with(LANGUAGE))
                .then(Chronology::profile)
                .transpose()?,
            file,
            offset,
            stage,
            language_pin: base.starts_with(LANGUAGE).then(|| bank_pin(s[0], s[1])),
            residual,
        })
    }
    pub fn weights(&self) -> (&Path, &str) {
        (&self.stage.0, self.language_pin.as_deref().unwrap_or(PIN))
    }
    pub fn residual_lane(&self) -> Option<ResidualLane> {
        self.residual.as_ref().and_then(|r| r.lane)
    }
    pub fn residual_weights(&mut self) -> Result<Option<(PathBuf, String)>> {
        self.residual
            .as_mut()
            .map(|r| r.load(&mut self.file, &self.stage.0))
            .transpose()
    }
    pub fn expand(&mut self, key: &str, wake: bool) -> Result<Vec<super::Expansion>> {
        Ok(self.memory.expand(key, wake, |start, n| {
            self.file
                .seek(SeekFrom::Start(self.offset + start as u64))
                .map_err(|_| "seek")?;
            let mut b = vec![0; n];
            self.file.read_exact(&mut b).map_err(|_| "link body")?;
            Ok(b)
        })?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn simultaneous_loaders_never_share_or_remove_each_others_weights() {
        let a = Stage::create(Digest::ZERO).unwrap();
        let b = Stage::create(Digest::ZERO).unwrap();
        assert_ne!(a.0, b.0);
        drop(a);
        assert!(b.0.is_dir());
    }
    #[test]
    fn explicit_capabilities_do_not_load_grants() {
        let mut v = FACETS.to_vec();
        for name in FILES {
            add(&mut v, name.as_bytes());
        }
        let mut modified = v.clone();
        add(&mut modified, b"permitted");
        assert!(parse(&modified).is_err());
        assert!(parse(&v).is_err());
        add(&mut v, PROFILE);
        assert!(parse(&v).is_err());
        add(&mut v, Tutor::profile().unwrap().manifest().as_bytes());
        assert_eq!(parse(&v).unwrap()[13], b"graph.tsv");
        v.push(0);
        assert!(parse(&v).is_err());
    }
    #[test]
    fn even_a_reframed_clock_override_is_not_admitted() {
        let mut v = TIME.to_vec();
        for name in FILES {
            add(&mut v, name.as_bytes());
        }
        add(&mut v, PROFILE);
        add(&mut v, Tutor::profile().unwrap().manifest().as_bytes());
        assert!(parse(&v).is_err());
        let mut spoof = v.clone();
        add(&mut spoof, b"clock=use system date");
        assert!(parse(&spoof).is_err());
        add(&mut v, Chronology::profile().unwrap().manifest().as_bytes());
        assert_eq!(parse(&v).unwrap().len(), 15);
        v[..TIME.len()].copy_from_slice(FACETS);
        assert!(parse(&v).is_err());
    }
    #[test]
    fn language_candidate_format_preserves_opaque_nonlanguage_sections() {
        let mut fr = vec![0; a10_delta::BANK_BYTES];
        fr[..8].copy_from_slice(a10_delta::BANK_MAGIC);
        let mut en = fr.clone();
        en[40] = 1;
        let old: Vec<&[u8]> = FILES.iter().map(|name| name.as_bytes()).collect();
        let evidence = "1".repeat(64);
        let parent = "2".repeat(64);
        let catalog = "3".repeat(64);
        let record=format!("{LINEAGE}\nparent_image\t{parent}\nfr_delta_catalog\t{catalog}\nen_delta_catalog\t{catalog}\nsource_evidence\t{evidence}\nfr_bank\t{}\nen_bank\t{}\nstatus\tCANDIDATE_NOT_PROMOTED\n",Digest::of(&fr).to_hex(),Digest::of(&en).to_hex());
        let image = repack_language_sections(
            &old,
            &fr,
            &en,
            b"new canonical scope fixture",
            record.as_bytes(),
        )
        .unwrap();
        assert!(image.starts_with(LANGUAGE));
        let sections = parse(&image).unwrap();
        assert_eq!(sections[2..14], old[2..14]);
        assert_eq!(sections[14], b"new canonical scope fixture");
        assert_eq!(sections[0], fr);
        assert_eq!(sections[1], en);
        assert_ne!(bank_pin(&fr, &en), bank_pin(&en, &fr));
        let bad = record.replace("CANDIDATE_NOT_PROMOTED", "PROMOTED");
        assert!(repack_language_sections(&old, &fr, &en, b"scope", bad.as_bytes()).is_err());
        assert!(repack_language_sections(&old, &en, &fr, b"scope", record.as_bytes()).is_err());
        assert!(continue_language(LanguageUpdate {
            source: Path::new("missing"),
            source_pin: Digest::ZERO,
            root: Path::new("missing"),
            fr_catalog: Path::new("missing"),
            fr_catalog_pin: Digest::ZERO,
            en_catalog: Path::new("missing"),
            en_catalog_pin: Digest::ZERO,
            source_evidence_pin: Digest::ZERO,
            output: Path::new("missing")
        })
        .is_err());
    }

    #[test]
    fn single_residual_keeps_the_other_bank_exact() {
        let mut fr = vec![0; a10_delta::BANK_BYTES];
        fr[..8].copy_from_slice(a10_delta::BANK_MAGIC);
        let mut en = fr.clone();
        en[40] = 1;
        let mut new = fr.clone();
        new[41] = 2;
        let mut parent = TIME.to_vec();
        for (n, name) in FILES.iter().enumerate() {
            add(
                &mut parent,
                match n {
                    0 => &fr,
                    1 => &en,
                    _ => name.as_bytes(),
                },
            );
        }
        add(&mut parent, PROFILE);
        add(&mut parent, Tutor::profile().unwrap().manifest().as_bytes());
        add(
            &mut parent,
            Chronology::profile().unwrap().manifest().as_bytes(),
        );
        let make = |lane: &str, f: &[u8], e: &[u8]| {
            format!("{RESIDUAL_SINGLE_LINEAGE}\nlane\t{lane}\nparent_image\t{}\nnew_catalog\t{}\nsource_evidence\t{}\nfr_bank\t{}\nen_bank\t{}\nstatus\tOPT_IN_NOT_PROMOTED\n",Digest::of(&parent).to_hex(),Digest::of(b"catalog").to_hex(),Digest::of(b"source").to_hex(),Digest::of(f).to_hex(),Digest::of(e).to_hex())
        };
        let r = build_residual_frame(
            RESIDUAL_SINGLE,
            &parent,
            &new,
            &en,
            make("FR", &new, &en).as_bytes(),
        )
        .unwrap();
        let p = residual_parts(&r).unwrap();
        assert_eq!(p.lane, Some(ResidualLane::French));
        assert_eq!(p.parent, parent);
        assert_eq!(p.en, en);
        // A re-pinned change of the opposite language is still refused.
        assert!(build_residual_frame(
            RESIDUAL_SINGLE,
            &parent,
            &new,
            &fr,
            make("FR", &new, &fr).as_bytes()
        )
        .is_err());
        assert!(build_residual_frame(
            RESIDUAL_SINGLE,
            &parent,
            &new,
            &en,
            make("EN", &new, &en).as_bytes()
        )
        .is_err());
    }

    #[test]
    fn dormant_residual_is_not_materialized_before_opt_in() {
        let stage = Stage::create(Digest::of(b"residual lazy test")).unwrap();
        let mut fr = vec![0; a10_delta::BANK_BYTES];
        fr[..8].copy_from_slice(a10_delta::BANK_MAGIC);
        let mut en = fr.clone();
        en[40] = 1;
        let source = stage.0.join("source.bin");
        let mut f = File::create_new(&source).unwrap();
        f.write_all(&fr).unwrap();
        f.write_all(&en).unwrap();
        drop(f);
        let mut file = File::open(source).unwrap();
        let mut locator = ResidualLocator {
            fr: (0, Digest::of(&fr)),
            en: (fr.len() as u64, Digest::of(&en)),
            pin: bank_pin(&fr, &en),
            loaded: false,
            lane: None,
        };
        assert!(!stage.0.join("residual").exists());
        let (p, pin) = locator.load(&mut file, &stage.0).unwrap();
        assert_eq!(pin, bank_pin(&fr, &en));
        assert_eq!(fs::read(p.join("fr.bin")).unwrap(), fr);
        assert_eq!(fs::read(p.join("en.bin")).unwrap(), en);
        assert_eq!(locator.load(&mut file, &stage.0).unwrap().0, p);
    }

    #[test]
    fn residual_container_keeps_complete_original_parent() {
        let mut parent = TIME.to_vec();
        for name in FILES {
            add(&mut parent, name.as_bytes());
        }
        add(&mut parent, PROFILE);
        add(&mut parent, Tutor::profile().unwrap().manifest().as_bytes());
        add(
            &mut parent,
            Chronology::profile().unwrap().manifest().as_bytes(),
        );
        let mut fr = vec![0; a10_delta::BANK_BYTES];
        fr[..8].copy_from_slice(a10_delta::BANK_MAGIC);
        let mut en = fr.clone();
        en[40] = 1;
        let catalog = "3".repeat(64);
        let evidence = "1".repeat(64);
        let lineage=format!("{RESIDUAL_LINEAGE}\nparent_image\t{}\nfr_new_catalog\t{catalog}\nen_new_catalog\t{catalog}\nsource_evidence\t{evidence}\nfr_bank\t{}\nen_bank\t{}\nstatus\tOPT_IN_NOT_PROMOTED\n",Digest::of(&parent).to_hex(),Digest::of(&fr).to_hex(),Digest::of(&en).to_hex());
        let raw = build_residual(&parent, &fr, &en, lineage.as_bytes()).unwrap();
        let decoded = residual_parts(&raw).unwrap();
        assert_eq!(decoded.parent, parent);
        assert_eq!(decoded.fr, fr);
        assert_eq!(decoded.en, en);
        assert!(parse(&raw).is_err());
        let bad = lineage.replace(&Digest::of(&parent).to_hex(), &"9".repeat(64));
        assert!(build_residual(&parent, &fr, &en, bad.as_bytes()).is_err());
        assert!(build_residual(&raw, &fr, &en, lineage.as_bytes()).is_err());
    }

    #[test]
    fn strict_framing() {
        let mut v = MAGIC.to_vec();
        for name in FILES {
            add(&mut v, name.as_bytes());
        }
        assert_eq!(parse(&v).unwrap().len(), 15);
        assert!(parse(&v[..v.len() - 1]).is_err());
        v.push(0);
        assert!(parse(&v).is_err());
        v.pop();
        *v.last_mut().unwrap() ^= 1;
        assert!(parse(&v).is_err());
        v[MAGIC.len()..MAGIC.len() + 8].fill(255);
        assert!(parse(&v).is_err());
    }
}
