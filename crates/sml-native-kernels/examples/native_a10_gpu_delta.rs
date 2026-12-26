//! Physical A10 sufficient-statistics worker. RemoteOps must enforce the
//! independent source/admission receipt, exclusive host/GPU lease and deadline.
//! Emits `SML10D01` (same format as scripts/a10/pretrain.rs fit), not atlas weights.
#[path = "../../sml-tutor/src/bin/sml-tutor-a5/vector.rs"]
mod vector;
use sml_core::elastic_ngram_paged_sha::{hex, parse_hex, sha256, Sha256};
use sml_native_kernels::portable_gpu::{PortableA10Delta, PortableGpu};
use std::{
    fs::{self, File, OpenOptions},
    io::{BufReader, BufWriter, Read, Write},
    path::Path,
};
use vector::*;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const FRAME_CAP: u64 = 128 * 1024 * 1024;
const BATCH: usize = 1 << 20;
const GPU_PAYLOAD: usize = 300 * 1024 * 1024;
const EVENT_CAP: u64 = i32::MAX as u64;
const SIGN: u32 = 1 << 31;
fn pin(s: &str) -> Result<[u8; 32]> {
    let p = parse_hex(s).ok_or("invalid pin")?;
    if p == [0; 32] || hex(&p) != s {
        return Err("noncanonical pin".into());
    }
    Ok(p)
}
fn canonical_file(p: &Path, cap: u64) -> Result<File> {
    if !p.is_absolute() || p.canonicalize()? != p {
        return Err("noncanonical file".into());
    }
    let m = fs::symlink_metadata(p)?;
    if !m.is_file() || m.len() == 0 || m.len() > cap {
        return Err("file bound".into());
    }
    Ok(File::open(p)?)
}
fn sha_file(p: &Path, cap: u64) -> Result<[u8; 32]> {
    let mut f = canonical_file(p, cap)?;
    let mut h = Sha256::default();
    let mut b = [0u8; 65536];
    let mut bytes = 0u64;
    loop {
        let n = f.read(&mut b)?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        if bytes > cap {
            return Err("file grew".into());
        }
        h.update(&b[..n]);
    }
    Ok(h.finish())
}
struct Admission {
    frame: [u8; 32],
    parent: [u8; 32],
    docs: u64,
    bytes: u64,
}
fn receipt(p: &Path, expected: [u8; 32], lang: &str, research: bool) -> Result<Admission> {
    let mut b = Vec::new();
    canonical_file(p, 4096)?.take(4097).read_to_end(&mut b)?;
    if b.len() > 4096 || sha256(&b) != expected {
        return Err("receipt pin".into());
    }
    let raw = std::str::from_utf8(&b)?;
    if !raw.is_ascii() || raw.contains('\r') || !raw.ends_with('\n') {
        return Err("receipt framing".into());
    }
    let mut lines = raw.lines();
    if lines.next()
        != Some(if research {
            "SML_A10_FRAMED_RESEARCH_V1"
        } else {
            "SML_A10_FRAMED_TRAIN_V1"
        })
        || lines.next() != Some(lang)
        || lines.next()
            != Some(if research {
                "RESEARCH_TRAIN_ONLY"
            } else {
                "TRAIN"
            })
    {
        return Err("receipt language/role".into());
    }
    let mut field = |k: &str| -> Result<&str> {
        let (key, value) = lines
            .next()
            .and_then(|l| l.split_once('\t'))
            .ok_or("missing receipt field")?;
        if key != k {
            return Err("receipt field order".into());
        }
        Ok(value)
    };
    let frame = pin(field("frames_sha256")?)?;
    let _ = pin(field("source_catalog_sha256")?)?;
    let _ = pin(field("tutor_order_sha256")?)?;
    let _ = pin(field(if research {
        "rights_privacy_review_sha256"
    } else {
        "rights_history_evidence_sha256"
    })?)?;
    let parent = pin(field("parent_image_sha256")?)?;
    let docs = field("documents")?.parse::<u64>()?;
    let bytes = field("utf8_bytes")?.parse::<u64>()?;
    if research
        && (field("history_status")? != "UNKNOWN_NOT_QUALIFIED"
            || field("scope")? != "PRIVATE_RESEARCH_NOT_PROMOTED")
    {
        return Err("research scope".into());
    }
    if lines.next().is_some()
        || docs == 0
        || docs > 1_000_000
        || docs.checked_mul(3).is_none_or(|n| n > bytes)
        || bytes > FRAME_CAP
    {
        return Err("receipt counts".into());
    }
    Ok(Admission {
        frame,
        parent,
        docs,
        bytes,
    })
}
// Keep batch and GPU borrow separate to avoid borrowing a GPU across chunks.
fn push(events: &mut Vec<u32>, gpu: &mut PortableA10Delta<'_>, event: u32) -> Result<()> {
    events.push(event);
    if events.len() == BATCH {
        gpu.add_events(events)?;
        events.clear();
    }
    Ok(())
}
fn pair(events: &mut Vec<u32>, gpu: &mut PortableA10Delta<'_>, w: u64, ctx: u64) -> Result<()> {
    let start = TRI + index(w) * DIM;
    for shift in [20, 36] {
        let code = (ctx >> shift) as usize;
        let mut e = (start + (code & (DIM - 1))) as u32;
        if code & DIM != 0 {
            e |= SIGN;
        }
        push(events, gpu, e)?;
    }
    Ok(())
}
fn execute(path: &Path, admission: &Admission, gpu: &mut PortableA10Delta<'_>) -> Result<[u64; 4]> {
    let max = FRAME_CAP + 4 * 1_000_000 + 4;
    if sha_file(path, max)? != admission.frame {
        return Err("frame SHA mismatch".into());
    }
    let mut r = BufReader::new(canonical_file(path, max)?);
    let mut h = Sha256::default();
    let mut total = [0u64; 4];
    let mut text = Vec::new();
    let mut events = Vec::with_capacity(BATCH);
    loop {
        let mut header = [0u8; 4];
        r.read_exact(&mut header)?;
        h.update(&header);
        let len = u32::from_le_bytes(header) as usize;
        if len == 0 {
            break;
        }
        if !(3..=4_194_304).contains(&len) {
            return Err("frame document size".into());
        }
        total[0] += 1;
        total[1] += len as u64;
        if total[0] > admission.docs || total[1] > admission.bytes {
            return Err("frame exceeds reviewed count".into());
        }
        text.resize(len, 0);
        r.read_exact(&mut text)?;
        h.update(&text);
        let s = std::str::from_utf8(&text)?;
        let mut ctx = usize::from(text[0]) * 256 + usize::from(text[1]);
        for &c in &text[2..] {
            ctx = ((ctx << 8) | usize::from(c)) & (TRI - 1);
            push(&mut events, gpu, ctx as u32)?;
        }
        let mut ring = [0; 3];
        let mut n = 0usize;
        for raw in s
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
        {
            total[2] += 1;
            let w = raw.to_lowercase();
            if !informative(&w) {
                continue;
            }
            let k = key(&w);
            for &v in &ring[..n.min(3)] {
                pair(&mut events, gpu, k, v)?;
                pair(&mut events, gpu, v, k)?;
            }
            ring[n % 3] = k;
            n += 1;
        }
        total[3] += n as u64;
    }
    let mut tail = [0u8; 1];
    if r.read(&mut tail)? != 0
        || h.finish() != admission.frame
        || total[0] != admission.docs
        || total[1] != admission.bytes
    {
        return Err("frame digest, counters or framing changed".into());
    }
    if !events.is_empty() {
        gpu.add_events(&events)?;
    }
    Ok(total)
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [mode, lang, frames, receipt_path, receipt_pin, output] = args.as_slice() else {
        return Err(
            "usage: --fit-physical FR|EN FRAMED_TRAIN ADMISSION_RECEIPT RECEIPT_SHA NEW_DELTA"
                .into(),
        );
    };
    let research = mode == "--fit-physical-research";
    if !(mode == "--fit-physical" || research) || !matches!(lang.as_str(), "FR" | "EN") {
        return Err("physical TRAIN lane required".into());
    }
    let admission = receipt(Path::new(receipt_path), pin(receipt_pin)?, lang, research)?;
    let frames = Path::new(frames);
    let out = Path::new(output);
    let dir = out.parent().ok_or("output parent")?;
    if !out.is_absolute() || dir.canonicalize()? != dir || fs::symlink_metadata(out).is_ok() {
        return Err("new canonical delta output required".into());
    }
    let dev = PortableGpu::open()?;
    let mut gpu = dev.prepare_a10_delta(BATCH, EVENT_CAP, GPU_PAYLOAD, true)?;
    let totals = execute(frames, &admission, &mut gpu)?;
    let mut f = BufWriter::new(OpenOptions::new().create_new(true).write(true).open(out)?);
    f.write_all(if research { b"SML10R01" } else { b"SML10D01" })?;
    for t in totals {
        f.write_all(&t.to_le_bytes())?;
    }
    let events = gpu.finish(&mut f)?;
    f.flush()?;
    f.get_ref().sync_all()?;
    let digest = sha_file(out, 40 + 4 * (TRI + N * DIM) as u64)?;
    let marker = if research {
        "SML_A10_GPU_RESEARCH_DELTA_OK"
    } else {
        "SML_A10_GPU_DELTA_OK"
    };
    println!("{marker} language={lang} documents={} bytes={} events={events} delta_sha256={} parent_image_sha256={} adapter={:?} model_promoted=false",totals[0],totals[1],hex(&digest),hex(&admission.parent),dev.identity());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn research_receipt_never_masquerades_as_admitted() {
        let d = std::env::temp_dir().join(format!("sml-a10-research-{}", std::process::id()));
        std::fs::create_dir(&d).unwrap();
        let p = d.join("receipt");
        let h = "a".repeat(64);
        let research=format!("SML_A10_FRAMED_RESEARCH_V1\nFR\nRESEARCH_TRAIN_ONLY\nframes_sha256\t{h}\nsource_catalog_sha256\t{h}\ntutor_order_sha256\t{h}\nrights_privacy_review_sha256\t{h}\nparent_image_sha256\t{h}\ndocuments\t1\nutf8_bytes\t64\nhistory_status\tUNKNOWN_NOT_QUALIFIED\nscope\tPRIVATE_RESEARCH_NOT_PROMOTED\n");
        std::fs::write(&p, &research).unwrap();
        let id = sha256(research.as_bytes());
        assert!(receipt(&p, id, "FR", true).is_ok());
        assert!(receipt(&p, id, "FR", false).is_err());
        assert!(receipt(&p, id, "EN", true).is_err());
        let bad = research.replace("UNKNOWN_NOT_QUALIFIED", "VERIFIED");
        std::fs::write(&p, &bad).unwrap();
        assert!(receipt(&p, sha256(bad.as_bytes()), "FR", true).is_err());
        std::fs::remove_file(p).unwrap();
        std::fs::remove_dir(d).unwrap();
    }
    struct HashSink(Sha256);
    impl Write for HashSink {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.update(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    #[test]
    fn full_a10_gpu_delta_equals_independent_native_cpu_fit() {
        let dev = match PortableGpu::open() {
            Ok(g) => g,
            Err(e) => {
                assert!(
                    std::env::var_os("SML_PORTABLE_GPU_REQUIRED").is_none(),
                    "required A10 adapter absent: {e}"
                );
                eprintln!("SKIPPED A10 full fit: {e}");
                return;
            }
        };
        let dir = std::env::temp_dir().join(format!("sml-a10-fit-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let f = dir.join("fixture.frames");
        let texts = [
            "green valley green blue valley",
            "Une vallée verte, une vallée bleue.",
        ];
        let mut bytes = Vec::new();
        for t in texts {
            bytes.extend((t.len() as u32).to_le_bytes());
            bytes.extend(t.as_bytes());
        }
        bytes.extend([0; 4]);
        fs::write(&f, &bytes).unwrap();
        let admission = Admission {
            frame: sha256(&bytes),
            parent: [1; 32],
            docs: 2,
            bytes: 67,
        };
        assert_eq!(
            hex(&admission.frame),
            "d98f32eb397a743fc053a6eb1cbe3709e27a268ec7b6817532361f2dde684b70"
        );
        let physical = std::env::var_os("SML_PORTABLE_GPU_REQUIRE_HARDWARE").is_some();
        let mut gpu = dev
            .prepare_a10_delta(BATCH, EVENT_CAP, GPU_PAYLOAD, physical)
            .unwrap();
        let totals = execute(&f, &admission, &mut gpu).unwrap();
        assert_eq!(totals, [2, 67, 11, 9]);
        let mut sink = HashSink(Sha256::default());
        sink.write_all(b"SML10D01").unwrap();
        for t in totals {
            sink.write_all(&t.to_le_bytes()).unwrap();
        }
        gpu.finish(&mut sink).unwrap();
        assert_eq!(
            hex(&sink.0.finish()),
            "884119427f10694be636c256caeef491131cfa013d6b81db4f1af211c2a1b4f7"
        );
        fs::remove_dir_all(&dir).unwrap();
        eprintln!(
            "A10_GPU_NATIVE_CPU_FIT_PARITY adapter={:?} docs=2 bytes=67",
            dev.identity()
        );
    }
}
