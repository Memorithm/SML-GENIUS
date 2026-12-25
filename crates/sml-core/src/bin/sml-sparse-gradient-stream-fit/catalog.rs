//! Read a single globally sealed catalog of ordinary native TRAIN/DEV manifests.
//! No hidden role reassignment or per-shard split decisions. The catalog is only
//! an input format; it does not certify external rights or evaluation independence.
use super::*;
const CATALOG_HEADER: &str = "SML_NATIVE_MANIFEST_CATALOG_V1";
const SHARD_HEADER: &str = "shard\tsha256";
const MAX_CATALOG_BYTES: u64 = 1024 * 1024;
const MAX_SHARDS: usize = 128;
const MAX_GLOBAL_FILES: usize = 1_000_000;
pub(super) fn looks_like_catalog(path: &Path) -> Result<bool> {
    checked_file(path)?;
    let mut prefix = vec![0; CATALOG_HEADER.len() + 1];
    let mut reader = File::open(path)?;
    let mut n = 0;
    while n < prefix.len() {
        let got = reader.read(&mut prefix[n..])?;
        if got == 0 {
            break;
        }
        n += got;
    }
    prefix.truncate(n);
    Ok(prefix == format!("{CATALOG_HEADER}\n").as_bytes())
}
pub(super) fn load_catalog(
    root: &Path,
    path: &Path,
    expected: Option<&str>,
    minimum_train: u64,
    minimum_dev: u64,
) -> Result<Roster> {
    let stat = checked_file(path)?;
    if stat.len() == 0 || stat.len() > MAX_CATALOG_BYTES {
        return Err("catalog outside bounded size".into());
    }
    let mut content = Vec::new();
    File::open(path)?
        .take(MAX_CATALOG_BYTES + 1)
        .read_to_end(&mut content)?;
    if content.len() as u64 != stat.len() || content.len() as u64 > MAX_CATALOG_BYTES {
        return Err("catalog changed or outside bounded size".into());
    }
    let manifest_sha = hex(&sha256(&content));
    if expected.is_some_and(|pin| pin != manifest_sha) {
        return Err("catalog pin differs from expected seal".into());
    }
    let text = std::str::from_utf8(&content)?;
    if !text.ends_with('\n') || text.contains('\r') {
        return Err("noncanonical catalog framing".into());
    }
    let mut lines = text.lines();
    if lines.next() != Some(CATALOG_HEADER) || lines.next() != Some(SHARD_HEADER) {
        return Err("invalid catalog header".into());
    }
    let canonical_path = fs::canonicalize(path)?;
    let parent = canonical_path.parent().ok_or("catalog parent")?;
    let mut prior = "";
    let mut manifests = HashSet::new();
    let mut paths = HashSet::new();
    let mut hashes = HashSet::new();
    let (mut train, mut dev) = (Vec::new(), Vec::new());
    let (mut train_bytes, mut dev_bytes) = (0u64, 0u64);
    for line in lines {
        let fields: Vec<_> = line.split('\t').collect();
        if fields.len() != 2 || fields[0] <= prior || manifests.len() >= MAX_SHARDS {
            return Err("invalid, unsorted or oversized catalog roster".into());
        }
        let pin = parse_hex(fields[1]).ok_or("invalid shard SHA256")?;
        if hex(&pin) != fields[1] || pin == [0; 32] {
            return Err("noncanonical or zero shard pin".into());
        }
        let rel = fields[0];
        let joined = parent.join(rel);
        let shard = checked_path(parent, rel)?;
        if shard != joined || shard == canonical_path || !manifests.insert(shard.clone()) {
            return Err("catalog shard alias, self-link or duplicate".into());
        }
        // Never allow nested catalogs. Each member is an ordinary native TSV.
        let roster = load_roster_single(root, &shard, 0, 0)?;
        if roster.manifest_sha != fields[1] || roster.entries.is_empty() {
            return Err("catalog member pin mismatch or empty shard".into());
        }
        train_bytes = train_bytes
            .checked_add(roster.train_bytes)
            .ok_or("global TRAIN byte overflow")?;
        dev_bytes = dev_bytes
            .checked_add(roster.dev_bytes)
            .ok_or("global DEV byte overflow")?;
        if train_bytes > MAX_TRAIN_BYTES || dev_bytes > MAX_DEV_BYTES {
            return Err("global corpus byte budget exceeded".into());
        }
        for e in roster.entries {
            if train.len() + dev.len() >= MAX_GLOBAL_FILES {
                return Err("global document count exceeded".into());
            }
            if !paths.insert(e.path.clone()) || !hashes.insert(e.digest) {
                return Err("duplicate path or content across catalog shards".into());
            }
            match e.role {
                Role::Train => train.push(e),
                Role::Dev => dev.push(e),
            }
        }
        prior = fields[0];
    }
    if manifests.is_empty()
        || train.is_empty()
        || dev.is_empty()
        || train_bytes < minimum_train
        || dev_bytes < minimum_dev
    {
        return Err("catalog TRAIN or DEV lacks preregistered minimum".into());
    }
    let train_files = train.len();
    let dev_files = dev.len();
    train.append(&mut dev);
    Ok(Roster {
        entries: train,
        manifest_sha,
        train_bytes,
        dev_bytes,
        train_files,
        dev_files,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};
    struct Fx {
        p: PathBuf,
        root: PathBuf,
    }
    impl Fx {
        fn new() -> Self {
            let p = env::temp_dir().join(format!(
                "sml-catalog-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let root = p.join("data");
            fs::create_dir_all(&root).unwrap();
            Self { p, root }
        }
        fn row(&self, role: &str, name: &str, seed: u8) -> String {
            let data = vec![seed; 256];
            fs::write(self.root.join(name), &data).unwrap();
            format!(
                "{role}\t{name}\t256\t{}\tOWNED_REVIEWED\n",
                hex(&sha256(&data))
            )
        }
        fn shard(&self, name: &str, rows: &str) -> String {
            let data = format!("{HEADER}\n{rows}");
            fs::write(self.p.join(name), &data).unwrap();
            format!("{name}\t{}\n", hex(&sha256(data.as_bytes())))
        }
        fn catalog(&self, rows: &str) -> (PathBuf, String) {
            let path = self.p.join("catalog.tsv");
            let data = format!("{CATALOG_HEADER}\n{SHARD_HEADER}\n{rows}");
            fs::write(&path, &data).unwrap();
            (path, hex(&sha256(data.as_bytes())))
        }
    }
    impl Drop for Fx {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.p);
        }
    }
    #[test]
    fn catalog_is_globally_ordered_and_bound() {
        let f = Fx::new();
        let a = f.shard(
            "a.tsv",
            &(f.row("TRAIN", "train-a", b'a') + &f.row("DEV", "dev-a", b'b')),
        );
        let b = f.shard(
            "b.tsv",
            &(f.row("TRAIN", "train-b", b'c') + &f.row("DEV", "dev-b", b'd')),
        );
        let (p, pin) = f.catalog(&(a + &b));
        let r = load_catalog(&f.root, &p, Some(&pin), 512, 512).unwrap();
        assert_eq!(
            (r.train_files, r.dev_files, r.train_bytes, r.dev_bytes),
            (2, 2, 512, 512)
        );
        assert_eq!(r.manifest_sha, pin);
        assert_eq!(
            r.entries.iter().map(|d| d.role).collect::<Vec<_>>(),
            [Role::Train, Role::Train, Role::Dev, Role::Dev]
        );
        for e in &r.entries {
            assert_eq!(load_document(e).unwrap().len(), 256);
        }
        assert!(load_catalog(&f.root, &p, Some(&"a".repeat(64)), 512, 512).is_err());
        assert!(load_catalog(&f.root, &p, Some(&pin), 513, 512).is_err());
        assert!(looks_like_catalog(&p).unwrap());
    }
    #[test]
    fn catalog_refuses_cross_shard_duplicates_drift_and_test() {
        let f = Fx::new();
        let a = f.shard("a.tsv", &f.row("TRAIN", "train-a", b'a'));
        let b = f.shard("b.tsv", &f.row("DEV", "dev-b", b'a'));
        let (p, pin) = f.catalog(&(a.clone() + &b));
        assert!(load_catalog(&f.root, &p, Some(&pin), 0, 0).is_err());
        let b = f.shard("b.tsv", &f.row("DEV", "dev-b", b'b'));
        let (p, pin) = f.catalog(&(a.clone() + &b));
        assert!(load_catalog(&f.root, &p, Some(&pin), 0, 0).is_ok());
        fs::write(f.root.join("dev-b"), vec![b'c'; 256]).unwrap();
        let r = load_catalog(&f.root, &p, Some(&pin), 0, 0).unwrap();
        assert!(load_document(r.entries.last().unwrap()).is_err());
        // Relabel DEV source as TEST and re-pin: native shard parser still refuses.
        let b = f.shard("b.tsv", &f.row("TEST", "dev-b", b'b'));
        let (p, pin) = f.catalog(&(a.clone() + &b));
        assert!(load_catalog(&f.root, &p, Some(&pin), 0, 0).is_err());
        let b = f.shard("b.tsv", &f.row("DEV", "dev-b", b'b'));
        let (p, pin) = f.catalog(&(b + &a));
        assert!(load_catalog(&f.root, &p, Some(&pin), 0, 0).is_err());
    }
}
