//! Host-owned, immutable multi-session observations. A query is not an
//! observation, and neither a digest nor a session ID grants authorization.
use super::*;
use sml_core::elastic_ngram_paged_sha::Sha256;
use std::io::BufRead;

#[path = "memory_snapshot_v2.rs"]
mod v2;

const MAGIC: &str = "SML-MEMORY-SNAPSHOT-V1";
const ROW_LIMIT: u64 = 1 << 20;
const QUERY_LIMIT: u64 = 8192;
// Two signed i64 clocks, tab separators, T and Q tags and LF.
const QUERY_FILE_LIMIT: u64 = QUERY_LIMIT + 50;

fn pin(s: &OsString) -> Result<Digest> {
    let d = Digest::from_hex(s.to_str().ok_or("memory pin encoding")?)
        .filter(|d| *d != Digest::ZERO)
        .ok_or("memory pin")?;
    Ok(d)
}

fn budget(s: &OsString) -> Result<u64> {
    let n: u64 = s.to_str().ok_or("memory budget encoding")?.parse()?;
    if n == 0 {
        return Err("memory budget".into());
    }
    Ok(n)
}

// Host must supply an already authorized path. Refuse symlinks, non-private,
// aliased, oversized and substituted files; this is not an ACL service.
#[cfg(unix)]
pub(super) fn open_private(path: &Path, max: u64) -> Result<File> {
    use std::os::unix::fs::MetadataExt;
    let before = fs::symlink_metadata(path)?;
    if !before.is_file() || before.mode() & 0o077 != 0 || before.nlink() != 1 || before.len() > max
    {
        return Err("memory private regular file or budget".into());
    }
    let file = File::open(path)?;
    let after = file.metadata()?;
    if !after.is_file()
        || after.mode() & 0o077 != 0
        || after.nlink() != 1
        || after.len() != before.len()
        || (after.dev(), after.ino()) != (before.dev(), before.ino())
    {
        return Err("memory file identity".into());
    }
    Ok(file)
}

#[cfg(not(unix))]
pub(super) fn open_private(_path: &Path, _max: u64) -> Result<File> {
    Err("memory snapshot private-file checks require a Unix host".into())
}

pub(super) fn line<R: BufRead>(src: &mut R) -> Result<Option<String>> {
    let mut row = String::new();
    if Read::by_ref(src).take(ROW_LIMIT).read_line(&mut row)? == 0 {
        return Ok(None);
    }
    if !row.ends_with('\n') {
        return Err("memory incomplete or oversized row".into());
    }
    Ok(Some(row))
}

// Preserve the historical journal grammar, but require an explicit role
// and date, rather than silently treating undated assistant text as user fact.
fn observation(row: &str) -> Result<(&str, &str, &str)> {
    let mut cols = row.strip_suffix('\n').ok_or("memory row")?.splitn(3, '\t');
    let kind = cols.next().ok_or("memory kind")?;
    let key = cols.next().ok_or("memory key")?;
    let body = cols.next().ok_or("memory body")?;
    if !matches!(kind, "M" | "D") || !valid_line(body) {
        return Err("memory observations only".into());
    }
    let mut words = body.splitn(5, ' ');
    let (Some(date), Some(weekday), Some(time), Some(role), Some(text)) = (
        words.next(),
        words.next(),
        words.next(),
        words.next(),
        words.next(),
    ) else {
        return Err("memory dated role".into());
    };
    let clock = time.as_bytes();
    if date.len() != 10
        || sml_tutor::episodic::calendar::header(body).is_none()
        || !weekday.starts_with('(')
        || !weekday.ends_with(')')
        || clock.len() != 5
        || clock[2] != b':'
        || !clock
            .iter()
            .enumerate()
            .all(|(i, b)| i == 2 || b.is_ascii_digit())
        || time[..2].parse::<u8>()? > 23
        || time[3..].parse::<u8>()? > 59
        || !matches!(role, "user" | "assistant")
        || text.trim().is_empty()
    {
        return Err("memory dated role".into());
    }
    Ok((kind, key, body))
}

