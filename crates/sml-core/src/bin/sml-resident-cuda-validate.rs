#![forbid(unsafe_code)]

//! One owner-gated qualification of the whole path, not real corpus training.
use sml_core::{
    byte_factorization::ByteFactorization,
    cuda_resident_pipe::CudaPipe,
    cuda_resident_training::{train_resident_cuda_epoch, TrainCudaEpoch},
    rust_train_resident_corpus::ResidentRustTrainCorpus,
    sparse_gradient_atlas::{SparseConfig, SparseCounters, SparseGradientAtlas},
};
use std::io::{BufReader, BufWriter};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Instant;

type Res<T> = Result<T, Box<dyn std::error::Error>>;
const CONFIG: SparseConfig = SparseConfig {
    pages: 1024,
    max_cached_pages: 32,
    learning_rate: 0.15,
};
const ORDER: [usize; 8] = [3, 0, 6, 2, 7, 5, 1, 4];
const WINDOW: usize = 8192;

struct ChildGuard(Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn one_cuda_epoch(
    worker: &Path,
    routing: &SparseGradientAtlas,
    corpus: &ResidentRustTrainCorpus,
    master: &mut [u8],
    bitmap: &mut [u8],
) -> Res<(TrainCudaEpoch, u128)> {
    let start = Instant::now();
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
    pipe.init(CONFIG.pages as u32, master, bitmap)?;
    let epoch = train_resident_cuda_epoch(routing, &mut pipe, corpus, &ORDER, WINDOW)?;
    pipe.export(master, bitmap)?;
    pipe.stop()?;
    drop(pipe);
    if !child.0.wait()?.success() {
        return Err("CUDA worker returned non-zero after stop".into());
    }
    Ok((epoch, start.elapsed().as_nanos()))
}

fn qualification(worker: &Path, root: &Path) -> Res<()> {
    let start = Instant::now();
    let corpus = ResidentRustTrainCorpus::qualification_fixture()?;
    let corpus_ns = start.elapsed().as_nanos();
    let init = root.join("reference");
    let mut cpu =
        SparseGradientAtlas::create_with_factorization(&init, CONFIG, ByteFactorization::MsbTree)?;
    let mut m = vec![0; CONFIG.train_master_bytes() as usize];
    let mut b = vec![0; CONFIG.pages as usize * 128];
    let mut total_gpu_loss = 0.0;
    let mut counters = SparseCounters::default();
    let mut expected_cpu_loss = 0.;
    let mut elapsed = 0;
    for (number, name) in ["cuda-pass-1", "cuda-pass-2"].into_iter().enumerate() {
        let (step, time) = one_cuda_epoch(worker, &cpu, &corpus, &mut m, &mut b)?;
        elapsed += time;
        total_gpu_loss += step.loss_bits;
        counters.supervised_bits += step.counters.decisions;
        counters.parameter_updates += step.counters.updates;
        counters.distinct_updated_parameters += step.counters.first_touches;
        for doc in corpus.tutor_order(&ORDER)? {
            expected_cpu_loss += cpu.train_document_grouped(doc, WINDOW)?.0;
        }
        cpu.checkpoint(&init)?;
        let c = cpu.counters();
        if (
            c.supervised_bits,
            c.parameter_updates,
            c.distinct_updated_parameters,
        ) != (
            counters.supervised_bits,
            counters.parameter_updates,
            counters.distinct_updated_parameters,
        ) || std::fs::read(init.join("master.f32"))? != m
            || std::fs::read(init.join("touched.bit"))? != b
            || (total_gpu_loss - expected_cpu_loss).abs() > 1e-10 * counters.supervised_bits as f64
        {
            return Err("CUDA master, bitmap, counters or loss differ from the CPU oracle".into());
        }
        let checkpoint = root.join(name);
        let atlas = SparseGradientAtlas::create_from_resident_export(
            &checkpoint,
            CONFIG,
            ByteFactorization::MsbTree,
            &m,
            &b,
            counters,
        )?;
        drop(atlas);
        let reopened = SparseGradientAtlas::reopen(&checkpoint, CONFIG)?;
        if reopened.counters() != counters {
            return Err("CUDA checkpoint counters changed on proper reopen".into());
        }
        m = std::fs::read(checkpoint.join("master.f32"))?;
        b = std::fs::read(checkpoint.join("touched.bit"))?;
        println!("SML_CUDA_RESIDENT_TRAIN_PASS pass={} decisions={} updates={} kernel_ns={} worker_wall_ns={} process_including_init_export_ns={}",
            number+1,step.counters.decisions,step.counters.updates,step.counters.kernel_ns,step.counters.worker_wall_ns,time);
    }
    println!("SML_RESIDENT_CUDA_VALIDATION_OK corpus_bytes={} corpus_load_ns={} decisions={} updates={} process_ns={} full_master_and_bitmap_exact=true resumed_in_new_worker=true synthetic_only=true full_training=false",
        corpus.len_bytes(),corpus_ns,counters.supervised_bits,counters.parameter_updates,elapsed);
    Ok(())
}

fn main() -> Res<()> {
    let mut args = std::env::args_os().skip(1);
    let worker = PathBuf::from(args.next().ok_or("expected exact worker path")?);
    if !worker.is_absolute() || args.next().is_some() {
        return Err("expected one absolute worker path".into());
    }
    let root = std::env::temp_dir().join(format!(
        "sml-resident-cuda-validator-{}",
        std::process::id()
    ));
    std::fs::DirBuilder::new().mode(0o700).create(&root)?;
    let result = qualification(&worker, &root);
    std::fs::remove_dir_all(&root)?;
    result
}
