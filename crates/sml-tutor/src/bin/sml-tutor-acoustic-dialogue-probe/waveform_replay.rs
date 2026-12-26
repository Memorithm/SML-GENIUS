//! Pinned, offline, causal waveform journal. The controller receives separate
//! explicit host speech/activity/address/release/output fields. No audio
//! capture, speech recognition, answer generation, or actuation.
use super::{pinned, Result};
use sml_core::tutor::{
    acoustic_head::AcousticCheckpoint,
    acoustic_turn::{
        Action, Activity, Address, Features, Observation, Output, TurnController, TurnReason,
    },
    acoustic_waveform::{CausalProsody, WaveError, PROSODY_FEATURES},
    hash::Digest,
};
use std::path::Path;
use std::time::Instant;

const MAX_JOURNAL: u64 = 16 << 20;
const MAX_CHECKPOINT: u64 = 1 << 20;
// Explicit local replay work bounds, not model hyperparameters.
const MAX_OBSERVATIONS: usize = 4096;
const MAX_CHUNKS: usize = 100_000;

#[derive(Debug, Default, PartialEq, Eq)]
struct Counts {
    turns: usize,
    chunks: usize,
    samples: u64,
    observations: usize,
    snapshots: usize,
    refused_snapshots: usize,
    cue_answers: usize,
    fixed_answers: usize,
    holds: usize,
    listens: usize,
    yields: usize,
}

#[derive(Default)]
struct Replay {
    counts: Counts,
    push_ns: Vec<u128>,
    speech_feature_decision_ns: Vec<u128>,
}

fn take<const N: usize>(raw: &mut &[u8]) -> Result<[u8; N]> {
    let (a, rest) = raw
        .split_at_checked(N)
        .ok_or("truncated waveform journal")?;
    *raw = rest;
    Ok(a.try_into().expect("fixed byte count"))
}

fn sample_end(origin: u64, total: u64, rate: usize) -> Result<u64> {
    Ok(origin
        .checked_add(
            total
                .checked_mul(1000)
                .ok_or("sample clock")?
                .div_ceil(rate as u64),
        )
        .ok_or("sample clock")?)
}

