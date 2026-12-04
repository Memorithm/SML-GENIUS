//! Read-only inference over a sealed MOR-ANF checkpoint: score a text or
//! generate bytes. This is the first runnable inference path for the
//! recurrent MOR-ANF pilots (scalar, RTRL-3 and RTLR-V2 snapshots).
//!
//! ```text
//! sml-mor-infer [OPTIONS] SOURCE score FILE
//! sml-mor-infer [OPTIONS] SOURCE generate PROMPT MAX_BYTES [SEED TEMPERATURE]
//!
//! SOURCE:  --dir SNAPSHOT_DIR            a sealed snapshot (pilot output dir)
//!          --store STORE --work NEW_DIR  the published generation of a
//!                                        generation store, checked out first
//! OPTIONS: --pages N (48829) --cache N (32) --lr X (0.20): the SparseConfig
//!          the snapshot was trained with (dimensions are verified on open)
//! ```
//!
//! The snapshot kind is detected from its sealed files and reopened with the
//! matching fail-closed opener. Nothing is learned: parameters and counters
//! are checked unchanged after the run, and no page is ever marked dirty.
//! Temperature 0 (the default) is greedy decoding; otherwise sampling uses a
//! seeded SplitMix64 and `p^(1/T)`. A research tool: no quality claim, the
//! models are small pilots trained on exploratory slices.
use sml_core::{
    generation_store::{GenerationPolicy, GenerationStore},
    rtrl3_elastic::RTRL3_MANIFEST_FILE,
    sparse_gradient_atlas::SparseConfig,
    sparse_mor_anf_recurrent::{InferenceRecurrence, MorAnfRecurrent},
    toy_tasks::SplitMix64,
};
use std::{
    env,
    error::Error,
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::Instant,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const USAGE: &str = "usage: sml-mor-infer [--pages N] [--cache N] [--lr X] (--dir SNAPSHOT | --store STORE --work NEW_DIR) (score FILE | generate PROMPT MAX_BYTES [SEED TEMPERATURE])";
const MAX_GENERATE: usize = 1 << 20;

#[derive(Debug, PartialEq)]
enum Command {
    Score(PathBuf),
    Generate {
        prompt: Vec<u8>,
        max: usize,
        seed: u64,
        temperature: f64,
    },
}

#[derive(Debug, PartialEq)]
struct Options {
    config: SparseConfig,
    dir: Option<PathBuf>,
    store: Option<(PathBuf, PathBuf)>,
    command: Command,
}

fn parse(args: &[String]) -> Result<Options> {
    let mut config = SparseConfig {
        pages: 48_829,
        max_cached_pages: 32,
        learning_rate: 0.20,
    };
    let (mut dir, mut store, mut work) = (None, None, None);
    let mut i = 0;
    while i < args.len() && args[i].starts_with("--") {
        let value = args.get(i + 1).ok_or(USAGE)?;
        match args[i].as_str() {
            "--pages" => config.pages = value.parse()?,
            "--cache" => config.max_cached_pages = value.parse()?,
            "--lr" => config.learning_rate = value.parse()?,
            "--dir" => dir = Some(PathBuf::from(value)),
            "--store" => store = Some(PathBuf::from(value)),
            "--work" => work = Some(PathBuf::from(value)),
            _ => return Err(USAGE.into()),
        }
        i += 2;
    }
    let store = match (dir.is_some(), store, work) {
        (true, None, None) => None,
        (false, Some(s), Some(w)) => Some((s, w)),
        _ => return Err(USAGE.into()),
    };
    let rest = &args[i..];
    let command = match rest.first().map(String::as_str) {
        Some("score") if rest.len() == 2 => Command::Score(PathBuf::from(&rest[1])),
        Some("generate") if rest.len() == 3 || rest.len() == 5 => {
            let prompt = rest[1].as_bytes().to_vec();
            let max: usize = rest[2].parse()?;
            if prompt.len() < 2 || max == 0 || max > MAX_GENERATE {
                return Err("prompt needs >= 2 bytes and 1 <= MAX_BYTES <= 1048576".into());
            }
            let (seed, temperature) = if rest.len() == 5 {
                (rest[3].parse()?, rest[4].parse::<f64>()?)
            } else {
                (0, 0.0)
            };
            if !temperature.is_finite() || temperature < 0.0 {
                return Err("temperature must be finite and >= 0".into());
            }
            Command::Generate {
                prompt,
                max,
                seed,
                temperature,
            }
        }
        _ => return Err(USAGE.into()),
    };
    Ok(Options {
        config,
        dir,
        store,
        command,
    })
}

/// Reopen with the opener that matches the sealed snapshot kind.
fn open(
    root: &Path,
    config: SparseConfig,
) -> Result<(MorAnfRecurrent, InferenceRecurrence, &'static str)> {
    if root.join("rtlr_v2_full.tsv").exists() {
        let (model, state) = MorAnfRecurrent::reopen_rtlr_v2(root, config)?;
        Ok((model, InferenceRecurrence::Rtlr(state), "rtlr_v2"))
    } else if root.join(RTRL3_MANIFEST_FILE).exists() {
        let (model, state) = MorAnfRecurrent::reopen_rtrl3(root, config)?;
        Ok((model, InferenceRecurrence::Rtrl3(state), "rtrl3"))
    } else {
        Ok((
            MorAnfRecurrent::reopen(root, config)?,
            InferenceRecurrence::Scalar,
            "scalar",
        ))
    }
}

fn pick(dist: &[f64; 256], temperature: f64, rng: &mut SplitMix64) -> u8 {
    if temperature == 0.0 {
        // Greedy; the lowest byte wins ties, so the output is deterministic.
        let mut best = 0usize;
        for (byte, &p) in dist.iter().enumerate() {
            if p > dist[best] {
                best = byte;
            }
        }
        return best as u8;
    }
    let weights: Vec<f64> = dist.iter().map(|p| p.powf(1.0 / temperature)).collect();
    let total: f64 = weights.iter().sum();
    let draw = (rng.next_u64() >> 11) as f64 / (1u64 << 53) as f64 * total;
    let mut acc = 0.0;
    for (byte, w) in weights.iter().enumerate() {
        acc += w;
        if draw < acc {
            return byte as u8;
        }
    }
    255
}

fn escape(bytes: &[u8]) -> String {
    bytes.escape_ascii().to_string()
}

fn run(options: Options, out: &mut impl Write) -> Result<()> {
    let start = Instant::now();
    let root = match &options.store {
        Some((store, work)) => {
            let store = GenerationStore::open(
                store,
                GenerationPolicy {
                    quota_bytes: u64::MAX / 2,
                    keep_generations: 2,
                },
            )?;
            let commitment = store.checkout(work)?;
            writeln!(
                out,
                "SML_MOR_INFER_SOURCE\tstore_generation={}\tmanifest={}",
                commitment.sequence, commitment.manifest_sha256
            )?;
            work.clone()
        }
        None => options.dir.clone().ok_or(USAGE)?,
    };
    let (mut model, recurrence, kind) = open(&root, options.config)?;
    let counters = model.counters();
    let mut session = model.start_session(recurrence);
    match options.command {
        Command::Score(file) => {
            let text = fs::read(file)?;
            if text.len() < 3 {
                return Err("score needs at least three bytes".into());
            }
            model.session_push(&mut session, text[0])?;
            model.session_push(&mut session, text[1])?;
            let mut bits = 0.0f64;
            for &byte in &text[2..] {
                let dist = model.next_byte_distribution(&session)?;
                bits -= dist[usize::from(byte)].log2();
                model.session_push(&mut session, byte)?;
            }
            let predicted = text.len() - 2;
            writeln!(
                out,
                "SML_MOR_INFER_SCORE\tkind={kind}\tpredicted_bytes={predicted}\tbits={bits:.6}\tbits_per_byte={:.6}\twall_ms={}",
                bits / predicted as f64,
                start.elapsed().as_millis()
            )?;
        }
        Command::Generate {
            prompt,
            max,
            seed,
            temperature,
        } => {
            for &byte in &prompt {
                model.session_push(&mut session, byte)?;
            }
            let mut rng = SplitMix64::new(seed);
            let mut generated = Vec::with_capacity(max);
            let mut bits = 0.0f64;
            for _ in 0..max {
                let dist = model.next_byte_distribution(&session)?;
                let byte = pick(&dist, temperature, &mut rng);
                bits -= dist[usize::from(byte)].log2();
                generated.push(byte);
                model.session_push(&mut session, byte)?;
            }
            writeln!(
                out,
                "SML_MOR_INFER_GENERATE\tkind={kind}\ttemperature={temperature}\tseed={seed}\tgenerated_bytes={}\tself_bits_per_byte={:.6}\twall_ms={}",
                generated.len(),
                bits / generated.len() as f64,
                start.elapsed().as_millis()
            )?;
            writeln!(out, "{}", escape(&prompt))?;
            writeln!(out, "{}", escape(&generated))?;
        }
    }
    if model.counters() != counters {
        return Err("inference changed model counters".into());
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let result = parse(&args).and_then(|options| run(options, &mut std::io::stdout().lock()));
    if let Err(error) = result {
        eprintln!("SML_MOR_INFER_FAIL\t{error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        env::temp_dir().join(format!("sml-mor-infer-{tag}-{}-{now}", std::process::id()))
    }

    const SMALL: [&str; 6] = ["--pages", "32", "--cache", "3", "--lr", "0.25"];

    fn args(extra: &[&str]) -> Vec<String> {
        SMALL.iter().chain(extra).map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn parser_requires_one_source_and_a_valid_command() {
        assert!(parse(&args(&["score", "x"])).is_err());
        assert!(parse(&args(&["--dir", "d", "--store", "s", "score", "x"])).is_err());
        assert!(parse(&args(&["--store", "s", "score", "x"])).is_err());
        assert!(parse(&args(&["--dir", "d", "generate", "a", "4"])).is_err());
        assert!(parse(&args(&["--dir", "d", "generate", "ab", "4", "1", "-1"])).is_err());
        let ok = parse(&args(&["--dir", "d", "generate", "ab", "4"])).unwrap();
        assert_eq!(ok.config.pages, 32);
        assert!(matches!(ok.command, Command::Generate { max: 4, .. }));
    }

    #[test]
    fn scores_and_generates_from_a_scalar_snapshot_without_learning() {
        let config = SparseConfig {
            pages: 32,
            max_cached_pages: 3,
            learning_rate: 0.25,
        };
        let root = temp("scalar");
        let mut model = MorAnfRecurrent::create(&root, config).unwrap();
        model
            .train_document(b"abababababababab the cat sat on the mat abababab")
            .unwrap();
        model.checkpoint(&root).unwrap();
        let text = temp("text");
        fs::write(&text, b"abababab the cat").unwrap();
        let dir = root.to_str().unwrap();
        let mut out = Vec::new();
        run(
            parse(&args(&["--dir", dir, "score", text.to_str().unwrap()])).unwrap(),
            &mut out,
        )
        .unwrap();
        let line = String::from_utf8(out).unwrap();
        assert!(line.starts_with("SML_MOR_INFER_SCORE\tkind=scalar\tpredicted_bytes=14"));
        let (reference, _) = MorAnfRecurrent::reopen(&root, config)
            .unwrap()
            .evaluate_document(b"abababab the cat")
            .unwrap();
        assert!(line.contains(&format!("bits={reference:.6}")), "{line}");

        let mut first = Vec::new();
        let mut second = Vec::new();
        for out in [&mut first, &mut second] {
            run(
                parse(&args(&["--dir", dir, "generate", "ab", "12", "7", "0.8"])).unwrap(),
                out,
            )
            .unwrap();
        }
        // Everything but the wall-clock field must be identical.
        let without_wall = |out: &[u8]| {
            String::from_utf8(out.to_vec())
                .unwrap()
                .split('\t')
                .filter(|field| !field.starts_with("wall_ms="))
                .collect::<Vec<_>>()
                .join("\t")
        };
        assert_eq!(
            without_wall(&first),
            without_wall(&second),
            "seeded sampling must be deterministic"
        );
        let text_out = String::from_utf8(first).unwrap();
        assert_eq!(text_out.lines().count(), 3);
        assert!(text_out.contains("generated_bytes=12"));
        fs::remove_dir_all(root).unwrap();
        fs::remove_file(text).unwrap();
    }
}