pub(super) struct Snapshot {
    hash: Sha256,
    expected: Digest,
    bytes: u64,
    max: u64,
    batches: Vec<(Digest, u64)>,
    batch_index: usize,
    batch_bytes: u64,
    batch_hash: Sha256,
}
impl Snapshot {
    pub(super) fn start<R: BufRead>(
        source: &mut R,
        tenant: Digest,
        expected: Digest,
        max: u64,
    ) -> Result<Self> {
        let header = line(source)?.ok_or("missing memory header")?;
        Self::start_header(header, tenant, expected, max)
    }
    fn start_header(header: String, tenant: Digest, expected: Digest, max: u64) -> Result<Self> {
        let fields: Vec<_> = header.trim_end_matches('\n').split('\t').collect();
        if fields.len() != 4
            || fields[0] != MAGIC
            || Digest::from_hex(fields[1]) != Some(tenant)
            || (fields[2] != "-"
                && Digest::from_hex(fields[2])
                    .filter(|d| *d != Digest::ZERO)
                    .is_none())
        {
            return Err("memory tenant or lineage".into());
        }
        let mut batches = Vec::new();
        let mut seen = BTreeSet::new();
        for entry in fields[3].split(',') {
            let (d, n) = entry.split_once(':').ok_or("memory batch descriptor")?;
            let digest = Digest::from_hex(d)
                .filter(|v| *v != Digest::ZERO)
                .ok_or("memory batch pin")?;
            let n: u64 = n.parse()?;
            if n == 0 || !seen.insert(digest) {
                return Err("memory repeated or empty batch".into());
            }
            batches.push((digest, n));
        }
        if batches.is_empty() || ((fields[2] == "-") != (batches.len() == 1)) {
            return Err("memory batch lineage".into());
        }
        let total = batches
            .iter()
            .try_fold(header.len() as u64, |sum, (_, n)| sum.checked_add(*n))
            .ok_or("memory budget")?;
        if total > max {
            return Err("memory budget".into());
        }
        let mut s = Self {
            hash: Sha256::default(),
            expected,
            bytes: 0,
            max,
            batches,
            batch_index: 0,
            batch_bytes: 0,
            batch_hash: Sha256::default(),
        };
        s.update(&header)?;
        Ok(s)
    }
    fn update(&mut self, row: &str) -> Result<()> {
        self.bytes = self
            .bytes
            .checked_add(row.len() as u64)
            .ok_or("memory budget")?;
        if self.bytes > self.max {
            return Err("memory budget".into());
        }
        self.hash.update(row.as_bytes());
        Ok(())
    }
    pub(super) fn accept(&mut self, row: &str) -> Result<()> {
        observation(row)?;
        let (expected, size) = *self
            .batches
            .get(self.batch_index)
            .ok_or("memory extra observation")?;
        self.batch_bytes = self
            .batch_bytes
            .checked_add(row.len() as u64)
            .ok_or("memory batch size")?;
        if self.batch_bytes > size {
            return Err("memory batch boundary".into());
        }
        self.batch_hash.update(row.as_bytes());
        if self.batch_bytes == size {
            if Digest(std::mem::take(&mut self.batch_hash).finish()) != expected {
                return Err("memory batch pin mismatch".into());
            }
            self.batch_bytes = 0;
            self.batch_index += 1;
        }
        self.update(row)
    }
    pub(super) fn bytes(&self) -> u64 {
        self.bytes
    }
    pub(super) fn finish(self) -> Result<()> {
        if self.batch_index != self.batches.len()
            || self.batch_bytes != 0
            || Digest(self.hash.finish()) != self.expected
        {
            return Err("memory snapshot pin mismatch".into());
        }
        Ok(())
    }
}

