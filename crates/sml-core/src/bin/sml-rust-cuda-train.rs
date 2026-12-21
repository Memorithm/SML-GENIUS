#![forbid(unsafe_code)]

//! Execute one real TRAIN-only epoch with independently pinned inputs.
//! The private RemoteOps supervisor must separately enforce host identity,
//! exclusive leases, memory, admission, and the process deadline.
use sml_core::{
    byte_factorization::ByteFactorization,
    cuda_resident_pipe::CudaPipe,
    cuda_resident_training::{train_resident_cuda_epoch, TrainCudaCounters},
    elastic_ngram_paged_sha::{parse_hex, sha256, Sha256},
    rust_train_manifest::{FrenchTrainPlan, RustTrainPlan},
    sparse_gradient_atlas::{SparseConfig, SparseCounters, SparseGradientAtlas, TOUCH_BYTES},
};
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

type Res<T> = Result<T, Box<dyn std::error::Error>>;
const MANIFEST_LIMIT: u64 = 96 * 1024 * 1024;
const ORDER_LIMIT: u64 = 16 * 1024 * 1024;
const LEDGER_LIMIT: u64 = 1024 * 1024 * 1024;

struct ChildGuard(Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn pin(s: &str) -> Res<[u8; 32]> {
    let digest = parse_hex(s).ok_or("invalid required SHA-256 pin")?;
    if digest == [0; 32] {
        return Err("zero SHA-256 pin".into());
    }
    Ok(digest)
}

fn canonical_absolute(path: &Path) -> Res<()> {
    if !path.is_absolute() || path.canonicalize()? != path {
        return Err("path is not canonical and absolute".into());
    }
    Ok(())
}

fn file(path: &Path) -> Res<File> {
    canonical_absolute(path)?;
    if !fs::symlink_metadata(path)?.is_file() {
        return Err("entry is not a regular file".into());
    }
    Ok(File::open(path)?)
}

fn read_bound(path: &Path, cap: u64) -> Res<Vec<u8>> {
    let f = file(path)?;
    if f.metadata()?.len() > cap {
        return Err("input exceeds reviewed size limit".into());
    }
    let mut result = Vec::new();
    f.take(cap + 1).read_to_end(&mut result)?;
    if result.len() as u64 > cap || result.is_empty() {
        return Err("empty or oversized input".into());
    }
    Ok(result)
}

fn digest_file(path: &Path, cap: u64) -> Res<[u8; 32]> {
    let f = file(path)?;
    if f.metadata()?.len() > cap {
        return Err("digest input exceeds reviewed size limit".into());
    }
    let mut r = f.take(cap + 1);
    let mut h = Sha256::default();
    let mut n = 0u64;
    let mut b = [0; 64 * 1024];
    loop {
        let count = r.read(&mut b)?;
        if count == 0 {
            break;
        }
        n += count as u64;
        if n > cap {
            return Err("digest input grew beyond reviewed size limit".into());
        }
        h.update(&b[..count]);
    }
    if n == 0 {
        return Err("empty digest input".into());
    }
    Ok(h.finish())
}

struct Parent {
    config: SparseConfig,
    factorization: ByteFactorization,
    counters: SparseCounters,
    master: Vec<u8>,
    touched: Vec<u8>,
}

fn read_parent(root: &Path, snapshot_pin: [u8; 32]) -> Res<Parent> {
    canonical_absolute(root)?;
    let raw = read_bound(&root.join("snapshot.tsv"), 4096)?;
    if sha256(&raw) != snapshot_pin || !raw.ends_with(b"\n") || !raw.is_ascii() {
        return Err("parent snapshot pin mismatch".into());
    }
    let fields: Vec<_> = std::str::from_utf8(&raw[..raw.len() - 1])?
        .split('\t')
        .collect();
    let [version, pages, cache, rate, bits, updates, touches, loads, master_pin, touch_pin] =
        fields.as_slice()
    else {
        return Err("wrong sparse gradient checkpoint format".into());
    };
    let factorization = match *version {
        "SML_SPARSE_GRADIENT_V1" => ByteFactorization::IndependentBits,
        "SML_SPARSE_GRADIENT_V2_MSB_TREE" => ByteFactorization::MsbTree,
        _ => return Err("unsupported CUDA parent factorization".into()),
    };
    let config = SparseConfig {
        pages: pages.parse()?,
        max_cached_pages: cache.parse()?,
        learning_rate: f32::from_bits(rate.parse()?),
    }
    .validate()?;
    if config.pages > 48_829 {
        return Err("parent exceeds the CUDA backend page limit".into());
    }
    let counters = SparseCounters {
        supervised_bits: bits.parse()?,
        parameter_updates: updates.parse()?,
        distinct_updated_parameters: touches.parse()?,
        page_loads: loads.parse()?,
        page_evictions: 0,
    };
    let master = read_bound(&root.join("master.f32"), config.train_master_bytes())?;
    let touched_cap = config.pages * TOUCH_BYTES as u64;
    let touched = read_bound(&root.join("touched.bit"), touched_cap)?;
    if master.len() as u64 != config.train_master_bytes()
        || touched.len() as u64 != touched_cap
        || sha256(&master) != pin(master_pin)?
        || sha256(&touched) != pin(touch_pin)?
        || counters.supervised_bits.checked_mul(17) != Some(counters.parameter_updates)
        || counters.distinct_updated_parameters > counters.parameter_updates
        || touched
            .iter()
            .map(|b| u64::from(b.count_ones()))
            .sum::<u64>()
            != counters.distinct_updated_parameters
        || master.chunks_exact(4).any(|p| {
            let w = f32::from_le_bytes(p.try_into().expect("fixed f32 slice"));
            !(-4.0..=4.0).contains(&w)
        })
    {
        return Err("parent weights or accounting differ from the pinned snapshot".into());
    }
    Ok(Parent {
        config,
        factorization,
        counters,
        master,
        touched,
    })
}

fn verify_epoch(actual: &TrainCudaCounters, docs: usize, targets: usize) -> Res<()> {
    let docs = u64::try_from(docs)?;
    let targets = u64::try_from(targets)?;
    if actual.documents != docs
        || actual.next_bytes != targets
        || targets.checked_mul(8) != Some(actual.decisions)
        || targets.checked_mul(136) != Some(actual.updates)
    {
        return Err("GPU epoch counters disagree with admitted document boundaries".into());
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Lane {
    Rust,
    French,
}

impl Lane {
    fn marker(self) -> &'static str {
        match self {
            Self::Rust => "SML_RUST_CUDA_EPOCH",
            Self::French => "SML_FRENCH_CUDA_EPOCH",
        }
    }
}

fn lane_args(args: &[String]) -> Res<(Lane, &[String])> {
    match args.first().map(String::as_str) {
        Some("--french-train") => Ok((Lane::French, &args[1..])),
        Some(s) if s.starts_with("--") => Err("unknown TRAIN lane argument".into()),
        _ => Ok((Lane::Rust, args)),
    }
}

fn run() -> Res<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (lane, args) = lane_args(&args)?;
    let [worker, worker_sha, checkpoint, checkpoint_sha, train, manifest, manifest_sha, ledger, ledger_sha, order, order_sha, byte_cap, output] =
        args
    else {
        return Err("expected WORKER WORKER_SHA PARENT PARENT_SHA TRAIN MANIFEST MANIFEST_SHA LEDGER LEDGER_SHA ORDER ORDER_SHA BYTE_CAP NEW_OUTPUT".into());
    };
    let worker = Path::new(worker);
    let checkpoint = Path::new(checkpoint);
    let output = PathBuf::from(output);
    let root = output.parent().ok_or("missing output parent")?;
    canonical_absolute(root)?;
    if output
        .file_name()
        .and_then(|n| n.to_str())
        .is_none_or(|n| n.is_empty() || n.starts_with('.'))
    {
        return Err("invalid new output name".into());
    }
    // A runtime mount/lease is managed by RemoteOps; this program cannot
    // authorize device access, corpus rights, or training output promotion.
    if fs::symlink_metadata(&output).is_ok() {
        return Err("output must not already exist".into());
    }
    if digest_file(worker, 64 * 1024 * 1024)? != pin(worker_sha)? {
        return Err("CUDA worker pin mismatch".into());
    }
    let attribution = pin(ledger_sha)?;
    if digest_file(Path::new(ledger), LEDGER_LIMIT)? != attribution {
        return Err("corpus attribution pin mismatch".into());
    }
    let manifest_data = read_bound(Path::new(manifest), MANIFEST_LIMIT)?;
    let order_data = read_bound(Path::new(order), ORDER_LIMIT)?;
    let mp = pin(manifest_sha)?;
    let op = pin(order_sha)?;
    let budget: usize = byte_cap.parse()?;
    if budget > 4_000_000_000 || budget.to_string() != *byte_cap {
        return Err("invalid admission RAM ceiling".into());
    }
    let (corpus, docs, targets, position) = match lane {
        Lane::Rust => {
            let plan =
                RustTrainPlan::from_reviewed(&manifest_data, mp, attribution, &order_data, op)?;
            let corpus = plan.load_serious(file(Path::new(train))?, budget)?;
            (
                corpus,
                plan.document_count(),
                plan.byte_targets(),
                plan.order().to_vec(),
            )
        }
        Lane::French => {
            let plan =
                FrenchTrainPlan::from_reviewed(&manifest_data, mp, attribution, &order_data, op)?;
            let corpus = plan.load_serious(file(Path::new(train))?, budget)?;
            (
                corpus,
                plan.document_count(),
                plan.byte_targets(),
                plan.order().to_vec(),
            )
        }
    };
    let mut parent = read_parent(checkpoint, pin(checkpoint_sha)?)?;
    fs::DirBuilder::new().mode(0o700).create(&output)?;
    let routing_path = output.join("routing");
    // Tapes depend only on the pinned config and factorization, not on
    // the routing object's weights. All actual training state starts from Parent.
    let routing = SparseGradientAtlas::create_with_factorization(
        &routing_path,
        parent.config,
        parent.factorization,
    )?;
    let mut child = ChildGuard(
        Command::new(worker)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?,
    );
    let read = BufReader::new(child.0.stdout.take().ok_or("missing worker stdout")?);
    let write = BufWriter::new(child.0.stdin.take().ok_or("missing worker stdin")?);
    let mut pipe = CudaPipe::from_pipes(read, write);
    pipe.init(
        u32::try_from(parent.config.pages)?,
        &parent.master,
        &parent.touched,
    )?;
    eprintln!(
        "{}_STARTED corpus_bytes={} documents={}",
        lane.marker(),
        corpus.len_bytes(),
        docs
    );
    let result = train_resident_cuda_epoch(&routing, &mut pipe, &corpus, &position, 8192)?;
    verify_epoch(&result.counters, docs, targets)?;
    pipe.export(&mut parent.master, &mut parent.touched)?;
    pipe.stop()?;
    drop(pipe);
    if !child.0.wait()?.success() {
        return Err("GPU worker stopped unsuccessfully".into());
    }
    let actual = &result.counters;
    let mut counters = parent.counters;
    counters.supervised_bits = counters
        .supervised_bits
        .checked_add(actual.decisions)
        .ok_or("bit count overflow")?;
    counters.parameter_updates = counters
        .parameter_updates
        .checked_add(actual.updates)
        .ok_or("update count overflow")?;
    counters.distinct_updated_parameters = counters
        .distinct_updated_parameters
        .checked_add(actual.first_touches)
        .ok_or("touch count overflow")?;
    let sealed = output.join("epoch-1");
    drop(SparseGradientAtlas::create_from_resident_export(
        &sealed,
        parent.config,
        parent.factorization,
        &parent.master,
        &parent.touched,
        counters,
    )?);
    let reopened = SparseGradientAtlas::reopen(&sealed, parent.config)?;
    if reopened.counters() != counters || reopened.factorization() != parent.factorization {
        return Err("sealed GPU checkpoint changed on reopen".into());
    }
    drop(routing);
    fs::remove_file(routing_path.join("master.f32"))?;
    fs::remove_file(routing_path.join("touched.bit"))?;
    fs::remove_dir(routing_path)?;
    File::open(&output)?.sync_all()?;
    File::open(root)?.sync_all()?;
    println!("{}_OK corpus_bytes={} documents={} byte_targets={} decisions={} updates={} kernel_ns={} worker_wall_ns={} evaluation_opened=false promoted=false",
        lane.marker(),corpus.len_bytes(),actual.documents,actual.next_bytes,actual.decisions,actual.updates,actual.kernel_ns,actual.worker_wall_ns);
    Ok(())
}
fn main() -> Res<()> {
    run()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn french_lane_is_explicit_and_never_uses_legacy_markers() {
        let legacy = ["/worker".to_owned()];
        assert_eq!(lane_args(&legacy).unwrap(), (Lane::Rust, legacy.as_slice()));
        let french = ["--french-train".to_owned(), "/worker".to_owned()];
        assert_eq!(lane_args(&french).unwrap(), (Lane::French, &french[1..]));
        assert!(lane_args(&["--fr".to_owned()]).is_err());
        assert_eq!(Lane::Rust.marker(), "SML_RUST_CUDA_EPOCH");
        assert_ne!(Lane::Rust.marker(), Lane::French.marker());
    }
    #[test]
    fn rejects_join_targets_and_truncated_receipts() {
        let mut c = TrainCudaCounters {
            documents: 2,
            next_bytes: 2,
            decisions: 16,
            updates: 272,
            ..Default::default()
        };
        verify_epoch(&c, 2, 2).unwrap();
        c.next_bytes = 4;
        c.decisions = 32;
        c.updates = 544;
        assert!(verify_epoch(&c, 2, 2).is_err());
        assert!(verify_epoch(&c, 1, 4).is_err());
        c.updates -= 1;
        assert!(verify_epoch(&c, 2, 4).is_err());
    }
    #[test]
    fn parent_is_unchanged_and_requires_pinned_weights() {
        let path =
            std::env::temp_dir().join(format!("sml-readonly-parent-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        let config = SparseConfig {
            pages: 1,
            max_cached_pages: 1,
            learning_rate: 0.15,
        };
        let mut atlas = SparseGradientAtlas::create_with_factorization(
            &path,
            config,
            ByteFactorization::MsbTree,
        )
        .unwrap();
        atlas.checkpoint(&path).unwrap();
        drop(atlas);
        let raw = fs::read(path.join("snapshot.tsv")).unwrap();
        let model = path.join("master.f32");
        let before = fs::read(&model).unwrap();
        let parent = read_parent(&path, sha256(&raw)).unwrap();
        assert_eq!(parent.master, before);
        assert_eq!(fs::read(&model).unwrap(), before);
        assert!(read_parent(&path, [0; 32]).is_err());
        let mut corrupted = before.clone();
        corrupted[0] = 1;
        fs::write(&model, corrupted).unwrap();
        assert!(read_parent(&path, sha256(&raw)).is_err());
        fs::remove_dir_all(path).unwrap();
    }
}
