//! Opt-in host-owned inference/idle-study arbitration. The learner cannot
//! authorize a source or promote a model. File locks signal actual readers,
//! including readers waiting for a study unit to yield; CPU load is not an
//! indication that users are absent.
use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io::{self, Write},
    path::{Path, PathBuf},
};

const MARKER: &[u8] = b"SML_STUDY_PRIORITY_V1\n";
const INTENT: &str = "inference-intent.lock";
const RESOURCE: &str = "study-resource.lock";
const PROTOCOL: &str = "PROTOCOL";

#[derive(Clone, Debug)]
pub struct StudyArbiter {
    root: PathBuf,
}

/// Held from the arrival of an actual inference request to its completion.
/// Shared intent is obtained *before* waiting for the resource; study workers
/// can therefore notice pending inference while still processing a unit.
#[must_use]
pub struct InferenceLease {
    _intent: File,
    _resource: File,
}

/// Held only during one bounded, checkpointable study unit. There is no
/// background trainer, no forced process kill, and no authority to edit live
/// weights. The caller must poll `yield_requested` at safe boundaries.
#[must_use]
pub struct StudyLease {
    arbiter: StudyArbiter,
    _resource: File,
}

fn refusal(s: &str) -> io::Error {
    io::Error::other(s)
}
fn exact_root(root: &Path) -> io::Result<()> {
    if !root.is_absolute() || root.canonicalize()? != root || !root.symlink_metadata()?.is_dir() {
        return Err(refusal("study root must be a canonical plain directory"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if root.metadata()?.permissions().mode() & 0o077 != 0 {
            return Err(refusal("study root not private"));
        }
    }
    Ok(())
}
fn exact_file(root: &Path, name: &str) -> io::Result<File> {
    exact_root(root)?;
    let p = root.join(name);
    let before = p.symlink_metadata()?;
    if !before.is_file() || p.canonicalize()? != p {
        return Err(refusal("study control file alias or wrong type"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        if before.nlink() != 1
            || before.permissions().mode() & 0o077 != 0
            || before.uid() != root.metadata()?.uid()
        {
            return Err(refusal("study control file not private"));
        }
    }
    let f = OpenOptions::new().read(true).write(true).open(&p)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let after = f.metadata()?;
        let current = p.symlink_metadata()?;
        if !current.is_file()
            || (before.dev(), before.ino()) != (after.dev(), after.ino())
            || (after.dev(), after.ino()) != (current.dev(), current.ino())
        {
            return Err(refusal("study control file replaced"));
        }
    }
    Ok(f)
}

impl StudyArbiter {
    /// Operator-host initialization. Never reuse or remove a preexisting root.
    pub fn initialize(root: &Path) -> io::Result<Self> {
        if !root.is_absolute()
            || root.parent().and_then(|p| p.canonicalize().ok()).as_deref() != root.parent()
        {
            return Err(refusal("canonical study root parent required"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new().mode(0o700).create(root)?;
        }
        #[cfg(not(unix))]
        {
            fs::create_dir(root)?;
        }
        for (name, bytes) in [(INTENT, &b""[..]), (RESOURCE, &b""[..]), (PROTOCOL, MARKER)] {
            let mut opts = OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            let mut f = opts.open(root.join(name))?;
            f.write_all(bytes)?;
            f.sync_all()?;
        }
        #[cfg(unix)]
        {
            File::open(root)?.sync_all()?;
        }
        Self::open(root)
    }
    pub fn open(root: &Path) -> io::Result<Self> {
        exact_root(root)?;
        let mut marker = exact_file(root, PROTOCOL)?;
        let mut b = Vec::new();
        std::io::Read::read_to_end(&mut std::io::Read::take(&mut marker, 128), &mut b)?;
        if b != MARKER {
            return Err(refusal("study priority protocol mismatch"));
        }
        exact_file(root, INTENT)?;
        exact_file(root, RESOURCE)?;
        Ok(Self {
            root: root.to_path_buf(),
        })
    }
    /// Only actual inference calls configured by the host use this path.
    pub fn inference(&self) -> io::Result<InferenceLease> {
        let intent = exact_file(&self.root, INTENT)?;
        intent.lock_shared()?;
        let resource = exact_file(&self.root, RESOURCE)?;
        resource.lock_shared()?;
        Ok(InferenceLease {
            _intent: intent,
            _resource: resource,
        })
    }
    /// Never queue a new study unit ahead of a waiting reader. The intent
    /// exclusive lock is released immediately once the resource is acquired.
    pub fn try_study(&self) -> io::Result<Option<StudyLease>> {
        let intent = exact_file(&self.root, INTENT)?;
        match intent.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(e)) => return Err(e),
        }
        let resource = exact_file(&self.root, RESOURCE)?;
        match resource.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(e)) => return Err(e),
        }
        drop(intent);
        Ok(Some(StudyLease {
            arbiter: self.clone(),
            _resource: resource,
        }))
    }
}
impl StudyLease {
    /// True if an active/pending inference request exists. A read/lock error
    /// must stop the study unit at its next safe boundary, not grant admission.
    pub fn yield_requested(&self) -> io::Result<bool> {
        let intent = exact_file(&self.arbiter.root, INTENT)?;
        match intent.try_lock() {
            Ok(()) => Ok(false),
            Err(TryLockError::WouldBlock) => Ok(true),
            Err(TryLockError::Error(e)) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::mpsc,
        thread,
        time::{Duration, SystemTime, UNIX_EPOCH},
    };
    fn root() -> PathBuf {
        std::env::temp_dir().join(format!(
            "sml-study-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }
    #[test]
    fn pending_inference_wins_at_safe_boundary() {
        let root = root();
        let a = StudyArbiter::initialize(&root).unwrap();
        let train = a.try_study().unwrap().unwrap();
        assert!(!train.yield_requested().unwrap());
        assert!(a.try_study().unwrap().is_none());
        let b = a.clone();
        let (done_tx, done_rx) = mpsc::channel::<()>();
        let (loaded_tx, loaded_rx) = mpsc::channel::<()>();
        let worker = thread::spawn(move || {
            let _inference = b.inference().unwrap();
            loaded_tx.send(()).unwrap();
            done_rx.recv().unwrap();
        });
        for _ in 0..100 {
            if train.yield_requested().unwrap() {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(train.yield_requested().unwrap());
        assert!(a.try_study().unwrap().is_none());
        assert!(loaded_rx.recv_timeout(Duration::from_millis(10)).is_err());
        drop(train);
        loaded_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(a.try_study().unwrap().is_none());
        done_tx.send(()).unwrap();
        worker.join().unwrap();
        assert!(a.try_study().unwrap().is_some());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn shared_readers_and_invalid_control_fail_closed() {
        let root = root();
        let a = StudyArbiter::initialize(&root).unwrap();
        let x = a.inference().unwrap();
        let y = a.inference().unwrap();
        assert!(a.try_study().unwrap().is_none());
        drop(x);
        assert!(a.try_study().unwrap().is_none());
        drop(y);
        assert!(a.try_study().unwrap().is_some());
        assert!(StudyArbiter::initialize(&root).is_err());
        fs::write(root.join(PROTOCOL), b"wrong").unwrap();
        assert!(StudyArbiter::open(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
