//! Offline consumer for evidence emitted by an event journal. This binary
//! never executes the producer and never reads an answer key.
use sml_core::elastic_ngram_paged_sha::hex;
use sml_store::event_observation::{
    producer_revision, EventRequest, Prediction, MAX_OBSERVATION_BYTES, OBSERVATION_CONTEXT_LIMITS,
};
use sml_store::raw_context::load_raw_segment;
use std::{error::Error, fs::File, io::Read};

fn run(args: &[String]) -> Result<(), Box<dyn Error>> {
    let (path, question, choices, action) = match args {
        [cmd, p, q, a, b, c, d] if cmd == "bind" => (p, q, [a, b, c, d], None),
        [cmd, p, m, q, a, b, c, d] if cmd == "off" => {
            (p, q, [a, b, c, d], Some((m, None)))
        }
        [cmd, p, m, revision, receipt, q, a, b, c, d] if cmd == "on" => {
            (p, q, [a, b, c, d], Some((m, Some((revision, receipt)))))
        }
        _ => return Err(
            "usage: sml-event-observe bind SEGMENT Q A B C D | off SEGMENT BASE_MASK Q A B C D | on SEGMENT BASE_MASK PRODUCER_SHA RECEIPT Q A B C D".into(),
        ),
    };
    let segment = load_raw_segment(path, OBSERVATION_CONTEXT_LIMITS)?;
    let request = EventRequest::new(&segment, question, choices.map(String::as_str))?;
    let Some((mask, source)) = action else {
        println!("request={}", hex(&request.digest()));
        return Ok(());
    };
    let reference = Prediction::from_mask(mask.parse()?)?;
    let receipt = match source {
        None => request.shadow(reference, None)?,
        Some((revision, path)) => {
            let file = File::open(path)?;
            let info = file.metadata()?;
            if !info.is_file() || info.len() > MAX_OBSERVATION_BYTES as u64 {
                return Err("result must be a regular, bounded file".into());
            }
            let mut wire = Vec::new();
            file.take(MAX_OBSERVATION_BYTES as u64 + 1)
                .read_to_end(&mut wire)?;
            request.shadow(reference, Some((producer_revision(revision)?, &wire)))?
        }
    };
    println!("selected={}", receipt.selected.mask()?);
    if let Some(p) = receipt.comparison {
        println!("proposal={}", p.prediction.mask()?);
        println!(
            "segment={}:{}",
            p.segment.stream_id.get(),
            p.segment.segment_id
        );
        for span in p.spans {
            println!("source={}:{}", span.start, span.end);
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    run(&std::env::args().skip(1).collect::<Vec<_>>())
}