/// The native reader keeps offsets in the original file. V2 metadata and
/// exact redeliveries do not enter Archive or Conversation.
pub(super) struct ReadSnapshot(ReaderVariant);
enum ReaderVariant {
    V1(Snapshot),
    V2(v2::Ledger),
}
impl ReadSnapshot {
    pub(super) fn start<R: BufRead>(
        src: &mut R,
        tenant: Digest,
        expected: Digest,
        max: u64,
    ) -> Result<Self> {
        let header = line(src)?.ok_or("missing memory header")?;
        if header.starts_with(v2::MAGIC) {
            Ok(Self(ReaderVariant::V2(v2::Ledger::start(
                &header, tenant, max, expected,
            )?)))
        } else {
            Ok(Self(ReaderVariant::V1(Snapshot::start_header(
                header, tenant, expected, max,
            )?)))
        }
    }
    pub(super) fn accept<'a>(&mut self, row: &'a str) -> Result<Option<&'a str>> {
        match &mut self.0 {
            ReaderVariant::V1(s) => {
                s.accept(row)?;
                Ok(Some(row))
            }
            ReaderVariant::V2(s) => s.accept(row),
        }
    }
    pub(super) fn bytes(&self) -> u64 {
        match &self.0 {
            ReaderVariant::V1(s) => s.bytes(),
            ReaderVariant::V2(s) => s.bytes(),
        }
    }
    pub(super) fn finish(self) -> Result<()> {
        match self.0 {
            ReaderVariant::V1(s) => s.finish(),
            ReaderVariant::V2(s) => s.finish().map(|_| ()),
        }
    }
}

pub(super) struct Query {
    pub tenant: Digest,
    pub expected: Digest,
    pub max: u64,
    pub question: String,
    pub kind: &'static str,
    pub lasting: bool,
    pub clock: Option<(i64, i64)>,
}
impl Query {
    pub(super) fn parse(
        tenant: &OsString,
        expected: &OsString,
        max: &OsString,
        query: &OsString,
    ) -> Result<Self> {
        let mut question = String::new();
        open_private(query.as_ref(), QUERY_FILE_LIMIT)?
            .take(QUERY_FILE_LIMIT + 1)
            .read_to_string(&mut question)?;
        if question.len() as u64 > QUERY_FILE_LIMIT {
            return Err("memory query budget".into());
        }
        let text = question.strip_suffix('\n').unwrap_or(&question);
        fn explicit_query(row: &str) -> Result<(&'static str, &str)> {
            if let Some(q) = row.strip_prefix("Q\t-\t") {
                Ok(("R", q))
            } else if let Some(q) = row.strip_prefix("N\t-\t") {
                Ok(("N", q))
            } else {
                Err("memory query row".into())
            }
        }
        let (kind, q, clock) = if let Some((line, query)) = text.split_once('\n') {
            let [tag, valid, known]: [&str; 3] = line
                .split('\t')
                .collect::<Vec<_>>()
                .try_into()
                .map_err(|_| "memory query clock")?;
            if tag != "T" {
                return Err("memory query clock".into());
            }
            let (kind, q) = explicit_query(query)?;
            (
                kind,
                q,
                Some((valid.parse::<i64>()?, known.parse::<i64>()?)),
            )
        } else if text.starts_with("Q\t") || text.starts_with("N\t") {
            let (kind, q) = explicit_query(text)?;
            (kind, q, None)
        } else {
            ("R", text, None)
        };
        if q.len() as u64 > QUERY_LIMIT || !valid_line(q) {
            return Err("memory query must be one private question".into());
        }
        Ok(Self {
            tenant: pin(tenant)?,
            expected: pin(expected)?,
            max: budget(max)?,
            question: q.to_owned(),
            kind,
            lasting: true,
            clock,
        })
    }
}

