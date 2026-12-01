//! Bounded shared-memory daemon admission. No production service is touched.
use super::{now_ms, read_frozen, HostGate};
use sml_tutor::engine::{RustCompositionInput, RustControlInput, SharedControlRunner};
use sml_tutor::executor::CancellationToken;
use sml_tutor::hash::Digest;
use sml_tutor::host_probe::ResourceBudget;
use sml_tutor::store::KnowledgeStore;
use sml_tutor::supervisor::{
    CycleReport, CycleRunner, Gate, JobId, JobSpec, JobStatus, Mode, Supervisor, SupervisorConfig,
    SupervisorState, Tick,
};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const MARKER: &str = "SML_TUTOR_SHARED_CONTROL_V1\n";
const KIND: &str = "rust-control-shared-v1";

pub(super) fn digest(raw: &str) -> Result<Digest, String> {
    Digest::from_hex(raw)
        .filter(|d| *d != Digest::ZERO)
        .ok_or_else(|| "invalid shared-control digest".into())
}

pub(super) fn frozen_train(path: &Path, expected: Digest) -> Result<String, String> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("invalid TRAIN filename")?;
    let bytes = read_frozen(path.parent().ok_or("invalid TRAIN parent")?, name)?;
    if bytes.is_empty() || bytes.len() > 8192 || Digest::of(&bytes) != expected {
        return Err("shared-control TRAIN digest or size mismatch".into());
    }
    String::from_utf8(bytes).map_err(|_| "shared-control TRAIN is not UTF-8".into())
}

struct Config {
    root: PathBuf,
    input: RustControlInput,
    lock: PathBuf,
    hold_after_commit: bool,
}

impl Config {
    fn parse(args: &[String]) -> Result<Self, String> {
        if !(args.len() == 11 || (args.len() == 12 && args[11] == "--hold-after-commit")) {
            return Err("usage: sml-tutord shared-control ROOT R2TRAIN R3TRAIN R6TRAIN R2PROV R3PROV R6PROV R2SHA R3SHA R6SHA LOCK [--hold-after-commit]".into());
        }
        let root = PathBuf::from(&args[0]);
        let lock = PathBuf::from(&args[10]);
        if !root.is_absolute() || !lock.is_absolute() {
            return Err("shared-control root and resource lock must be absolute".into());
        }
        Ok(Self {
            root,
            lock,
            hold_after_commit: args.len() == 12,
            input: RustControlInput {
                composition: RustCompositionInput {
                    r2_train: frozen_train(Path::new(&args[1]), digest(&args[7])?)?,
                    r3_train: frozen_train(Path::new(&args[2]), digest(&args[8])?)?,
                    r2_provenance: digest(&args[4])?,
                    r3_provenance: digest(&args[5])?,
                },
                r6_train: frozen_train(Path::new(&args[3]), digest(&args[9])?)?,
                r6_provenance: digest(&args[6])?,
            },
        })
    }
}

/// A real external process-kill qualification barrier. Only available in
/// this isolated subcommand; a timeout fails rather than claiming recovery.
struct Runner<'a> {
    inner: SharedControlRunner<'a>,
    hold_after_commit: bool,
}

impl CycleRunner for Runner<'_> {
    fn run(
        &mut self,
        id: JobId,
        spec: &JobSpec,
        mode: Mode,
        cancel: &CancellationToken,
    ) -> Result<CycleReport, String> {
        let report = self.inner.run(id, spec, mode, cancel)?;
        if self.hold_after_commit {
            if !report.detail.starts_with("shared-control induced=1 ") {
                return Err("qualification barrier requires fresh induction".into());
            }
            println!(
                "SML_TUTORD_SHARED_COMMITTED job={} version={} {}",
                id.0.to_hex(),
                report.store_version,
                report.detail
            );
            std::io::stdout().flush().map_err(|e| e.to_string())?;
            std::thread::sleep(Duration::from_secs(60));
            return Err("external interruption barrier timed out".into());
        }
        Ok(report)
    }

    fn verify(&mut self, id: JobId, spec: &JobSpec) -> Result<(), String> {
        self.inner.verify(id, spec)
    }

    fn rollback(&mut self, id: JobId, spec: &JobSpec) -> Result<(), String> {
        self.inner.rollback(id, spec)
    }
}

fn plain_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}

fn plain_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

pub(super) fn validate_root(root: &Path) -> Result<(), String> {
    if !plain_dir(root)
        || root.join("PRODUCTION_ADMITTED").exists()
        || root.join("supervisor.log").exists()
        || !plain_dir(&root.join("shared"))
        || !plain_dir(&root.join("shared/objects"))
        || !plain_dir(&root.join("shared/manifests"))
        || !plain_file(&root.join("shared/HEAD"))
        || !plain_file(&root.join("SHARED_CONTROL_EXPERIMENT"))
        || std::fs::read_to_string(root.join("SHARED_CONTROL_EXPERIMENT"))
            .map_err(|e| e.to_string())?
            != MARKER
    {
        return Err("shared-control requires a dedicated seeded experimental root".into());
    }
    let ledger = root.join("shared-supervisor");
    if std::fs::symlink_metadata(&ledger).is_ok()
        && (!plain_dir(&ledger) || ledger.join("PRODUCTION_ADMITTED").exists())
    {
        return Err("invalid experimental supervisor directory".into());
    }
    Ok(())
}

