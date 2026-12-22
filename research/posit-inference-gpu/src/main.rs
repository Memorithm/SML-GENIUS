//! Separate opt-in physical study of the frozen SML-Genius #1297 POSIT path.
//! No scoring, fallback, model mutation or acceptance of unverified timings.
mod device;
#[cfg(test)]
mod offline;

use device::Device;
use sml_core::{
    posit::nli::{
        progressive::{
            gpu::{self, Observation, Query, QUERY_BYTES, REPLY_BYTES},
            Arm, Bank, Decision,
        },
        Inference,
    },
    tutor::{
        hash::Digest,
        posit_nli::{progressive::STAGES, restore},
    },
};
use std::{
    env,
    error::Error,
    fs::{self, File},
    io::Read,
    time::Instant,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type Pair<'a> = (&'a str, &'a str);
const MAX_BATCH: usize = 32;
const PRIOR: &str = "ebff3676c63669a137f7c933b2013bbd1d9f396e61e34723728cfc77ace63fc7";
const PIN: &str = "6688ab5b5e21c209883cb1b9428c9af77717b9396611b9b4199dd374633ddd62";
const PLAN: &str = "7a13ce7aae8bca62556b967bd5771a62f284e9d522a2bd4f2fb4ca2c15dbbc1d";

fn read(path: &str, cap: usize) -> Result<Vec<u8>> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err("nonregular input".into());
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(cap as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() > cap {
        return Err("input length".into());
    }
    Ok(bytes)
}
// Only a prospective manifest may select inputs. A user-supplied digest
// cannot legitimize a training set or a different examination.
fn inputs(panel: &str, manifest: &str) -> Result<(String, String)> {
    let expected = match manifest {
        "diagnosis.sha256" => {
            "59a80ee224dafd87e8a9c1d2af491896021cc5d518f713b707cb05422eece1f2".to_string()
        }
        "corpora.sha256" => {
            Digest::of(include_bytes!("../../../scripts/posit/corpora.sha256")).to_hex()
        }
        "extra.sha256" => {
            Digest::of(include_bytes!("../../../scripts/posit/extra.sha256")).to_hex()
        }
        _ => return Err("unknown input manifest".into()),
    };
    let source = read(manifest, 1 << 20)?;
    if Digest::of(&source).to_hex() != expected {
        return Err("manifest fingerprint".into());
    }
    let pin = input_pin(panel, std::str::from_utf8(&source)?)?;
    let bytes = read(panel, 128 << 20)?;
    if Digest::of(&bytes).to_hex() != pin {
        return Err("task fingerprint".into());
    }
    Ok((pin.to_string(), String::from_utf8(bytes)?))
}
fn input_pin<'a>(name: &str, manifest: &'a str) -> Result<&'a str> {
    if !name.ends_with(".input") || name.starts_with("train-") {
        return Err("only a pinned examination input is accepted".into());
    }
    manifest
        .lines()
        .filter_map(|line| line.split_once("  "))
        .find_map(|(digest, file)| (file == name).then_some(digest))
        .ok_or_else(|| "unknown panel".into())
}

struct Model {
    native: Inference,
    bank: Bank,
}
impl Model {
    fn open() -> Result<Self> {
        let native = restore(
            &read("trial.bin", 3 << 20)?,
            Digest::from_hex(PRIOR).unwrap(),
        )?;
        let packs = STAGES
            .iter()
            .map(|end| read(&format!("packs/{end}.g25"), 160 << 20))
            .collect::<Result<Vec<_>>>()?;
        let bank = Bank::restore(&packs, Digest::from_hex(PIN).unwrap())?;
        if bank.count() != 25000 || bank.revision().to_hex() != PLAN {
            return Err("generation".into());
        }
        Ok(Self { native, bank })
    }
    fn cpu(&self, batch: &[Pair]) -> Result<Vec<Decision>> {
        batch
            .iter()
            .map(|&(p, h)| {
                Ok(self
                    .native
                    .predict_progressive(p, h, &self.bank, 25000, Arm::Full)?)
            })
            .collect()
    }
    fn gpu(
        &self,
        batch: &[Pair],
        device: &Device,
        serial: u32,
    ) -> Result<Vec<(Query<'_>, Observation)>> {
        let queries = batch
            .iter()
            .enumerate()
            .map(|(slot, &(p, h))| Query::new(&self.native, &self.bank, p, h, serial, slot as u32))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let bytes: Vec<u8> = queries.iter().flat_map(Query::encode).collect();
        let reply = device.submit(&bytes)?;
        if reply.len() != batch.len() * REPLY_BYTES {
            return Err("incomplete dispatch".into());
        }
        queries
            .into_iter()
            .zip(reply.chunks_exact(REPLY_BYTES))
            .map(|(q, r)| {
                let observed = q.readback(r)?;
                Ok((q, observed))
            })
            .collect()
    }
}

