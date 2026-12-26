//! Host-supplied event and delivery identities, not text identity.
//!
//! Every generation includes the exact previous byte prefix and a pinned
//! incoming batch. New branches may exist; only the host selects/commits its
//! authoritative tip. Neither a digest nor a tenant identifier is an ACL.
use super::*;

pub(super) const MAGIC: &str = "SML-MEMORY-SNAPSHOT-V2";

fn digest(s: &str) -> Result<Digest> {
    let d = Digest::from_hex(s)
        .filter(|d| *d != Digest::ZERO)
        .ok_or("memory V2 digest")?;
    if d.to_hex() != s {
        return Err("memory V2 noncanonical digest".into());
    }
    Ok(d)
}

fn number(s: &str) -> Result<u64> {
    let n: u64 = s.parse()?;
    if n.to_string() != s {
        return Err("memory V2 noncanonical size".into());
    }
    Ok(n)
}

#[derive(Default)]
struct Identities {
    deliveries: BTreeMap<Digest, (Digest, Digest)>,
    events: BTreeMap<Digest, Digest>,
    rows: u64,
}
impl Identities {
    /// Returns the original M/D payload suffix only for a new event.
    fn apply<'a>(&mut self, row: &'a str) -> Result<Option<&'a str>> {
        let mut cols = row.splitn(4, '\t');
        if cols.next() != Some("O") {
            return Err("memory V2 event envelope".into());
        }
        let delivery = digest(cols.next().ok_or("memory V2 delivery")?)?;
        let event = digest(cols.next().ok_or("memory V2 event")?)?;
        let payload = cols.next().ok_or("memory V2 payload")?;
        observation(payload)?;
        let content = Digest::of(payload.as_bytes());
        if let Some(old) = self.deliveries.get(&delivery) {
            if *old != (event, content) {
                return Err("memory V2 conflicting delivery".into());
            }
            self.rows = self.rows.checked_add(1).ok_or("memory V2 row count")?;
            return Ok(None);
        }
        if self.events.get(&event).is_some_and(|p| *p != content) {
            return Err("memory V2 conflicting event".into());
        }
        let new_event = self.events.insert(event, content).is_none();
        self.deliveries.insert(delivery, (event, content));
        self.rows = self.rows.checked_add(1).ok_or("memory V2 row count")?;
        Ok(new_event.then_some(payload))
    }
}

struct Batch {
    expected: Digest,
    remaining: u64,
    hash: Sha256,
}

pub(super) struct Ledger {
    max: u64,
    bytes: u64,
    expected: Digest,
    hash: Sha256,
    batch: Option<Batch>,
    generations: u64,
    ids: Identities,
}
impl Ledger {
    pub(super) fn start(header: &str, tenant: Digest, max: u64, expected: Digest) -> Result<Self> {
        if header != format!("{MAGIC}\t{}\n", tenant.to_hex()) || tenant == Digest::ZERO {
            return Err("memory V2 tenant or header".into());
        }
        let mut ledger = Self {
            max,
            bytes: 0,
            expected,
            hash: Sha256::default(),
            batch: None,
            generations: 0,
            ids: Identities::default(),
        };
        ledger.update(header)?;
        Ok(ledger)
    }
    fn update(&mut self, row: &str) -> Result<()> {
        self.bytes = self
            .bytes
            .checked_add(row.len() as u64)
            .ok_or("memory V2 budget")?;
        if self.bytes > self.max {
            return Err("memory V2 budget".into());
        }
        self.hash.update(row.as_bytes());
        Ok(())
    }
    fn tip(&self) -> Digest {
        Digest(self.hash.clone().finish())
    }
    pub(super) fn bytes(&self) -> u64 {
        self.bytes
    }
    fn boundary(&mut self, row: &str) -> Result<()> {
        let columns: Vec<_> = row
            .strip_suffix('\n')
            .ok_or("memory V2 boundary LF")?
            .split('\t')
            .collect();
        let &["B", parent, size, delta, length] = columns.as_slice() else {
            return Err("memory V2 missing generation boundary".into());
        };
        let parent_len = number(size)?;
        if self.generations == 0 {
            if parent != "-" || parent_len != 0 {
                return Err("memory V2 genesis parent".into());
            }
        } else if parent_len != self.bytes || digest(parent)? != self.tip() {
            return Err("memory V2 predecessor mismatch".into());
        }
        let length = number(length)?;
        if length == 0 {
            return Err("memory V2 empty batch".into());
        }
        let total = self
            .bytes
            .checked_add(row.len() as u64)
            .and_then(|n| n.checked_add(length))
            .ok_or("memory V2 budget")?;
        if total > self.max {
            return Err("memory V2 budget".into());
        }
        self.batch = Some(Batch {
            expected: digest(delta)?,
            remaining: length,
            hash: Sha256::default(),
        });
        self.update(row)
    }
    pub(super) fn accept<'a>(&mut self, row: &'a str) -> Result<Option<&'a str>> {
        if !row.ends_with('\n') || row.len() as u64 > ROW_LIMIT {
            return Err("memory V2 incomplete or oversized row".into());
        }
        let Some(batch) = &mut self.batch else {
            self.boundary(row)?;
            return Ok(None);
        };
        batch.remaining = batch
            .remaining
            .checked_sub(row.len() as u64)
            .ok_or("memory V2 boundary crossed")?;
        let payload = self.ids.apply(row)?;
        batch.hash.update(row.as_bytes());
        if batch.remaining == 0 {
            if Digest(batch.hash.clone().finish()) != batch.expected {
                return Err("memory V2 batch pin mismatch".into());
            }
            self.batch = None;
            self.generations = self
                .generations
                .checked_add(1)
                .ok_or("memory V2 generations")?;
        }
        self.update(row)?;
        Ok(payload)
    }
    fn complete(&self) -> Result<()> {
        if self.batch.is_some() || self.generations == 0 {
            Err("memory V2 incomplete generation".into())
        } else {
            Ok(())
        }
    }
    fn verify_tip(&self) -> Result<()> {
        self.complete()?;
        if self.tip() != self.expected {
            return Err("memory V2 tip mismatch".into());
        }
        Ok(())
    }
    pub(super) fn finish(self) -> Result<Digest> {
        self.verify_tip()?;
        self.report();
        Ok(self.tip())
    }
    fn report(&self) {
        eprintln!(
            "memory_v2 generations={} events={} deliveries={} rows={} bytes={}",
            self.generations,
            self.ids.events.len(),
            self.ids.deliveries.len(),
            self.ids.rows,
            self.bytes
        );
    }
}