fn step(raw: &[u8], checkpoint: AcousticCheckpoint) -> Result<Replay> {
    let mut raw = raw
        .strip_prefix(b"SMLWAV01")
        .ok_or("waveform journal magic")?;
    let rate = u32::from_le_bytes(take(&mut raw)?) as usize;
    let mut wave = CausalProsody::new(rate)?;
    let mut controller = TurnController::new(checkpoint)?;
    let mut report = Replay::default();
    let mut turn: Option<(u64, u64)> = None;
    let mut total_samples = 0u64;
    let mut last_now = None;
    let mut frozen: Option<(u64, [f32; PROSODY_FEATURES])> = None;
    while !raw.is_empty() {
        match take::<1>(&mut raw)?[0] {
            b'T' => {
                let id = u64::from_le_bytes(take(&mut raw)?);
                let origin = u64::from_le_bytes(take(&mut raw)?);
                if report.counts.turns >= MAX_OBSERVATIONS
                    || turn.is_some_and(|(old, _)| id <= old)
                    || last_now.is_some_and(|now| origin < now)
                {
                    return Err("nonmonotonic waveform turn or turn bound".into());
                }
                if let Some((_, previous_origin)) = turn {
                    if origin < sample_end(previous_origin, total_samples, rate)? {
                        return Err("overlapping waveform turn".into());
                    }
                }
                turn = Some((id, origin));
                wave = CausalProsody::new(rate)?;
                total_samples = 0;
                frozen = None;
                report.counts.turns += 1;
            }
            b'C' => {
                turn.ok_or("waveform chunk before turn")?;
                let n = u32::from_le_bytes(take(&mut raw)?) as usize;
                if n == 0 || n > rate * 3 / 2 || report.counts.chunks >= MAX_CHUNKS {
                    return Err("waveform chunk bound".into());
                }
                let (payload, rest) = raw.split_at_checked(4 * n).ok_or("truncated samples")?;
                raw = rest;
                let start = Instant::now();
                let samples: Vec<_> = payload
                    .chunks_exact(4)
                    .map(|p| f32::from_le_bytes(p.try_into().expect("fixed sample")))
                    .collect();
                wave.push(&samples)?;
                report.push_ns.push(start.elapsed().as_nanos());
                total_samples = total_samples.checked_add(n as u64).ok_or("sample clock")?;
                report.counts.samples = report
                    .counts
                    .samples
                    .checked_add(n as u64)
                    .ok_or("sample count")?;
                report.counts.chunks += 1;
            }
            b'O' => {
                let (id, origin) = turn.ok_or("waveform observation before turn")?;
                if report.counts.observations >= MAX_OBSERVATIONS {
                    return Err("waveform observation bound".into());
                }
                let now = u64::from_le_bytes(take(&mut raw)?);
                // Ceil the sample clock: a partial millisecond is not
                // available at its earlier rounded-down endpoint.
                let end = sample_end(origin, total_samples, rate)?;
                if now < end || last_now.is_some_and(|last| now <= last) {
                    return Err("future waveform or stale observation".into());
                }
                last_now = Some(now);
                let incoming = match take::<1>(&mut raw)?[0] {
                    0 => Activity::Unknown,
                    1 => Activity::Speech,
                    2 => Activity::Quiet,
                    _ => return Err("activity".into()),
                };
                let address = match take::<1>(&mut raw)?[0] {
                    0 => Address::Unknown,
                    1 => Address::ToModel,
                    2 => Address::Elsewhere,
                    _ => return Err("address".into()),
                };
                let confirmed_release = match take::<1>(&mut raw)?[0] {
                    0 => false,
                    1 => true,
                    _ => return Err("release".into()),
                };
                let output = match take::<1>(&mut raw)?[0] {
                    0 => Output::Idle,
                    1 => Output::Speaking,
                    _ => return Err("output".into()),
                };
                let start = Instant::now();
                if incoming == Activity::Speech {
                    // Freeze actual last speaking endpoint. Future quiet
                    // chunks must never modify the cue for the ended turn.
                    frozen = match wave.snapshot() {
                        Ok(f) => {
                            report.counts.snapshots += 1;
                            Some((end, f))
                        }
                        Err(
                            WaveError::Incomplete
                            | WaveError::Silent
                            | WaveError::ActiveSpeech
                            | WaveError::PitchCoverage,
                        ) => {
                            report.counts.refused_snapshots += 1;
                            None
                        }
                        Err(e) => return Err(e.into()),
                    };
                } else if incoming == Activity::Unknown {
                    frozen = None;
                }
                let d = controller.decide(Observation {
                    now_ms: now,
                    turn: id,
                    incoming,
                    address,
                    confirmed_release,
                    output,
                    features: frozen
                        .as_ref()
                        .map(|(end, past)| Features { end_ms: *end, past }),
                });
                if incoming == Activity::Speech {
                    report
                        .speech_feature_decision_ns
                        .push(start.elapsed().as_nanos());
                }
                report.counts.observations += 1;
                match d.action {
                    Action::Answer => match d.reason {
                        TurnReason::CueSupported => report.counts.cue_answers += 1,
                        TurnReason::FixedConfirmedPause => report.counts.fixed_answers += 1,
                        _ => return Err("unexpected answer reason".into()),
                    },
                    Action::Hold => report.counts.holds += 1,
                    Action::Listen => report.counts.listens += 1,
                    Action::Yield => report.counts.yields += 1,
                }
            }
            _ => return Err("waveform journal record".into()),
        }
    }
    if report.counts.observations == 0 {
        return Err("empty waveform observations".into());
    }
    Ok(report)
}

fn percentiles(mut ns: Vec<u128>) -> String {
    if ns.is_empty() {
        return "null".into();
    }
    ns.sort_unstable();
    format!(
        "[{},{}]",
        ns[(ns.len() * 50).div_ceil(100) - 1],
        ns[(ns.len() * 95).div_ceil(100) - 1]
    )
}

