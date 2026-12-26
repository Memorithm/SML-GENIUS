//! Host-owned opt-in small-packet preflight; no trainer or network dispatch.
use sml_tutor::{
    hash::Digest,
    study_frames::{
        prepare_batch, prepare_frames, StudyBatchRequest, StudyBatchResult, StudyFrameRequest,
        StudyFrameResult,
    },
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
        [op,root,need,need_pin,factory,factory_pin,manifest_pin,packet_pin,parent_pin,attribution,attribution_pin,output] if op=="frames"=>{
            let arbiter=StudyArbiter::open(Path::new(root)).map_err(|e|e.to_string())?;
            let Some(lease)=arbiter.try_study().map_err(|e|e.to_string())? else{println!("SML_STUDY_DEFERRED inference_or_study_active=true");return Ok(())};
            let req=StudyFrameRequest{need:Path::new(need),need_pin:digest(need_pin)?,factory:Path::new(factory),factory_pin:digest(factory_pin)?,manifest_pin:digest(manifest_pin)?,packet_pin:digest(packet_pin)?,current_parent:digest(parent_pin)?,attribution:Path::new(attribution),attribution_pin:digest(attribution_pin)?,output:Path::new(output)};
            match prepare_frames(req,&lease).map_err(|e|e.to_string())?{
                StudyFrameResult::Deferred=>println!("SML_STUDY_DEFERRED inference_pending=true"),
                StudyFrameResult::Prepared{packet,order,catalog,documents,bytes}=>println!("SML_STUDY_A10_FRAMES_PREPARED packet_sha256={} order_sha256={} catalog_sha256={} train_docs={documents} bytes={bytes} admitted=false training_started=false test_unopened=true",packet.to_hex(),order.to_hex(),catalog.to_hex()),
            }Ok(())
        },
        [op,root,packets,roster,roster_pin,parent_pin,output] if op=="batch"=>{
            let arbiter=StudyArbiter::open(Path::new(root)).map_err(|e|e.to_string())?;
            let Some(lease)=arbiter.try_study().map_err(|e|e.to_string())? else{println!("SML_STUDY_DEFERRED inference_or_study_active=true");return Ok(())};
            let req=StudyBatchRequest{root:Path::new(packets),roster:Path::new(roster),roster_pin:digest(roster_pin)?,current_parent:digest(parent_pin)?,output:Path::new(output)};
            match prepare_batch(req,&lease).map_err(|e|e.to_string())?{
                StudyBatchResult::Deferred=>println!("SML_STUDY_DEFERRED inference_pending=true"),
                StudyBatchResult::Prepared{catalog,packets,documents,bytes,lanes}=>println!("SML_STUDY_A10_BATCH_PREPARED catalog_sha256={} packets={packets} train_docs={documents} bytes={bytes} lanes={lanes} admitted=false family_overlap_verified=false training_started=false",catalog.to_hex()),
            }Ok(())
        },
        _=>Err("usage: sml-tutord study init ROOT | sml-tutord study packet ROOT NEED NEED_SHA FACTORY_ROOT FACTORY_RECEIPT_SHA NATIVE_MANIFEST_SHA | sml-tutord study frames ROOT NEED NEED_SHA FACTORY_ROOT FACTORY_RECEIPT_SHA NATIVE_MANIFEST_SHA PACKET_SHA CURRENT_PARENT_SHA ATTRIBUTION ATTRIBUTION_SHA NEW_OUTPUT | sml-tutord study batch ROOT PACKET_ROOT ROSTER ROSTER_SHA CURRENT_PARENT_SHA NEW_OUTPUT".into()),
    }
}