#[cfg(unix)]
pub(super) fn build(args: &[OsString]) -> Result<()> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

    let [tenant, max, parent, parent_pin, delta, delta_pin, output] = args else {
        return Err("--memory-snapshot-build TENANT MAX PARENT|- PARENT_PIN|- DELTA DELTA_PIN OUTPUT --event-ledger-v2".into());
    };
    let tenant = pin(tenant)?;
    let max = budget(max)?;
    let previous = match (parent == "-", parent_pin == "-") {
        (true, true) => None,
        (false, false) => Some(pin(parent_pin)?),
        _ => return Err("memory V2 parent pair".into()),
    };
    let delta_pin = pin(delta_pin)?;
    let delta_file = open_private(delta.as_ref(), max)?;
    let delta_len = delta_file.metadata()?.len();
    let mut incoming = BufReader::new(delta_file);
    let path = Path::new(output);
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let dir_meta = fs::symlink_metadata(dir)?;
    if !dir_meta.is_dir() || dir_meta.mode() & 0o077 != 0 {
        return Err("memory V2 private output directory".into());
    }
    let dir_file = File::open(dir)?;
    if (dir_file.metadata()?.dev(), dir_file.metadata()?.ino()) != (dir_meta.dev(), dir_meta.ino())
    {
        return Err("memory V2 output directory identity".into());
    }
    // Exclusive output only, with the old generation untouched.
    let mut file = File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    let meta = file.metadata()?;
    let identity = |m: &fs::Metadata| (m.dev(), m.ino());
    let result = (|| -> Result<Digest> {
        if meta.mode() & 0o077 != 0 || meta.nlink() != 1 || meta.uid() != dir_meta.uid() {
            return Err("memory V2 private output identity".into());
        }
        let mut archive = Archive::default();
        let mut validate = |payload: &str, end: u64| -> Result<()> {
            let (kind, key, body) = observation(payload)?;
            archive.append(kind, key, body, end - 1 - body.len() as u64)
        };
        let header = format!("{MAGIC}\t{}\n", tenant.to_hex());
        let mut ledger = Ledger::start(&header, tenant, max, previous.unwrap_or(Digest::ZERO))?;
        file.write_all(header.as_bytes())?;
        if previous.is_some() {
            let mut input = BufReader::new(open_private(parent.as_ref(), max)?);
            if line(&mut input)?.as_deref() != Some(header.as_str()) {
                return Err("memory V2 parent format or tenant".into());
            }
            while let Some(row) = line(&mut input)? {
                if let Some(payload) = ledger.accept(&row)? {
                    validate(payload, ledger.bytes())?;
                }
                file.write_all(row.as_bytes())?;
            }
            ledger.verify_tip()?;
        }
        let (parent, parent_len) =
            previous.map_or_else(|| ("-".into(), 0), |d| (d.to_hex(), ledger.bytes()));
        let boundary = format!(
            "B\t{parent}\t{parent_len}\t{}\t{delta_len}\n",
            delta_pin.to_hex()
        );
        ledger.accept(&boundary)?;
        file.write_all(boundary.as_bytes())?;
        let mut consumed = 0u64;
        while let Some(row) = line(&mut incoming)? {
            // The delta file consists of event rows only; it cannot start
            // another boundary or emit a question.
            if !row.starts_with("O\t") {
                return Err("memory V2 delta must contain only event envelopes".into());
            }
            consumed = consumed
                .checked_add(row.len() as u64)
                .ok_or("memory V2 delta size")?;
            if consumed > delta_len {
                return Err("memory V2 delta size".into());
            }
            if let Some(payload) = ledger.accept(&row)? {
                validate(payload, ledger.bytes())?;
            }
            file.write_all(row.as_bytes())?;
        }
        if consumed != delta_len {
            return Err("memory V2 delta size".into());
        }
        ledger.complete()?;
        file.sync_all()?;
        dir_file.sync_all()?;
        let named = fs::symlink_metadata(path)?;
        if !named.is_file() || identity(&named) != identity(&meta) || named.nlink() != 1 {
            return Err("memory V2 output substituted".into());
        }
        ledger.report();
        Ok(ledger.tip())
    })();
    match result {
        Ok(digest) => {
            println!("{}", digest.to_hex());
            Ok(())
        }
        Err(e) => {
            drop(file);
            // Do not unlink a substituted path. No returned pin admits a
            // partial generation, even if cleanup itself cannot proceed.
            if fs::symlink_metadata(path).is_ok_and(|m| identity(&m) == identity(&meta)) {
                fs::remove_file(path)?;
                dir_file.sync_all()?;
            }
            Err(e)
        }
    }
}
