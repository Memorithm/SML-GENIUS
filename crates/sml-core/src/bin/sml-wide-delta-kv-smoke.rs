//! Bounded, synthetic integration smoke executable; not a benchmark; no physical resource claim.
use sml_core::{
    anf_wide_sparse::{WideAnfGate, WideAnfLimits},
    delta_kv::{DeltaKvCounters, DeltaKvMemory, DELTA_KV_SCALE},
    delta_kv_dynamic::DeltaKvDynamicRekeyKernel,
    delta_kv_recurrent::DeltaKvRecurrentPolicy,
    delta_kv_semantic::{
        DeltaKvSemanticProjectionPolicy, DeltaKvSemanticProjector, DeltaKvSourceProvenance,
    },
    mor::{MixtureOfRouters, MorPolicy, PreviousRoute, RouterId},
    mor_registry::{MorRegistryPolicy, MorRouterRegistry, RouterSpecialization},
    pvp6_sbg::{SbgCoordinate, SbgField},
    pvp6_sbg_routing::{RoutedSemantic, SbgRoutingContext},
    semantic::{
        SemanticBitField, SemanticExpertSignature, SemanticMorBridge, SemanticMorTopK,
        SemanticRewriteStep, SemanticRewriter, SemanticRouterSignature, SemanticState,
    },
    wide_anf_delta_kv::WideAnfDeltaKvLoop,
    wide_anf_routed::WideRoutedExperts,
    wide_anf_selected_pages::{WideAnfPage, WideAnfPageAtlas},
    PageId,
};
use std::{fmt::Debug, fmt::Write, process::ExitCode};

const MAX_CYCLES: u32 = 4;
const DEFAULT_CYCLES: u32 = 2;
const USAGE: &str = "sml-wide-delta-kv-smoke [cycles:1..4]";
const S: usize = 1024;
const Q: usize = 8;
const PASS_PREFIX: &str = "SML_WIDE_DELTA_KV_SMOKE_PASS";

type Loop = WideAnfDeltaKvLoop<Identity, S, Q>;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Identity {
    calls: u32,
}

impl SemanticRewriter<S> for Identity {
    type Error = ();
    fn rewrite(&mut self, state: &SemanticState<S>, _: u32) -> Result<SemanticRewriteStep<S>, ()> {
        self.calls += 1;
        Ok(SemanticRewriteStep {
            state: state.clone(),
            stability_blocked: false,
        })
    }
}

fn checked<T, E: Debug>(result: Result<T, E>) -> Result<T, String> {
    result.map_err(|error| format!("{error:?}"))
}

fn parse(args: &[String]) -> Result<u32, String> {
    if args.len() > 1 {
        return Err(USAGE.to_owned());
    }
    let cycles = match args.first() {
        Some(arg) => checked(arg.parse::<u32>())?,
        None => DEFAULT_CYCLES,
    };
    if !(1..=MAX_CYCLES).contains(&cycles) {
        return Err(USAGE.to_owned());
    }
    Ok(cycles)
}

fn limits() -> WideAnfLimits {
    WideAnfLimits::new(2048, 256, 8192, 8192, 8192)
}

fn context() -> SbgRoutingContext<S> {
    let registry = MorRouterRegistry::new(
        vec![RouterSpecialization {
            router_id: RouterId(0),
            experts: vec![PageId(0), PageId(1)],
        }],
        MorRegistryPolicy {
            expert_count: 2,
            max_routers: 1,
            max_edges: 2,
            max_fanout: 2,
            require_full_coverage: true,
        },
    )
    .unwrap();
    let bridge = SemanticMorBridge::new(
        vec![SemanticRouterSignature {
            router_id: RouterId(0),
            signature: SemanticBitField::from_set_indices(&[0, 1, 2, 3]).unwrap(),
        }],
        vec![
            SemanticExpertSignature {
                page_id: PageId(0),
                signature: SemanticBitField::zeroed().unwrap(),
            },
            SemanticExpertSignature {
                page_id: PageId(1),
                signature: SemanticBitField::ones().unwrap(),
            },
        ],
        SemanticMorTopK::One,
    )
    .unwrap();
    SbgRoutingContext {
        bridge,
        registry,
        engine: MixtureOfRouters::new(MorPolicy::default()).unwrap(),
        runtime_hints: vec![],
    }
}

fn atlas() -> WideAnfPageAtlas<S> {
    let all_k1024 =
        WideAnfGate::from_monomials((0..S).collect(), vec![(0..S).collect()], S, limits()).unwrap();
    let one = WideAnfGate::from_monomials(vec![0], vec![vec![]], 1, limits()).unwrap();
    WideAnfPageAtlas::new(
        vec![
            WideAnfPage {
                id: PageId(0),
                gates: vec![all_k1024],
                inputs: (0..S)
                    .map(|bit| SbgCoordinate {
                        field: SbgField::Value,
                        bit,
                    })
                    .collect(),
                outputs: vec![SbgCoordinate {
                    field: SbgField::Meaning,
                    bit: 0,
                }],
            },
            WideAnfPage {
                id: PageId(1),
                gates: vec![one],
                inputs: vec![SbgCoordinate {
                    field: SbgField::Value,
                    bit: 0,
                }],
                outputs: vec![SbgCoordinate {
                    field: SbgField::Meaning,
                    bit: 1,
                }],
            },
        ],
        2,
    )
    .unwrap()
    .with_scratch_word_budget(1025)
    .unwrap()
}