pub(super) fn run(input: &Path, pin: &str, cp: &Path, cp_pin: &str) -> Result<()> {
    let bytes = pinned(cp, cp_pin, MAX_CHECKPOINT)?;
    let checkpoint = AcousticCheckpoint::decode(&bytes)?;
    let raw = pinned(input, pin, MAX_JOURNAL)?;
    let report = step(&raw, checkpoint)?;
    let c = report.counts;
    println!("{{\"schema\":\"sml-native-causal-waveform-replay/v1\",\"journal_sha256\":\"{}\",\"checkpoint_sha256\":\"{}\",\"turns\":{},\"chunks\":{},\"samples\":{},\"observations\":{},\"snapshots\":{},\"refused_snapshots\":{},\"proposed_cue_answers\":{},\"proposed_fixed_answers\":{},\"holds\":{},\"listens\":{},\"yields\":{},\"chunk_ingest_ns_p50_p95\":{},\"speech_feature_decision_ns_p50_p95\":{},\"eot_qualified\":false,\"address_qualified\":false,\"audio_capture\":false,\"response_activation\":false}}",
        pin,Digest::of(&bytes).to_hex(),c.turns,c.chunks,c.samples,c.observations,c.snapshots,c.refused_snapshots,c.cue_answers,c.fixed_answers,c.holds,c.listens,c.yields,percentiles(report.push_ns),percentiles(report.speech_feature_decision_ns));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sml_core::tutor::acoustic_head::{AcousticExample, AcousticHead, CueKind, FeatureProfile};
    fn cp() -> AcousticCheckpoint {
        let ex = [
            AcousticExample {
                samples: vec![0.; 28],
                label: false,
            },
            AcousticExample {
                samples: vec![1.; 28],
                label: true,
            },
        ];
        let h = AcousticHead::train(&ex, 1, false).unwrap();
        // Negative threshold ensures positive cue under this artificial
        // controller fixture; never a calibrated live endpoint claim.
        AcousticCheckpoint::new(
            CueKind::ObservedSpeakerTransfer,
            FeatureProfile::Prosody,
            0,
            h,
        )
        .unwrap()
    }
    fn header() -> Vec<u8> {
        let mut v = b"SMLWAV01".to_vec();
        v.extend_from_slice(&16_000u32.to_le_bytes());
        turn(&mut v, 1, 0);
        v
    }
    fn turn(v: &mut Vec<u8>, id: u64, origin: u64) {
        v.push(b'T');
        v.extend_from_slice(&id.to_le_bytes());
        v.extend_from_slice(&origin.to_le_bytes());
    }
    fn chunk(v: &mut Vec<u8>, samples: &[f32]) {
        v.push(b'C');
        v.extend_from_slice(&(samples.len() as u32).to_le_bytes());
        for s in samples {
            v.extend_from_slice(&s.to_le_bytes());
        }
    }
    fn obs(v: &mut Vec<u8>, now: u64, incoming: u8, address: u8, release: u8, output: u8) {
        v.push(b'O');
        v.extend_from_slice(&now.to_le_bytes());
        v.extend_from_slice(&[incoming, address, release, output]);
    }
    fn signal() -> Vec<f32> {
        (0..24_000)
            .map(|i| (i as f32 * std::f32::consts::TAU * 150.0 / 16_000.0).sin())
            .collect()
    }
    fn journal(chunk_len: usize, address: u8, release: u8) -> Vec<u8> {
        let mut v = header();
        for c in signal().chunks(chunk_len) {
            chunk(&mut v, c);
        }
        obs(&mut v, 1500, 1, address, release, 0);
        // No real release or addressee inferred from wave. Feed controlled
        // independent host context and quiet observations.
        for n in 1..=12 {
            obs(&mut v, 1500 + n * 100, 2, address, release, 0);
        }
        v
    }
    #[test]
    fn waveform_replay_preserves_controller_and_chunk_parity() {
        let a = step(&journal(24_000, 1, 1), cp()).unwrap();
        let b = step(&journal(317, 1, 1), cp()).unwrap();
        assert_eq!(a.counts.snapshots, 1);
        assert_eq!(a.counts.cue_answers, 1);
        assert_eq!(a.counts.fixed_answers, 0);
        assert_eq!(a.counts.cue_answers, b.counts.cue_answers);
        assert_eq!(a.counts.fixed_answers, b.counts.fixed_answers);
        assert_eq!(a.counts.holds, b.counts.holds);
        let mut future = header();
        chunk(&mut future, &signal());
        obs(&mut future, 1500, 1, 1, 1, 0);
        for n in 1..=12 {
            chunk(&mut future, &vec![0.0; 1600]);
            obs(&mut future, 1500 + n * 100, 2, 1, 1, 0);
        }
        let quiet = step(&future, cp()).unwrap().counts;
        assert_eq!(quiet.snapshots, 1);
        assert_eq!(quiet.cue_answers, a.counts.cue_answers);
        assert_eq!(quiet.fixed_answers, a.counts.fixed_answers);
        for (address, release) in [(0, 1), (2, 1), (1, 0)] {
            let c = step(&journal(317, address, release), cp()).unwrap().counts;
            assert_eq!(c.cue_answers + c.fixed_answers, 0);
        }
    }
    #[test]
    fn waveform_rejects_future_truncation_nonfinite_and_turn_bleed() {
        let mut future = header();
        chunk(&mut future, &signal());
        obs(&mut future, 1499, 1, 1, 1, 0);
        assert!(step(&future, cp()).is_err());
        let mut invalid = header();
        chunk(&mut invalid, &[f32::NAN]);
        obs(&mut invalid, 1, 1, 1, 1, 0);
        assert!(step(&invalid, cp()).is_err());
        let mut truncated = journal(317, 1, 1);
        truncated.pop();
        assert!(step(&truncated, cp()).is_err());
        let mut v = header();
        chunk(&mut v, &signal());
        obs(&mut v, 1500, 1, 1, 1, 0);
        turn(&mut v, 2, 1600);
        obs(&mut v, 1600, 1, 1, 1, 0);
        assert_eq!(step(&v, cp()).unwrap().counts.refused_snapshots, 1);
    }
}