fn peak_kib() -> Result<u64> {
    let s = fs::read_to_string("/proc/self/status")?;
    Ok(s.lines()
        .find(|line| line.starts_with("VmHWM:"))
        .and_then(|line| line.split_whitespace().nth(1))
        .ok_or("missing process high water mark")?
        .parse()?)
}
fn timed<T>(call: impl FnOnce() -> Result<T>) -> Result<(T, u128)> {
    let start = Instant::now();
    let output = call()?;
    Ok((output, start.elapsed().as_nanos()))
}

// Only whole cycles of the panel. Every input occurs the same number of
// times even when its length is not a multiple of the requested batch.
fn batches(n: usize, width: usize) -> usize {
    let mut count = 32.max(n.div_ceil(width));
    while !(count * width).is_multiple_of(n) || !count.is_multiple_of(2) {
        count += 1;
    }
    count
}

#[derive(Default)]
struct Times {
    cpu: Vec<u128>,
    gpu: Vec<u128>,
    answers: Vec<u8>,
}
impl Times {
    fn add(
        &mut self,
        model: &Model,
        device: &Device,
        batch: &[Pair],
        expected: &[&Decision],
        serial: u32,
    ) -> Result<()> {
        let cpu = || timed(|| model.cpu(batch));
        let gpu = || timed(|| model.gpu(batch, device, serial));
        let ((rows, tc), (outputs, tg)) = if serial % 2 == 1 {
            (cpu()?, gpu()?)
        } else {
            let g = gpu()?;
            (cpu()?, g)
        };
        if rows.len() != expected.len() || rows.len() != outputs.len() {
            return Err("answer count".into());
        }
        // Neither the reference call nor this independent byte-level oracle
        // is part of the transfer-inclusive device interval.
        for ((reference, (query, answer)), prior) in rows.iter().zip(outputs).zip(expected) {
            if reference.class != prior.class
                || reference.page != prior.page
                || reference.units != prior.units
            {
                return Err("CPU reference changed".into());
            }
            self.answers.push(query.verify(answer, reference)?.class);
        }
        self.cpu.push(tc);
        self.gpu.push(tg);
        Ok(())
    }
    fn report(self, width: usize, n_inputs: usize, baseline: &str) -> Result<String> {
        if self.cpu.len() != self.gpu.len()
            || self.cpu.len() * width != self.answers.len()
            || !self.answers.len().is_multiple_of(n_inputs)
            || self
                .answers
                .chunks_exact(n_inputs)
                .any(|chunk| Digest::of(chunk).to_hex() != baseline)
        {
            return Err("unmatched task trace".into());
        }
        let mut lines = String::new();
        for (arm, mut times) in [("cpu", self.cpu), ("gpu", self.gpu)] {
            times.sort_unstable();
            let n = times.len();
            let sum = times.iter().sum::<u128>();
            if n == 0 || times[0] == 0 {
                return Err("invalid measurement".into());
            }
            let rate = (width * n) as f64 * 1e9 / sum as f64;
            lines.push_str(&format!(
                "mode={arm} batch={width} samples={n} pairs={} total_ns={sum} \
                 p50_batch_ns={} p95_batch_ns={} pairs_s={rate:.3} classes={baseline}\n",
                width * n,
                times[n / 2],
                times[n * 95 / 100]
            ));
        }
        Ok(lines)
    }
}

