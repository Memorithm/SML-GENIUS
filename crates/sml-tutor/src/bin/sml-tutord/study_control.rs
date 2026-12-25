//! Host-owned opt-in small-packet preflight; no trainer or network dispatch.
use sml_tutor::{
    hash::Digest,
    study_packet::{verify_packet, PacketResult},
    study_priority::StudyArbiter,
};
use std::path::Path;

fn digest(s: &str) -> Result<Digest, String> {
    let d = Digest::from_hex(s).ok_or("invalid digest")?;
    if d == Digest::ZERO || d.to_hex() != s {
        return Err("noncanonical digest".into());
    }
    Ok(d)
}

pub(super) fn execute(args: &[String]) -> Result<(), String> {
    match args{
        [op,root] if op=="init"=>{StudyArbiter::initialize(Path::new(root)).map_err(|e|e.to_string())?;println!("SML_STUDY_PRIORITY_INITIALIZED");Ok(())},
        [op,root,need,need_pin,factory,factory_pin,manifest_pin] if op=="packet"=>{
            let arbiter=StudyArbiter::open(Path::new(root)).map_err(|e|e.to_string())?;
            let Some(lease)=arbiter.try_study().map_err(|e|e.to_string())? else{println!("SML_STUDY_DEFERRED inference_or_study_active=true");return Ok(())};
            match verify_packet(Path::new(need),digest(need_pin)?,Path::new(factory),digest(factory_pin)?,digest(manifest_pin)?,&lease).map_err(|e|e.to_string())?{
                PacketResult::Deferred=>println!("SML_STUDY_DEFERRED inference_pending=true"),
                PacketResult::Verified{identity,train_docs,dev_docs,bytes}=>println!("SML_STUDY_PACKET_VERIFIED packet_sha256={} train_docs={train_docs} dev_docs={dev_docs} bytes={bytes} training_started=false promotion=none test_unopened=true",identity.to_hex()),
            }Ok(())
        },
        _=>Err("usage: sml-tutord study init ROOT | sml-tutord study packet ROOT NEED NEED_SHA FACTORY_ROOT FACTORY_RECEIPT_SHA NATIVE_MANIFEST_SHA".into()),
    }
}
