//! Research-only observed transfer fitting and causal controller replay.
//! No audio capture, output synthesis, personal data or production activation.
use sml_core::tutor::{acoustic_head::*, acoustic_turn::*, hash::Digest};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::time::Instant;

#[path = "sml-tutor-acoustic-dialogue-probe/waveform_replay.rs"]
mod waveform_replay;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn pinned(path: &Path, pin: &str, cap: u64) -> Result<Vec<u8>> {
    let p = Digest::from_hex(pin).ok_or("pin")?;
    if p == Digest::ZERO
        || p.to_hex() != pin
        || !path.is_absolute()
        || path.canonicalize().ok().as_deref() != Some(path)
    {
        return Err("path or pin".into());
    }
    let f = std::fs::File::open(path)?;
    if !f.metadata()?.is_file() || f.metadata()?.len() > cap {
        return Err("file bound".into());
    }
    let mut b = Vec::new();
    f.take(cap + 1).read_to_end(&mut b)?;
    if b.is_empty() || b.len() as u64 > cap || Digest::of(&b) != p {
        return Err("file pin mismatch".into());
    }
    Ok(b)
}
fn rows(raw: &[u8]) -> Result<[Vec<AcousticExample>; 3]> {
    let mut out: [Vec<AcousticExample>; 3] = std::array::from_fn(|_| Vec::new());
    for line in BufReader::new(raw).lines() {
        let l = line?;
        if l.len() > 8192 {
            return Err("row bound".into());
        }
        let v = l.split('\t').collect::<Vec<_>>();
        let [sp, y, "-", f] = v.as_slice() else {
            return Err("row framing".into());
        };
        let idx = match *sp {
            "train" => 0,
            "validation" => 1,
            "test" => 2,
            _ => return Err("split".into()),
        };
        let label = match *y {
            "0" => false,
            "1" => true,
            _ => return Err("label".into()),
        };
        let feat = f
            .split(',')
            .map(str::parse::<f32>)
            .collect::<std::result::Result<Vec<_>, _>>()?;
        if feat.len() != 34 || feat.iter().any(|x| !x.is_finite()) || out[idx].len() >= 200_000 {
            return Err("feature bound".into());
        }
        out[idx].push(AcousticExample {
            samples: feat[..28].to_vec(),
            label,
        });
    }
    if out
        .iter()
        .any(|v| !v.iter().any(|e| e.label) || !v.iter().any(|e| !e.label))
    {
        return Err("classes".into());
    }
    Ok(out)
}
fn auc(xs: &[AcousticExample], s: &[i64]) -> f64 {
    let mut paired = xs
        .iter()
        .zip(s)
        .map(|(x, y)| (*y, x.label))
        .collect::<Vec<_>>();
    paired.sort_unstable();
    let (mut i, mut p, mut n, mut twice) = (0, 0u64, 0u64, 0u128);
    while i < paired.len() {
        let mut j = i + 1;
        while j < paired.len() && paired[j].0 == paired[i].0 {
            j += 1;
        }
        let pp = paired[i..j].iter().filter(|x| x.1).count() as u64;
        let nn = (j - i) as u64 - pp;
        twice += 2 * u128::from(pp) * u128::from(n) + u128::from(pp) * u128::from(nn);
        p += pp;
        n += nn;
        i = j;
    }
    twice as f64 / (2. * p as f64 * n as f64)
}
fn report(x: &[AcousticExample], s: &[i64], t: i64) -> String {
    let mut c = [0usize; 4];
    for (r, v) in x.iter().zip(s) {
        c[usize::from(r.label) * 2 + usize::from(*v > t)] += 1;
    }
    format!(
        "{{\"n\":{},\"auc\":{:.8},\"tn\":{},\"fp\":{},\"fn\":{},\"tp\":{}}}",
        x.len(),
        auc(x, s),
        c[0],
        c[1],
        c[2],
        c[3]
    )
}
fn score(h: &AcousticHead, x: &[AcousticExample]) -> Result<Vec<i64>> {
    Ok(x.iter()
        .map(|r| h.score(&r.samples))
        .collect::<std::result::Result<_, _>>()?)
}
fn fit(input: &Path, pin: &str, out: &Path) -> Result<()> {
    let x = rows(&pinned(input, pin, 16 << 20)?)?;
    let start = Instant::now();
    let h = AcousticHead::train(&x[0], 16, false)?;
    let dev = score(&h, &x[1])?;
    let mut negatives = x[1]
        .iter()
        .zip(&dev)
        .filter_map(|(r, s)| (!r.label).then_some(*s))
        .collect::<Vec<_>>();
    negatives.sort_unstable();
    let t = negatives[(negatives.len() * 95).div_ceil(100) - 1];
    let cp = AcousticCheckpoint::new(
        CueKind::ObservedSpeakerTransfer,
        FeatureProfile::Prosody,
        t,
        h,
    )?;
    let bytes = cp.encode();
    // Freeze candidate before any TEST scores. Output must be a new file.
    let parent = out.parent().ok_or("private output root")?;
    if !out.is_absolute()
        || parent.canonicalize().ok().as_deref() != Some(parent)
        || !parent.is_dir()
    {
        return Err("canonical private output root".into());
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        if parent.metadata()?.permissions().mode() & 0o077 != 0 {
            return Err("private output root".into());
        }
        opts.mode(0o600);
    }
    let mut f = opts.open(out)?;
    f.write_all(&bytes)?;
    f.sync_all()?;
    let cp = AcousticCheckpoint::decode(&bytes)?;
    let s = score(cp.head(), &x[2])?;
    let mut early = [0usize; 2];
    let mut control_fail = 0;
    for r in &x[2] {
        let mut answers = 0;
        let mut c = TurnController::new(cp.clone())?;
        // Real feature vectors, controlled address/release/activity context:
        // not an online speech/endpoint benchmark.
        for i in 0..15 {
            let o = Observation {
                now_ms: i * 100,
                turn: 1,
                incoming: if i == 0 {
                    Activity::Speech
                } else {
                    Activity::Quiet
                },
                address: Address::ToModel,
                confirmed_release: true,
                output: Output::Idle,
                features: Some(Features {
                    end_ms: 100,
                    past: &r.samples,
                }),
            };
            let d = c.decide(o);
            if d.action == Action::Answer {
                answers += 1;
                if i == 4 {
                    early[usize::from(r.label)] += 1;
                } else if i != 10 {
                    control_fail += 1;
                }
            }
        }
        if answers != 1 {
            control_fail += 1;
        }
        for address in [Address::Unknown, Address::Elsewhere] {
            let mut c = TurnController::new(cp.clone())?;
            for i in 0..15 {
                let d = c.decide(Observation {
                    now_ms: i * 100,
                    turn: 1,
                    incoming: if i == 0 {
                        Activity::Speech
                    } else {
                        Activity::Quiet
                    },
                    address,
                    confirmed_release: true,
                    output: Output::Idle,
                    features: Some(Features {
                        end_ms: 100,
                        past: &r.samples,
                    }),
                });
                if d.action == Action::Answer {
                    control_fail += 1;
                }
            }
        }
    }
    if control_fail != 0 {
        return Err("controller replay failure".into());
    }
    println!("{{\"schema\":\"sml-native-observed-transfer-research/v1\",\"input_sha256\":\"{}\",\"checkpoint_sha256\":\"{}\",\"train_n\":{},\"rounds\":16,\"rules\":{},\"dev_threshold\":{},\"dev\":{},\"historical_test\":{},\"controlled_context_early_false\":{},\"controlled_context_early_true\":{},\"controller_failures\":{},\"wall_seconds\":{:.6},\"eot_qualified\":false,\"address_qualified\":false,\"sml_weights_changed\":false}}",pin,Digest::of(&bytes).to_hex(),x[0].len(),cp.head().votes().len(),t,report(&x[1],&dev,t),report(&x[2],&s,t),early[0],early[1],control_fail,start.elapsed().as_secs_f64());
    Ok(())
}
pub fn main() -> Result<()> {
    let a = std::env::args().skip(1).collect::<Vec<_>>();
    match a.as_slice() {
        [mode, input, pin, out] if mode == "--fit-pinned" => fit(Path::new(input), pin, Path::new(out)),
        [mode, input, pin, cp, cp_pin] if mode == "--waveform-pinned" => {
            waveform_replay::run(Path::new(input), pin, Path::new(cp), cp_pin)
        }
        _ => Err("usage: --fit-pinned INPUT SHA NEW_PRIVATE_CHECKPOINT | --waveform-pinned INPUT SHA CHECKPOINT SHA".into()),
    }
}