fn initial() -> SemanticState<S> {
    let mut state = SemanticState::<S>::zeroed().unwrap();
    for bit in 0..S {
        state.value.set(bit, true).unwrap();
    }
    state
}

fn memory(invalid_provenance: bool) -> DeltaKvDynamicRekeyKernel<S, Q> {
    let initial = initial();
    let context = context();
    let initial_decision = context
        .bridge
        .route(
            &initial,
            &context.registry,
            &context.engine,
            &[],
            &PreviousRoute::default(),
        )
        .unwrap()
        .decision;
    let projector = DeltaKvSemanticProjector::<Q>::new(
        DeltaKvSemanticProjectionPolicy {
            semantic_weight: 1,
            mor_weight: 32,
        },
        17,
    )
    .unwrap();
    let key = projector
        .project(&initial, &initial_decision, None)
        .unwrap();
    let mut bank = DeltaKvMemory::new(Q, 1).unwrap();
    bank.update(
        &key.key_q12,
        &[2000],
        DELTA_KV_SCALE as u16,
        &mut DeltaKvCounters::default(),
    )
    .unwrap();
    DeltaKvDynamicRekeyKernel::new(
        bank,
        projector,
        initial_decision,
        Some(DeltaKvSourceProvenance {
            semantic_record_id: 7,
            raw_segment_ids: if invalid_provenance {
                vec![]
            } else {
                vec![11, 13]
            },
        }),
        vec![S - 1],
        DeltaKvRecurrentPolicy::default(),
    )
    .unwrap()
}

fn routed() -> WideRoutedExperts<Identity, S> {
    let routing = RoutedSemantic::new(Identity { calls: 0 }, context(), 4).unwrap();
    WideRoutedExperts::new(routing, atlas(), 4)
        .unwrap()
        .with_trace_word_budget(4)
        .unwrap()
}

fn ones(field: &SemanticBitField<S>) -> u64 {
    field.count_ones()
}

fn pages(selected: &[PageId]) -> String {
    selected
        .iter()
        .map(|page| page.0.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

/// Runs the fixture pipeline for `cycles` depths, checking every cycle against
/// the manual experts-then-memory reference, and returns the TSV report.
fn run(cycles: u32) -> Result<String, String> {
    let mut looped: Loop = checked(WideAnfDeltaKvLoop::new(routed(), memory(false), cycles))?;
    let mut manual_experts = routed();
    let mut manual_memory = memory(false);
    let mut state = initial();
    let mut text = String::new();
    checked(writeln!(
        text,
        "depth\tselected_pages\tpost_expert_ones\toutput_ones\tmemory_key_q12\tstability_blocked"
    ))?;
    for depth in 1..=cycles {
        let actual = checked(looped.rewrite(&state, depth))?;

        let manual_intermediate = checked(manual_experts.rewrite(&state, depth))?;
        let decision = &manual_experts
            .routed()
            .cycles()
            .last()
            .ok_or("manual reference has no routing cycle")?
            .route
            .decision;
        let manual_post_memory =
            checked(manual_memory.rewrite_with_mor(&manual_intermediate.state, depth, decision))?;

        if actual != manual_post_memory
            || looped.experts() != &manual_experts
            || looped.memory() != &manual_memory
        {
            return Err(format!("cycle {depth} differs from manual reference"));
        }
        let cycle = looped.cycles().last().ok_or("missing committed cycle")?;
        if cycle.post_expert != manual_intermediate.state
            || cycle.output != actual.state
            || cycle.selected != decision.selected_experts
            || cycle.memory.key_q12
                != manual_memory
                    .cycle_evidence()
                    .last()
                    .ok_or("missing manual memory evidence")?
                    .key_q12
        {
            return Err(format!(
                "cycle {depth} evidence differs from manual reference"
            ));
        }

        checked(writeln!(
            text,
            "{}\t{}\t{}\t{}\t{:?}\t{}",
            depth,
            pages(&cycle.selected),
            ones(&cycle.post_expert.value),
            ones(&cycle.output.value),
            cycle.memory.key_q12,
            actual.stability_blocked
        ))?;
        state = actual.state;
    }
    if looped.cycles().len() != cycles as usize || looped.experts().routed().inner().calls != cycles
    {
        return Err("committed trajectory length mismatch".to_owned());
    }
    checked(writeln!(
        text,
        "{PASS_PREFIX} cycles={} used_gates={} used_trace_words={} memory_reads={}",
        cycles,
        looped.experts().used_gates(),
        looped.experts().used_trace_words(),
        looped.memory().counters().reads
    ))?;
    Ok(text)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() == 1 && matches!(args[0].as_str(), "-h" | "--help") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let cycles = match parse(&args) {
        Ok(cycles) => cycles,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(2);
        }
    };
    match run(cycles) {
        Ok(text) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("wide delta-kv smoke failed: {error}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke_passes_for_one_and_two_cycles() {
        for cycles in 1..=2 {
            let text = run(cycles).unwrap();
            assert!(text.lines().last().unwrap().starts_with(PASS_PREFIX));
            assert_eq!(text.lines().count(), cycles as usize + 2);
        }
    }

    #[test]
    fn parser_rejects_zero_and_five() {
        assert_eq!(parse(&[]).unwrap(), DEFAULT_CYCLES);
        for args in [vec!["0"], vec!["5"], vec!["2", "extra"]] {
            let args: Vec<String> = args.into_iter().map(str::to_owned).collect();
            assert!(parse(&args).is_err());
        }
    }
}