#[cfg(unix)]
pub(crate) fn build(args: &[OsString]) -> Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    if let [v2_args @ .., switch] = args {
        if switch == "--event-ledger-v2" {
            return v2::build(v2_args);
        }
    }
    let [tenant, max, parent, parent_pin, delta, delta_pin, output] = args else {
        return Err("--memory-snapshot-build TENANT_PIN MAX_BYTES PARENT|- PARENT_PIN|- DELTA DELTA_PIN NEW_SNAPSHOT".into());
    };
    let tenant = pin(tenant)?;
    let max = budget(max)?;
    let previous = match (parent == "-", parent_pin == "-") {
        (true, true) => None,
        (false, false) => Some(pin(parent_pin)?),
        _ => return Err("memory parent pair".into()),
    };
    let delta_expected = pin(delta_pin)?;
    let delta_file = open_private(delta.as_ref(), max)?;
    let delta_bytes = delta_file.metadata()?.len();
    if delta_bytes == 0 {
        return Err("memory empty delta".into());
    }
    let mut additions = BufReader::new(delta_file);
    let mut prior = previous
        .map(|expected| -> Result<_> {
            let mut input = BufReader::new(open_private(parent.as_ref(), max)?);
            let old = Snapshot::start(&mut input, tenant, expected, max)?;
            Ok((input, old))
        })
        .transpose()?;
    let mut batches = prior
        .as_ref()
        .map_or_else(Vec::new, |(_, old)| old.batches.clone());
    if batches.iter().any(|(digest, _)| *digest == delta_expected) {
        return Err("memory repeated delta".into());
    }
    batches.push((delta_expected, delta_bytes));
    let roster = batches
        .iter()
        .map(|(d, n)| format!("{}:{n}", d.to_hex()))
        .collect::<Vec<_>>()
        .join(",");
    let header = format!(
        "{MAGIC}\t{}\t{}\t{roster}\n",
        tenant.to_hex(),
        previous.map_or_else(|| "-".into(), |d| d.to_hex())
    );
    if header.len() as u64 > ROW_LIMIT {
        return Err("memory lineage header limit".into());
    }

    let path = Path::new(output);
    // Newly created only. A partial write has no returned pin and cannot
    // be admitted. Never replace the parent or an earlier committed output.
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    let result = (|| -> Result<Digest> {
        let mut hash = Sha256::default();
        let mut bytes = 0u64;
        let mut archive = Archive::default();
        let mut emit = |row: &str| -> Result<()> {
            bytes = bytes.checked_add(row.len() as u64).ok_or("memory budget")?;
            if bytes > max {
                return Err("memory budget".into());
            }
            file.write_all(row.as_bytes())?;
            hash.update(row.as_bytes());
            Ok(())
        };
        emit(&header)?;
        let mut accept = |row: &str| -> Result<()> {
            let (kind, key, body) = observation(row)?;
            // Same page metadata, bounds and text validation as the native reader.
            archive.append(kind, key, body, 0)?;
            emit(row)
        };
        if let Some((mut input, mut old)) = prior.take() {
            while let Some(row) = line(&mut input)? {
                old.accept(&row)?;
                accept(&row)?;
            }
            old.finish()?;
        }
        let mut delta_hash = Sha256::default();
        let mut count = 0u64;
        let mut consumed = 0u64;
        while let Some(row) = line(&mut additions)? {
            delta_hash.update(row.as_bytes());
            consumed = consumed
                .checked_add(row.len() as u64)
                .ok_or("memory delta size")?;
            accept(&row)?;
            count += 1;
        }
        if count == 0 || consumed != delta_bytes || Digest(delta_hash.finish()) != delta_expected {
            return Err("memory delta empty or pin mismatch".into());
        }
        file.sync_all()?;
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        File::open(dir)?.sync_all()?;
        Ok(Digest(hash.finish()))
    })();
    match result {
        Ok(digest) => {
            println!("{}", digest.to_hex());
            Ok(())
        }
        Err(e) => {
            drop(file);
            // The output was created exclusively by this invocation.
            fs::remove_file(path)?;
            Err(e)
        }
    }
}

#[cfg(not(unix))]
pub(crate) fn build(_args: &[OsString]) -> Result<()> {
    Err("memory snapshot private-file checks require a Unix host".into())
}