fn study(panel: &str, manifest: &str) -> Result<String> {
    let (pin, raw) = inputs(panel, manifest)?;
    let tasks = raw
        .lines()
        .map(|line| line.split_once('\t').ok_or("pair"))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let n = tasks.len();
    if !(2..=100_000).contains(&n) {
        return Err("task count".into());
    }
    let (model, model_load_ns) = timed(Model::open)?;
    let (expected, baseline_ns) = timed(|| model.cpu(&tasks))?;
    let baseline = Digest::of(&expected.iter().map(|r| r.class).collect::<Vec<_>>()).to_hex();
    let cpu_peak = peak_kib()?;
    let (device, setup_ns) = timed(|| {
        let (anchors, bank) = gpu::weights(&model.native, &model.bank)?;
        Device::open(&anchors, &bank)
    })?;
    let mut allocated = device.buffer_bytes()?;
    let mut first = Times::default();
    first.add(&model, &device, &tasks[..1], &[&expected[0]], 1)?;
    let mut serial = 1;
    let mut results = String::new();
    for width in [1, MAX_BATCH.min(n)] {
        let mut times = Times::default();
        for batch in 0..batches(n, width) {
            let indexes = (0..width).map(|k| (batch * width + k) % n);
            let input = indexes.clone().map(|i| tasks[i]).collect::<Vec<_>>();
            let reference = indexes.map(|i| &expected[i]).collect::<Vec<_>>();
            serial += 1;
            times.add(&model, &device, &input, &reference, serial)?;
            allocated = allocated.max(device.buffer_bytes()?);
        }
        results.push_str(&times.report(width, n, &baseline)?);
    }
    let peak = peak_kib()?;
    let shader = Digest::of(gpu::WGSL.as_bytes()).to_hex();
    let first_device_pair_ns = first.gpu[0];
    let resident = device.resident;
    let upload = resident - MAX_BATCH * (QUERY_BYTES + 2 * REPLY_BYTES);
    Ok(format!(
        "panel={panel} n={n} input={pin} classes={baseline} bank={PIN} anchors={PRIOR}\n\
         adapter={:?} fallback=false shader={shader}\n\
         model_load_ns={model_load_ns} cpu_preflight_ns={baseline_ns} device_setup_ns={setup_ns} \
         first_device_pair_ns={first_device_pair_ns} upload_bytes={upload} \
         h2d_per_pair={QUERY_BYTES} d2h_per_pair={REPLY_BYTES}\n\
         cpu_preflight_peak_kib={cpu_peak} combined_peak_kib={peak} \
         logical_buffers={resident} sampled_hal_buffers={allocated}\n\
         {results}parity=exact dispatches={serial} promotion=none\n",
        device.info
    ))
}

fn admitted(get: impl Fn(&str) -> Option<String>) -> bool {
    [
        ("GITHUB_REPOSITORY", "Memorithm/RemoteOps"),
        ("GITHUB_REF", "refs/heads/main"),
        ("GITHUB_EVENT_NAME", "workflow_dispatch"),
        ("GITHUB_RUN_ATTEMPT", "1"),
        ("GITHUB_ACTOR", "CHECKUPAUTO"),
        ("RUNNER_NAME", "thor-remoteops-arm64-01"),
        ("RUNNER_OS", "Linux"),
        ("RUNNER_ARCH", "ARM64"),
        ("APPROVAL", "approve-one-posit-gpu-comparison"),
    ]
    .into_iter()
    .all(|(k, v)| get(k).as_deref() == Some(v))
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if let [option, panel, manifest] = args.as_slice() {
        if option == "--check-input" {
            let (digest, raw) = inputs(panel, manifest)?;
            println!(
                "input={digest} rows={} device=not_requested",
                raw.lines().count()
            );
            return Ok(());
        }
    }
    let [panel, manifest] = args.as_slice() else {
        return Err("expected one frozen .input panel and its .sha256 manifest".into());
    };
    if !cfg!(all(
        target_os = "linux",
        target_arch = "aarch64",
        target_endian = "little"
    )) || !admitted(|key| env::var(key).ok())
    {
        return Err("requires separate Thor RemoteOps admission".into());
    }
    print!("{}", study(panel, manifest)?);
    Ok(())
}
