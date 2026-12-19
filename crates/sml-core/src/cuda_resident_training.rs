//! TRAIN-only orchestration for the resident CUDA backend. No CPU fallback.
use crate::{
    cuda_resident_pipe::CudaPipe,
    rust_train_resident_corpus::ResidentRustTrainCorpus,
    sparse_gradient_atlas::{pack_resident_gpu_tape, SparseGradientAtlas},
};
use std::io::{self, Read, Write};

#[derive(Debug, Default, Eq, PartialEq)]
pub struct TrainCudaCounters {
    pub documents: u64,
    pub next_bytes: u64,
    pub decisions: u64,
    pub updates: u64,
    pub first_touches: u64,
    pub kernel_ns: u64,
    pub worker_wall_ns: u64,
}
#[derive(Debug, Default, PartialEq)]
pub struct TrainCudaEpoch {
    pub counters: TrainCudaCounters,
    pub loss_bits: f64,
}

fn err(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
fn add(a: &mut u64, b: u64) -> io::Result<()> {
    *a = a
        .checked_add(b)
        .ok_or_else(|| err("CUDA epoch counter overflow"))?;
    Ok(())
}

/// Execute one ordered pass on an already initialized GPU worker, borrowing the
/// admitted Rust TRAIN bytes in RAM. The atlas reference supplies routing only:
/// this routine does not train through the CPU atlas, read DEV/TEST, or publish.
/// The supervisor discards a candidate on any error and seals output separately.
pub fn train_resident_cuda_epoch<R: Read, W: Write>(
    atlas_routing: &SparseGradientAtlas,
    worker: &mut CudaPipe<R, W>,
    corpus: &ResidentRustTrainCorpus,
    tutor_order: &[usize],
    window_bytes: usize,
) -> io::Result<TrainCudaEpoch> {
    if !(1..=8192).contains(&window_bytes) {
        return Err(err("invalid resident training window"));
    }
    let config = atlas_routing.config();
    let mut epoch = TrainCudaEpoch::default();
    for doc in corpus.tutor_order(tutor_order)? {
        let predicted = doc.len().saturating_sub(2);
        add(&mut epoch.counters.documents, 1)?;
        add(&mut epoch.counters.next_bytes, predicted as u64)?;
        for begin in (0..predicted).step_by(window_bytes) {
            let end = (begin + window_bytes).min(predicted);
            let tape = atlas_routing
                .routed_training_tape(doc, begin, end)
                .map_err(|_| err("native CUDA training tape preparation"))?;
            let (events, spans) = pack_resident_gpu_tape(&tape, config.pages)
                .map_err(|_| err("native CUDA resident tape packing"))?;
            let out = worker.apply(config.learning_rate, &events, &spans)?;
            add(&mut epoch.counters.kernel_ns, out.gpu_ns)?;
            add(&mut epoch.counters.worker_wall_ns, out.wall_ns)?;
            // Fold in the exact group-stable tape order, not GPU completion order.
            for loss in out.losses {
                epoch.loss_bits += loss;
            }
            if !epoch.loss_bits.is_finite() {
                return Err(err("nonfinite CUDA epoch loss"));
            }
            for [decisions, updates, touches] in out.counters {
                add(&mut epoch.counters.decisions, u64::from(decisions))?;
                add(&mut epoch.counters.updates, u64::from(updates))?;
                add(&mut epoch.counters.first_touches, u64::from(touches))?;
            }
        }
    }
    if epoch.counters.next_bytes.checked_mul(8) != Some(epoch.counters.decisions)
        || epoch.counters.decisions.checked_mul(17) != Some(epoch.counters.updates)
    {
        return Err(err("CUDA epoch count identity failed"));
    }
    Ok(epoch)
}