pub(super) fn execute(args: &[String]) -> Result<(), String> {
    let config = Config::parse(args)?;
    validate_root(&config.root)?;
    let store = KnowledgeStore::open(config.root.join("shared")).map_err(|e| e.to_string())?;
    let mut sup = Supervisor::open(
        &config.root.join("shared-supervisor"),
        Mode::Simulation,
        SupervisorConfig::default(),
        now_ms(),
    )
    .map_err(|e| e.to_string())?;
    if sup.compacted_succeeded() != 0
        || sup.jobs().count() > 1
        || sup.jobs().any(|(_, job)| job.spec.kind != KIND)
        || (config.hold_after_commit && sup.jobs().next().is_some())
    {
        return Err("incompatible shared-control ledger or barrier reuse".into());
    }
    let mut runner = Runner {
        inner: SharedControlRunner::new(&store, config.input),
        hold_after_commit: config.hold_after_commit,
    };
    let mut gate = HostGate {
        budget: ResourceBudget::default(),
        disk: config.root,
        lock_path: Some(config.lock),
        held: None,
    };
    let cancel = CancellationToken::new();
    let started = Instant::now();
    let mut cycles = 0;
    println!(
        "SML_TUTORD_SHARED_START interrupted={} torn_tail={}",
        sup.interrupted_at_open, sup.torn_tail_at_open
    );
    let result = (|| -> Result<(), String> {
        sup.start().map_err(|e| e.to_string())?;
        loop {
            sup.poll_control().map_err(|e| e.to_string())?;
            if !sup.state().dispatches() {
                return Err(format!(
                    "shared-control supervisor state={}",
                    sup.state().name()
                ));
            }
            if started.elapsed() > Duration::from_secs(180) {
                return Err("shared-control deadline exceeded".into());
            }
            if sup
                .jobs()
                .any(|(_, job)| matches!(job.status, JobStatus::Quarantined { .. }))
            {
                return Err("shared-control job quarantined".into());
            }
            if sup.pending() == 0 {
                // Planning and restart verification consume real CPU too.
                if let Err(reasons) = gate.admit() {
                    println!("SML_TUTORD_SHARED_GATED reasons={reasons:?}");
                    std::thread::sleep(Duration::from_secs(1));
                    continue;
                }
                let planned = (|| -> Result<bool, String> {
                    if let Some((id, job)) = sup.jobs().next() {
                        if job.status != JobStatus::Succeeded {
                            return Err("unexpected terminal shared-control job".into());
                        }
                        runner.verify(*id, &job.spec)?;
                        return Ok(false);
                    }
                    Ok(runner.inner.submit_gap(&mut sup)?.is_some())
                })();
                gate.release();
                if !planned? {
                    println!("SML_TUTORD_SHARED_IDLE no_dispatchable_objective=true");
                    return Ok(());
                }
            }
            let tick = sup.tick(&mut runner, &mut gate, &cancel, now_ms());
            gate.release();
            sup.write_health(now_ms()).map_err(|e| e.to_string())?;
            match tick.map_err(|e| e.to_string())? {
                Tick::Succeeded(id) => {
                    cycles += 1;
                    let report = sup
                        .job(&id)
                        .and_then(|j| j.report.as_ref())
                        .ok_or("missing shared-control report")?;
                    println!(
                        "SML_TUTORD_SHARED_CYCLE=PASS job={} new_certified={} reexamined={} version={} {}",
                        id.0.to_hex(), report.new_certified, report.reexamined,
                        report.store_version, report.detail
                    );
                }
                Tick::Failed(_) | Tick::Quarantined(_) => {
                    return Err("shared-control execution failed; inspect health".into());
                }
                Tick::Gated(reasons) => {
                    println!("SML_TUTORD_SHARED_GATED reasons={reasons:?}");
                    std::thread::sleep(Duration::from_secs(1));
                }
                Tick::NothingReady => std::thread::sleep(Duration::from_secs(1)),
                Tick::Idle(_) | Tick::Drained => {
                    return Err("shared-control supervisor stopped".into());
                }
            }
        }
    })();
    sup.write_health(now_ms()).map_err(|e| e.to_string())?;
    if result.is_ok() && sup.state() == SupervisorState::Running {
        println!("SML_TUTORD_SHARED_EXIT=PASS cycles_this_run={cycles}");
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_missing_or_unpinned_inputs_and_unseeded_root() {
        assert!(Config::parse(&[]).is_err());
        assert!(digest(&"0".repeat(64)).is_err());
        let root = std::env::temp_dir().join(format!(
            "sml-tutord-shared-input-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir(&root).unwrap();
        let train = root.join("train");
        std::fs::write(&train, b"example").unwrap();
        assert_eq!(
            frozen_train(&train, Digest::of(b"example")).unwrap(),
            "example"
        );
        assert!(frozen_train(&train, Digest::of(b"different")).is_err());
        assert!(validate_root(&root).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
