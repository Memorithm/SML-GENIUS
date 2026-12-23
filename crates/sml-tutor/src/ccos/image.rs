//! SMGCC001. Fixed section order and names; no arbitrary archive entries.
//! Pin must be supplied by a trusted caller independently of the image.
use super::{initial, Digest, Memory};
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
    raw = raw.strip_prefix(MAGIC).ok_or("schema")?;
    let mut sections = vec![];
    for _ in FILES {
        let header = raw.get(..40).ok_or("short frame")?;
        let n = usize::try_from(u64::from_le_bytes(header[..8].try_into()?))?;
        let b = raw[40..].get(..n).ok_or("truncated section")?;
        if n == 0 || Digest::of(b).0 != header[8..] {
            return Err("section identity".into());
        }
        sections.push(b);
        raw = &raw[40 + n..];
    }
    if !raw.is_empty() {
        return Err("trailing data".into());
    }
    Ok(sections)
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
        let offset = (raw.len() - s[14].len() - 40 - s[13].len()) as u64;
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
