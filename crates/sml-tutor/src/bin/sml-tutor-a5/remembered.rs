//! Episodic memory that outlives a question and a process.
//!
//! One private text file: a header, then one line per observation,
//! `DIGEST<TAB>M<TAB>SESSION<TAB>TEXT`. Each digest covers the previous one,
//! so a changed, missing or moved line is detected when the file is opened.
//! The file is only ever appended to. A line without its end is a write that
//! was interrupted before it was confirmed; it is dropped and reported.
use super::*;
use std::fs::TryLockError;

const HEADER: &str = "SML_EPISODIC_MEMORY_V1\n";
const ROW: u64 = 1 << 20;

pub(super) struct Remembered {
    file: File,
    end: u64,
    chain: Digest,
    known: BTreeSet<Digest>,
    kept: usize,
    added: usize,
    repeated: usize,
    unsynced: bool,
}
fn link(chain: &Digest, session: u64, text: &str) -> Digest {
    let mut c = Canonical::new("SML_EPISODIC_MEMORY_V1");
    c.digest(chain).u64(session).str(text);
    c.finish()
}
/// Mutable counterpart to the private snapshot file guard. The host still
/// authorizes the location; no implicit global memory is created. Existing
/// files are never opened with create/truncate, and the opened identity is
/// checked before any write, even if a pathname was replaced concurrently.
#[cfg(unix)]
fn open_owned_memory(path: &Path) -> Result<File> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

    let private = |m: &fs::Metadata| m.is_file() && m.mode() & 0o077 == 0 && m.nlink() == 1;
    let before = match fs::symlink_metadata(path) {
        Ok(meta) if private(&meta) => Some(meta),
        Ok(_) => return Err("episodic memory must be private, regular and unaliased".into()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(err.into()),
    };
    let mut options = File::options();
    options.read(true).append(true);
    if before.is_none() {
        options.create_new(true).mode(0o600);
    }
    let file = options.open(path)?;
    let opened = file.metadata()?;
    let named = fs::symlink_metadata(path)?;
    let identity = |m: &fs::Metadata| (m.dev(), m.ino());
    if !private(&opened)
        || !private(&named)
        || identity(&opened) != identity(&named)
        || before
            .as_ref()
            .is_some_and(|m| identity(m) != identity(&opened))
    {
        return Err("episodic memory file identity".into());
    }
    Ok(file)
}

#[cfg(not(unix))]
fn open_owned_memory(_path: &Path) -> Result<File> {
    Err("episodic memory private-file checks require a Unix host".into())
}

impl Remembered {
    /// Open or create the memory and hand every observation, in order, to
    /// `each` with its session, its text and the position of the text.
    pub fn open(path: &Path, mut each: impl FnMut(u64, &str, u64) -> Result<()>) -> Result<Self> {
        let mut file = open_owned_memory(path)?;
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err("the episodic memory is used by another process".into())
            }
            Err(TryLockError::Error(e)) => return Err(e.into()),
        }
        let mut out = Self {
            file: file.try_clone()?,
            end: 0,
            chain: Digest::of(HEADER.as_bytes()),
            known: BTreeSet::new(),
            kept: 0,
            added: 0,
            repeated: 0,
            unsynced: false,
        };
        let size = file.metadata()?.len();
        let mut src = BufReader::new(&file);
        let mut head = vec![];
        Read::by_ref(&mut src)
            .take(HEADER.len() as u64)
            .read_to_end(&mut head)?;
        if !HEADER.as_bytes().starts_with(&head) {
            return Err("not an episodic memory".into());
        }
        if head.len() < HEADER.len() {
            // New, or interrupted while it was created.
            drop(src);
            file.set_len(0)?;
            file.write_all(HEADER.as_bytes())?;
            file.sync_all()?;
            if let Some(dir) = path.parent() {
                let dir = if dir.as_os_str().is_empty() {
                    Path::new(".")
                } else {
                    dir
                };
                File::open(dir)?.sync_all()?;
            }
            out.end = HEADER.len() as u64;
            return Ok(out);
        }
        out.end = HEADER.len() as u64;
        let mut line = vec![];
        loop {
            line.clear();
            Read::by_ref(&mut src)
                .take(ROW + 128)
                .read_until(b'\n', &mut line)?;
            if line.is_empty() {
                break;
            }
            let Some((b'\n', row)) = line.split_last() else {
                if out.end + line.len() as u64 != size {
                    return Err("oversized line in the episodic memory".into());
                }
                eprintln!("episodic_memory_interrupted_bytes={}", line.len());
                file.set_len(out.end)?;
                file.sync_all()?;
                break;
            };
            let damaged = || format!("damaged episodic memory at observation {}", out.kept + 1);
            let row = std::str::from_utf8(row).map_err(|_| damaged())?;
            let v: Vec<_> = row.splitn(4, '\t').collect();
            let &[pin, "M", session, text] = v.as_slice() else {
                return Err(damaged().into());
            };
            let id = session.parse::<u64>().map_err(|_| damaged())?;
            let chain = link(&out.chain, id, text);
            if chain.to_hex() != pin || id.to_string() != session {
                return Err(damaged().into());
            }
            each(id, text, out.end + (row.len() - text.len()) as u64)?;
            out.chain = chain;
            out.known.insert(link(&Digest::ZERO, id, text));
            out.kept += 1;
            out.end += line.len() as u64;
        }
        Ok(out)
    }
    /// The evidence is read back from the memory itself.
    pub fn evidence(&self) -> Result<File> {
        Ok(self.file.try_clone()?)
    }
    /// Position that the text will have, or nothing when the same session
    /// already holds the same text: replaying a journal adds no second fact.
    pub fn place(&mut self, session: u64, text: &str) -> Option<u64> {
        if self.known.contains(&link(&Digest::ZERO, session, text)) {
            self.repeated += 1;
            return None;
        }
        Some(self.end + self.row(session, text).len() as u64 - 1 - text.len() as u64)
    }
    fn row(&self, session: u64, text: &str) -> String {
        let pin = link(&self.chain, session, text).to_hex();
        format!("{pin}\tM\t{session}\t{text}\n")
    }
    pub fn keep(&mut self, session: u64, text: &str) -> Result<()> {
        let row = self.row(session, text);
        self.file.write_all(row.as_bytes())?;
        self.unsynced = true;
        self.end += row.len() as u64;
        self.chain = link(&self.chain, session, text);
        self.known.insert(link(&Digest::ZERO, session, text));
        self.added += 1;
        Ok(())
    }
    /// Called before every answer: no answer cites a fact that a power cut
    /// could still erase.
    pub fn sync(&mut self) -> Result<()> {
        if std::mem::take(&mut self.unsynced) {
            self.file.sync_data()?;
        }
        Ok(())
    }
    pub fn finish(mut self) -> Result<()> {
        self.sync()?;
        eprintln!(
            "episodic_memory recalled={} added={} repeated={} bytes={}",
            self.kept, self.added, self.repeated, self.end
        );
        Ok(())
    }
}
