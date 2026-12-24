//! SMGCC001 through SMGCC003. Fixed section order, no arbitrary archive entries.
//! Pin must be supplied by a trusted caller independently of the image.
use super::{chronology::Chronology, initial, scalar::Tutor, Digest, Memory};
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
fn parse(mut raw: &[u8]) -> Result<Vec<&[u8]>> {
    let time = raw.starts_with(TIME);
    let extended = time || raw.starts_with(FACETS);
    raw = raw
        .strip_prefix(if time {
            TIME
        } else if extended {
            FACETS
        } else {
            MAGIC
        })
        .ok_or("schema")?;
    let mut sections = vec![];
    for _ in 0..FILES.len() + 2 * usize::from(extended) + usize::from(time) {
        let header = raw.get(..40).ok_or("short frame")?;
        let n = usize::try_from(u64::from_le_bytes(header[..8].try_into()?))?;
        let b = raw[40..].get(..n).ok_or("truncated section")?;
        if n == 0 || Digest::of(b).0 != header[8..] {
            return Err("section identity".into());
        }
        sections.push(b);
        raw = &raw[40 + n..];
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
pub struct Image {
    pub memory: Memory,
    pub experts: Inference,
    pub tutor: Option<Tutor>,
    pub chronology: Option<Chronology>,
    file: File,
    offset: u64,
    stage: Stage,
}
impl Image {
    pub fn open(path: &Path, pin: Digest) -> Result<Self> {
        let mut file = File::open(path)?;
        if !file.metadata()?.is_file() {
            return Err("expected model file".into());
        }
        let mut raw = vec![];
        Read::by_ref(&mut file)
            .take(LIMIT as u64 + 1)
            .read_to_end(&mut raw)?;
        if raw.len() > LIMIT || Digest::of(&raw) != pin {
            return Err("model identity".into());
        }
        let s = parse(&raw)?;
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
        Ok(Self {
            memory,
            experts,
            tutor: (!raw.starts_with(MAGIC)).then(Tutor::profile).transpose()?,
            chronology: raw
                .starts_with(TIME)
                .then(Chronology::profile)
                .transpose()?,
            file,
            offset,
            stage,
        })
    }
    pub fn weights(&self) -> (&Path, &'static str) {
        (&self.stage.0, PIN)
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
