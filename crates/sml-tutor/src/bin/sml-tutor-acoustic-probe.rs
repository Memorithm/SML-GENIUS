//! Isolated native training and held-out qualification of acoustic cue heads.
//! Research runner: no SML image writes, no speaker ids, no raw audio.
use sml_core::tutor::acoustic_head::*;
use sml_core::tutor::hash::Digest;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::io::{Read, Write};
use std::path::Path;
use std::time::Instant;

#[derive(Clone)]
struct Row {
    example: AcousticExample,
    pair: Option<u32>,
}
fn read(
    path: &Path,
    expected: Digest,
) -> Result<BTreeMap<String, Vec<Row>>, Box<dyn std::error::Error>> {
    let file = std::fs::File::open(path)?;
    let size = file.metadata()?.len();
    if size == 0 || size > 256 * 1024 * 1024 {
        return Err("training input budget".into());
    }
    let mut bytes = Vec::new();
    file.take(256 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != size || Digest::of(&bytes) != expected {
        return Err("training input pin mismatch".into());
    }
    let mut rows = BTreeMap::<String, Vec<Row>>::new();
    let mut pair_split = BTreeMap::<u32, (String, [bool; 2])>::new();
    let mut row_count = 0usize;
    for line in BufReader::new(bytes.as_slice()).lines() {
        let l = line?;
        row_count += 1;
        if row_count > 1_000_000 {
            return Err("row count budget".into());
        }
        if l.len() > 8192 {
            return Err("row budget".into());
        }
        let v = l.split('\t').collect::<Vec<_>>();
        if v.len() != 4 || !matches!(v[0], "train" | "validation" | "test") {
            return Err("row schema".into());
        }
        let label = match v[1] {
            "0" => false,
            "1" => true,
            _ => return Err("label".into()),
        };
        let pair = if v[2] == "-" {
            None
        } else {
            Some(v[2].parse::<u32>()?)
        };
        if let Some(p) = pair {
            let (split, labels) = pair_split
                .entry(p)
                .or_insert_with(|| (v[0].to_owned(), [false; 2]));
            if split != v[0] || labels[label as usize] {
                return Err("pair partition overlap or duplicate label".into());
            }
            labels[label as usize] = true;
        }
        let samples = v[3]
            .split(',')
            .map(str::parse::<f32>)
            .collect::<Result<Vec<_>, _>>()?;
        if samples.len() != 34 || samples.iter().any(|x| !x.is_finite()) {
            return Err("feature schema".into());
        }
        rows.entry(v[0].to_owned()).or_default().push(Row {
            example: AcousticExample { samples, label },
            pair,
        });
    }
    if pair_split
        .values()
        .any(|(_, labels)| *labels != [true, true])
    {
        return Err("incomplete pair".into());
    }
    for split in ["train", "validation", "test"] {
        let r = rows.get(split).ok_or("missing split")?;
        if r.len() < 2 || !r.iter().any(|r| r.example.label) || !r.iter().any(|r| !r.example.label)
        {
            return Err("classes".into());
        }
    }
    Ok(rows)
}
fn auc(rows: &[Row], scores: &[i64]) -> f64 {
    let mut idx = (0..scores.len()).collect::<Vec<_>>();
    idx.sort_by_key(|&i| scores[i]);
    let mut neg = 0u64;
    let mut pos = 0u64;
    let mut wins_twice = 0u128;
    let mut i = 0;
    while i < idx.len() {
        let mut j = i + 1;
        while j < idx.len() && scores[idx[j]] == scores[idx[i]] {
            j += 1
        }
        let p = idx[i..j].iter().filter(|&&k| rows[k].example.label).count() as u64;
        let n = (j - i) as u64 - p;
        wins_twice += 2 * u128::from(p) * u128::from(neg) + u128::from(p) * u128::from(n);
        neg += n;
        pos += p;
        i = j;
    }
    wins_twice as f64 / (2.0 * pos as f64 * neg as f64)
}
fn threshold(rows: &[Row], scores: &[i64]) -> i64 {
    let mut neg = rows
        .iter()
        .zip(scores)
        .filter(|(r, _)| !r.example.label)
        .map(|(_, &s)| s)
        .collect::<Vec<_>>();
    neg.sort_unstable();
    neg[((neg.len() * 95).div_ceil(100)).saturating_sub(1)]
}
fn score(head: &AcousticHead, rows: &[Row]) -> Result<Vec<i64>, CueError> {
    rows.iter()
        .map(|r| head.score(&r.example.samples[..head.feature_width()]))
        .collect()
}
fn metrics(rows: &[Row], scores: &[i64], t: i64) -> String {
    let mut count = [0usize; 4];
    let mut pairs = BTreeMap::<u32, [Option<i64>; 2]>::new();
    for (r, &s) in rows.iter().zip(scores) {
        let y = r.example.label as usize;
        count[y * 2 + usize::from(s > t)] += 1;
        if let Some(p) = r.pair {
            pairs.entry(p).or_default()[y] = Some(s);
        }
    }
    let mut paired = [0usize; 3];
    for v in pairs.values() {
        if let [Some(a), Some(b)] = v {
            paired[if a < b {
                0
            } else if a > b {
                1
            } else {
                2
            }] += 1;
        }
    }
    format!("{{\"n\":{},\"auc\":{:.8},\"tn\":{},\"fp\":{},\"fn\":{},\"tp\":{},\"paired_wins\":{},\"paired_losses\":{},\"paired_ties\":{}}}",rows.len(),auc(rows,scores),count[0],count[1],count[2],count[3],paired[0],paired[1],paired[2])
}
fn kind(name: &str) -> Result<CueKind, Box<dyn std::error::Error>> {
    Ok(match name {
        "vox-boundary" => CueKind::TranscriptBoundaryProxy,
        "vox-question" => CueKind::TranscriptQuestionProxy,
        "ami-elicitation" => CueKind::AnnotatedElicitation,
        "ami-boundary" => CueKind::AnnotatedActEnd,
        _ => return Err("unknown cue".into()),
    })
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.len() != 4 {
        return Err(
            "usage: sml-tutor-acoustic-probe TASK INPUT.tsv EXPECTED_SHA256 NEW_PRIVATE_OUTPUT_DIR"
                .into(),
        );
    }
    let kind = kind(&args[0])?;
    let expected = Digest::from_hex(&args[2])
        .filter(|p| *p != Digest::ZERO)
        .ok_or("training input pin")?;
    let data = read(Path::new(&args[1]), expected)?;
    let train = &data["train"];
    let dev = &data["validation"];
    let test = &data["test"];
    let dir = Path::new(&args[3]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().mode(0o700).create(dir)?;
    }
    #[cfg(not(unix))]
    {
        return Err("private checkpoint writer requires Unix".into());
    }
    let start = Instant::now();
    let mut outputs = Vec::new();
    let mut overall_best: Option<(f64, FeatureProfile)> = None;
    for profile in [
        FeatureProfile::Energy,
        FeatureProfile::Prosody,
        FeatureProfile::ProsodyGeometry,
    ] {
        let width = profile.width();
        let inputs = train
            .iter()
            .map(|r| AcousticExample {
                samples: r.example.samples[..width].to_vec(),
                label: r.example.label,
            })
            .collect::<Vec<_>>();
        let mut best: Option<(f64, usize, bool, AcousticHead, Vec<i64>)> = None;
        let mut candidate_count = 0;
        let fit_start = Instant::now();
        for relations in [false, true] {
            for rounds in [8, 16, 32, 64] {
                match AcousticHead::train(&inputs, rounds, relations) {
                    Ok(head) => {
                        let ds = score(&head, dev)?;
                        let ac = auc(dev, &ds);
                        candidate_count += 1;
                        if best.as_ref().is_none_or(|b| {
                            ac > b.0 + 1e-12
                                || ((ac - b.0).abs() <= 1e-12
                                    && head.votes().len() < b.3.votes().len())
                        }) {
                            best = Some((ac, rounds, relations, head, ds));
                        }
                    }
                    Err(CueError::Unlearnable) => {}
                    Err(e) => return Err(e.into()),
                }
            }
        }
        let (dev_auc, rounds, relations, head, ds) = best.ok_or("no learnable candidate")?;
        let fit_seconds = fit_start.elapsed().as_secs_f64();
        let t = threshold(dev, &ds);
        let ck = AcousticCheckpoint::new(kind, profile, t, head)?;
        let raw = ck.encode();
        let restored = AcousticCheckpoint::decode(&raw)?;
        let ts = score(restored.head(), test)?;
        assert_eq!(score(ck.head(), test)?, ts);
        let output = dir.join(format!("{}-{}.sma", args[0], width));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut out = options.open(&output)?;
        out.write_all(&raw)?;
        out.sync_all()?;
        let mut times = Vec::new();
        let stride = (test.len() / 256).max(1);
        for x in test.iter().step_by(stride) {
            let a = Instant::now();
            std::hint::black_box(restored.propose(kind, profile, &x.example.samples[..width])?);
            times.push(a.elapsed().as_nanos())
        }
        times.sort_unstable();
        let p50 = times[times.len() / 2];
        let p95 = times[(times.len() * 95).div_ceil(100).saturating_sub(1)];
        let coupled = restored
            .head()
            .votes()
            .iter()
            .filter(|x| matches!(x.rule, CueRule::And(..) | CueRule::Xor(..)))
            .count();
        outputs.push(format!("{{\"width\":{width},\"dev_selected_rounds\":{rounds},\"relations_enabled\":{relations},\"learned_rules\":{},\"learned_relations\":{coupled},\"candidate_count\":{candidate_count},\"checkpoint_bytes\":{},\"dev_threshold\":{t},\"dev\":{},\"test\":{},\"fit_seconds\":{fit_seconds:.6},\"score_p50_ns\":{p50},\"score_p95_ns\":{p95}}}",restored.head().votes().len(),raw.len(),metrics(dev,&ds,t),metrics(test,&ts,t)));
        if overall_best.as_ref().is_none_or(|b| dev_auc > b.0) {
            overall_best = Some((dev_auc, profile));
        }
    }
    let (_, best) = overall_best.ok_or("no model")?;
    std::fs::File::open(dir)?.sync_all()?;
    println!("{{\"schema\":\"sml-native-acoustic-cue/1\",\"task\":\"{}\",\"train_n\":{},\"dev_n\":{},\"test_n\":{},\"dev_selected_width\":{},\"profiles\":[{}],\"wall_seconds\":{:.6},\"sml_weights_changed\":false}}",args[0],train.len(),dev.len(),test.len(),best.width(),outputs.join(","),start.elapsed().as_secs_f64());
    Ok(())
}
