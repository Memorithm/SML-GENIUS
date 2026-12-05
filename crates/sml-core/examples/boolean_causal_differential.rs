//! BCD-45: matched warm-index differential queries versus shared kernels.
use sml_core::boolean_causal_compact::{
    CompactReport, EffectTarget, ElasticEffect, IncrementalDifferential, InverseIndex,
    SignedEffect, SourceHit, TemporalAnf, TemporalCircuit, TemporalEngine, TemporalGate,
    TemporalHessian, TemporalHessianPlan, TemporalHessianWorkspace, TemporalLinearCost,
    TemporalSensitivity, TemporalStaticPolicy,
};
use sml_core::boolean_causal_intervention::{InterventionReport, SourceEffect, StepEffect};
use std::hint::black_box;
use std::time::Instant;

type Results = Vec<Vec<SourceHit>>;

fn fixture(horizon: usize, sources: usize, pattern: usize) -> InterventionReport {
    let width = 32;
    InterventionReport {
        width,
        horizon,
        gate_evaluations: (sources as u64 + 1) * horizon as u64 * (width as u64 + 1),
        effects: (0..sources)
            .rev()
            .map(|source| SourceEffect {
                source,
                steps: (1..=horizon)
                    .map(|depth| StepEffect {
                        depth,
                        changed: (0..width)
                            .filter(|&i| match pattern {
                                0 => (i + depth + source) % 17 == 0,
                                1 => (i + depth + source) % 3 != 0,
                                _ => (i + source) % 3 != 0,
                            })
                            .collect(),
                        readout_changed: (depth + source) % 2 == 0,
                    })
                    .collect(),
            })
            .collect(),
    }
}

fn formula(n: usize, family: usize) -> (TemporalAnf, Vec<u64>) {
    use TemporalGate::{And, Literal, Xor};
    let mut gates: Vec<_> = (0..n)
        .map(|i| {
            Literal(SignedEffect::Present(ElasticEffect {
                target: EffectTarget::Coordinate(i),
                min_lag: i % 2,
                max_lag: i % 2 + i % 3,
            }))
        })
        .collect();
    let terms: Vec<u64> = if family == 0 {
        (0..n - 1).map(|i| 3_u64 << i).collect()
    } else if family == 1 {
        vec![(1_u64 << n) - 1, (1_u64 << (n / 2)) - 1]
    } else {
        let mut terms: Vec<_> = (0..n - 2).step_by(3).map(|i| 7_u64 << i).collect();
        terms.push(3_u64 << (n - 2));
        terms
    };
    let mut outputs = Vec::new();
    for &term in &terms {
        let mut bits = term;
        let mut out = bits.trailing_zeros() as usize;
        bits &= bits - 1;
        while bits != 0 {
            let i = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            gates.push(And(out, i));
            out = gates.len() - 1;
        }
        outputs.push(out);
    }
    let mut out = outputs[0];
    for &next in &outputs[1..] {
        gates.push(Xor(out, next));
        out = gates.len() - 1;
    }
    let anf = TemporalAnf::compile(&TemporalCircuit::compile(&gates).unwrap()).unwrap();
    (anf, terms)
}

fn pairs(n: usize) -> Vec<Vec<usize>> {
    (1..n)
        .flat_map(|j| (0..j).map(move |i| vec![i, j]))
        .collect()
}

fn independent(
    index: &InverseIndex<'_>,
    derivatives: &[TemporalAnf],
    lo: usize,
    hi: usize,
) -> Results {
    derivatives
        .iter()
        .map(|d| index.sources_for_anf(d, lo, hi).unwrap())
        .collect()
}

fn shared_first(index: &InverseIndex<'_>, anf: &TemporalAnf, lo: usize, hi: usize) -> Results {
    sensitivity_summaries(
        anf.atoms().len(),
        index.temporal_sensitivities(anf, lo, hi).unwrap(),
    )
}

fn sensitivity_summaries(n: usize, profiles: Vec<TemporalSensitivity>) -> Results {
    let mut results = vec![Vec::new(); n];
    for profile in profiles {
        for (i, hits) in results.iter_mut().enumerate() {
            let mut active = profile
                .signatures
                .iter()
                .enumerate()
                .filter(|&(_, &bits)| bits & (1_u64 << i) != 0)
                .map(|(offset, _)| profile.lo + offset);
            if let Some(first) = active.next() {
                let mut hit = SourceHit {
                    source: profile.source,
                    changed_steps: 1,
                    first_depth: first,
                    last_depth: first,
                };
                for depth in active {
                    hit.changed_steps += 1;
                    hit.last_depth = depth;
                }
                hits.push(hit);
            }
        }
    }
    results
}

fn shared_second(index: &InverseIndex<'_>, anf: &TemporalAnf, lo: usize, hi: usize) -> Results {
    summaries(
        anf.atoms().len(),
        index.temporal_hessians(anf, lo, hi).unwrap(),
    )
}

fn summaries(n: usize, profiles: Vec<TemporalHessian>) -> Results {
    let mut results = vec![Vec::new(); n * (n - 1) / 2];
    for profile in profiles {
        for pair in profile.interactions {
            let offset = pair.second_atom * (pair.second_atom - 1) / 2 + pair.first_atom;
            results[offset].push(SourceHit {
                source: profile.source,
                changed_steps: pair.changed_steps,
                first_depth: pair.first_depth,
                last_depth: pair.last_depth,
            });
        }
    }
    results
}

// Independent finite-difference oracle over the fixture polynomial.
// It does not derive or evaluate the compiled ANF.
fn value(terms: &[u64], assignment: u64) -> bool {
    terms
        .iter()
        .fold(false, |v, &term| v ^ (assignment & term == term))
}

fn oracle(
    report: &InterventionReport,
    anf: &TemporalAnf,
    terms: &[u64],
    queries: &[Vec<usize>],
    lo: usize,
    hi: usize,
) -> Results {
    let mut results = vec![Vec::new(); queries.len()];
    for effect in &report.effects {
        let assignments: Vec<_> = (lo..=hi)
            .map(|depth| {
                anf.atoms()
                    .iter()
                    .enumerate()
                    .fold(0_u64, |bits, (i, atom)| {
                        let present = (atom.min_lag..=atom.max_lag).any(|lag| {
                            let step = &effect.steps[depth + lag - 1];
                            match atom.target {
                                EffectTarget::Coordinate(j) => step.changed.contains(&j),
                                EffectTarget::Readout => step.readout_changed,
                            }
                        });
                        bits | (u64::from(present) << i)
                    })
            })
            .collect();
        for (query, hits) in queries.iter().zip(&mut results) {
            let mask = query.iter().fold(0_u64, |bits, &i| bits | (1_u64 << i));
            let mut hit: Option<SourceHit> = None;
            for (offset, &assignment) in assignments.iter().enumerate() {
                let mut subset = mask;
                let mut derivative = false;
                loop {
                    derivative ^= value(terms, assignment ^ subset);
                    if subset == 0 {
                        break;
                    }
                    subset = (subset - 1) & mask;
                }
                if derivative {
                    let depth = lo + offset;
                    let entry = hit.get_or_insert(SourceHit {
                        source: effect.source,
                        changed_steps: 0,
                        first_depth: depth,
                        last_depth: depth,
                    });
                    entry.changed_steps += 1;
                    entry.last_depth = depth;
                }
            }
            if let Some(hit) = hit {
                hits.push(hit);
            }
        }
    }
    for hits in &mut results {
        hits.sort_by_key(|hit| hit.source);
    }
    results
}

fn timed<T>(f: impl FnOnce() -> T) -> (u128, T) {
    let start = Instant::now();
    let output = black_box(f());
    (start.elapsed().as_nanos(), output)
}

fn prepared_panel() {
    println!("atoms,horizon,sources,pattern,family,codec,queries,repeat,first,build_ns,one_shot_ns,prepared_ns,pair_masks");
    for n in [4, 16, 32] {
        for family in 0..3 {
            let (anf, terms) = formula(n, family);
            let atom_pairs = pairs(n);
            for horizon in [16, 128] {
                for sources in [1, 8] {
                    for pattern in 0..3 {
                        let report = fixture(horizon, sources, pattern);
                        for (codec, compact) in [
                            (1, CompactReport::encode(&report).unwrap()),
                            (2, CompactReport::encode_adaptive(&report).unwrap()),
                        ] {
                            let index = InverseIndex::new(compact.as_bytes()).unwrap();
                            let windows: Vec<_> = (0..32)
                                .map(|q| {
                                    if q % 2 == 0 {
                                        (1, horizon - 3)
                                    } else {
                                        let lo = 1 + (q * 11) % (horizon - 6);
                                        (lo, lo + 3)
                                    }
                                })
                                .collect();
                            let expected: Vec<_> = windows
                                .iter()
                                .map(|&(lo, hi)| oracle(&report, &anf, &terms, &atom_pairs, lo, hi))
                                .collect();
                            for count in [1, 8, 32] {
                                let one_shot = || {
                                    windows[..count]
                                        .iter()
                                        .map(|&(lo, hi)| {
                                            index.temporal_hessians(&anf, lo, hi).unwrap()
                                        })
                                        .collect::<Vec<_>>()
                                };
                                for repeat in 0..5 {
                                    let start = Instant::now();
                                    let plan = black_box(TemporalHessianPlan::new(&anf));
                                    let build = start.elapsed().as_nanos();
                                    let prepared = || {
                                        windows[..count]
                                            .iter()
                                            .map(|&(lo, hi)| {
                                                index
                                                    .temporal_hessians_prepared(&plan, lo, hi)
                                                    .unwrap()
                                            })
                                            .collect::<Vec<_>>()
                                    };
                                    let (a, ar, b, br) = if repeat % 2 == 0 {
                                        let (a, ar) = timed(one_shot);
                                        let (b, br) = timed(prepared);
                                        (a, ar, b, br)
                                    } else {
                                        let (b, br) = timed(prepared);
                                        let (a, ar) = timed(one_shot);
                                        (a, ar, b, br)
                                    };
                                    assert_eq!(ar, br);
                                    for (profiles, want) in ar.into_iter().zip(&expected[..count]) {
                                        assert_eq!(&summaries(n, profiles), want);
                                    }
                                    let first = if repeat % 2 == 0 {
                                        "one_shot"
                                    } else {
                                        "prepared"
                                    };
                                    println!("{n},{horizon},{sources},{pattern},{family},{codec},{count},{repeat},{first},{build},{a},{b},{}", plan.pair_mask_count());
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn workspace_panel() {
    println!("atoms,horizon,sources,pattern,family,codec,queries,repeat,first,workspace_build_ns,fresh_ns,reused_ns,scratch_bytes");
    for n in [4, 16, 32] {
        for family in 0..3 {
            let (anf, terms) = formula(n, family);
            let atom_pairs = pairs(n);
            for horizon in [16, 128] {
                for sources in [1, 8] {
                    for pattern in 0..3 {
                        let report = fixture(horizon, sources, pattern);
                        for (codec, compact) in [
                            (1, CompactReport::encode(&report).unwrap()),
                            (2, CompactReport::encode_adaptive(&report).unwrap()),
                        ] {
                            let index = InverseIndex::new(compact.as_bytes()).unwrap();
                            let windows: Vec<_> = (0..32)
                                .map(|q| {
                                    if q % 2 == 0 {
                                        (1, horizon - 3)
                                    } else {
                                        let lo = 1 + (q * 11) % (horizon - 6);
                                        (lo, lo + 3)
                                    }
                                })
                                .collect();
                            let expected: Vec<_> = windows
                                .iter()
                                .map(|&(lo, hi)| oracle(&report, &anf, &terms, &atom_pairs, lo, hi))
                                .collect();
                            let plan = TemporalHessianPlan::new(&anf);
                            for count in [1, 8, 32] {
                                let fresh = || {
                                    windows[..count]
                                        .iter()
                                        .map(|&(lo, hi)| {
                                            index.temporal_hessians_prepared(&plan, lo, hi).unwrap()
                                        })
                                        .collect::<Vec<_>>()
                                };
                                for repeat in 0..5 {
                                    let start = Instant::now();
                                    let mut workspace =
                                        black_box(TemporalHessianWorkspace::new(&plan));
                                    let build = start.elapsed().as_nanos();
                                    let reused = || {
                                        windows[..count]
                                            .iter()
                                            .map(|&(lo, hi)| {
                                                index
                                                    .temporal_hessians_with_workspace(
                                                        &mut workspace,
                                                        lo,
                                                        hi,
                                                    )
                                                    .unwrap()
                                            })
                                            .collect::<Vec<_>>()
                                    };
                                    let (a, ar, b, br) = if repeat % 2 == 0 {
                                        let (a, ar) = timed(fresh);
                                        let (b, br) = timed(reused);
                                        (a, ar, b, br)
                                    } else {
                                        let (b, br) = timed(reused);
                                        let (a, ar) = timed(fresh);
                                        (a, ar, b, br)
                                    };
                                    assert_eq!(ar, br);
                                    for (profiles, want) in ar.into_iter().zip(&expected[..count]) {
                                        assert_eq!(&summaries(n, profiles), want);
                                    }
                                    let first = if repeat % 2 == 0 { "fresh" } else { "reused" };
                                    println!("{n},{horizon},{sources},{pattern},{family},{codec},{count},{repeat},{first},{build},{a},{b},{}", workspace.scratch_bytes());
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn incremental_panel(count: usize) {
    if count >= 4 {
        println!("atoms,horizon,sources,pattern,family,codec,window,repeat,backend,ns,flips,opportunities,intervals,anchors");
    } else {
        println!(
            "atoms,horizon,sources,pattern,family,codec,window,repeat,backend,ns,flips,opportunities"
        );
    }
    for n in [4, 8, 16] {
        for family in 0..3 {
            let (anf, terms) = formula(n, family);
            let mut queries: Vec<_> = (0..n).map(|i| vec![i]).collect();
            queries.extend(pairs(n));
            let derivatives: Vec<_> = queries.iter().map(|q| anf.derivative(q).unwrap()).collect();
            let support = terms.iter().fold(0_u64, |bits, &term| bits | term);
            for horizon in [16, 128] {
                for sources in [1, 8] {
                    for pattern in 0..3 {
                        let report = fixture(horizon, sources, pattern);
                        for (codec, encoded) in [
                            (1, CompactReport::encode(&report).unwrap()),
                            (2, CompactReport::encode_adaptive(&report).unwrap()),
                        ] {
                            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
                            for (window, lo, hi) in
                                [(0, 1, horizon - 3), (1, horizon - 6, horizon - 3)]
                            {
                                let expected = oracle(&report, &anf, &terms, &queries, lo, hi);
                                let mut flips = 0;
                                let mut intervals = sources;
                                for effect in &report.effects {
                                    let mut previous: Option<u64> = None;
                                    for depth in lo..=hi {
                                        let assignment = anf.atoms().iter().enumerate().fold(
                                            0_u64,
                                            |bits, (i, atom)| {
                                                let present =
                                                    (atom.min_lag..=atom.max_lag).any(|lag| {
                                                        let step = &effect.steps[depth + lag - 1];
                                                        match atom.target {
                                                            EffectTarget::Coordinate(c) => {
                                                                step.changed.contains(&c)
                                                            }
                                                            EffectTarget::Readout => {
                                                                step.readout_changed
                                                            }
                                                        }
                                                    });
                                                bits | (u64::from(present) << i)
                                            },
                                        ) & support;
                                        if let Some(old) = previous {
                                            flips += (assignment ^ old).count_ones() as usize;
                                            intervals += usize::from(assignment != old);
                                        }
                                        previous = Some(assignment);
                                    }
                                }
                                let opportunities =
                                    sources * (hi - lo) * support.count_ones() as usize;
                                let separate = || independent(&index, &derivatives, lo, hi);
                                let shared = || {
                                    let mut result = shared_first(&index, &anf, lo, hi);
                                    result.extend(shared_second(&index, &anf, lo, hi));
                                    result
                                };
                                let incremental = || {
                                    let result = index
                                        .temporal_differentials_incremental(&anf, lo, hi)
                                        .unwrap();
                                    let mut output = sensitivity_summaries(n, result.sensitivities);
                                    output.extend(summaries(n, result.hessians));
                                    output
                                };
                                let stable_intervals = || {
                                    let result = index
                                        .temporal_differentials_stable_intervals(&anf, lo, hi)
                                        .unwrap();
                                    let mut output = sensitivity_summaries(n, result.sensitivities);
                                    output.extend(summaries(n, result.hessians));
                                    output
                                };
                                let events = || {
                                    let result =
                                        index.temporal_differentials_events(&anf, lo, hi).unwrap();
                                    let mut output = sensitivity_summaries(n, result.sensitivities);
                                    output.extend(summaries(n, result.hessians));
                                    output
                                };
                                let streamed_events = || {
                                    let result = index
                                        .temporal_differentials_streamed_events(&anf, lo, hi)
                                        .unwrap();
                                    let mut output = sensitivity_summaries(n, result.sensitivities);
                                    output.extend(summaries(n, result.hessians));
                                    output
                                };
                                let pair_transitions = || {
                                    let result = index
                                        .temporal_differentials_pair_transitions(&anf, lo, hi)
                                        .unwrap();
                                    let mut output = sensitivity_summaries(n, result.sensitivities);
                                    output.extend(summaries(n, result.hessians));
                                    output
                                };
                                let all_backends: [&dyn Fn() -> Results; 7] = [
                                    &separate,
                                    &shared,
                                    &incremental,
                                    &stable_intervals,
                                    &events,
                                    &streamed_events,
                                    &pair_transitions,
                                ];
                                let backends = &all_backends[..count];
                                for backend in backends {
                                    assert_eq!(backend(), expected);
                                }
                                for repeat in 0..count {
                                    for offset in 0..count {
                                        let backend = (repeat + offset) % count;
                                        let (ns, result) = timed(backends[backend]);
                                        assert_eq!(result, expected);
                                        if count >= 4 {
                                            let anchors = sources * (hi - lo + 1);
                                            println!("{n},{horizon},{sources},{pattern},{family},{codec},{window},{repeat},{backend},{ns},{flips},{opportunities},{intervals},{anchors}");
                                        } else {
                                            println!("{n},{horizon},{sources},{pattern},{family},{codec},{window},{repeat},{backend},{ns},{flips},{opportunities}");
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn gradient_runs_panel(adaptive: bool) {
    if adaptive {
        println!("atoms,horizon,sources,pattern,family,codec,window,repeat,first,dense_ns,compressed_ns,adaptive_ns,anchors,runs,dense_bytes,compressed_bytes,adaptive_bytes,dense_sources");
    } else {
        println!("atoms,horizon,sources,pattern,family,codec,window,repeat,first,dense_ns,compressed_ns,anchors,runs,dense_bytes,compressed_bytes");
    }
    for n in [4, 8, 16] {
        for family in 0..3 {
            let (anf, terms) = formula(n, family);
            let mut queries: Vec<_> = (0..n).map(|i| vec![i]).collect();
            queries.extend(pairs(n));
            for horizon in [16, 128] {
                for sources in [1, 8] {
                    for pattern in 0..3 {
                        let report = fixture(horizon, sources, pattern);
                        for (codec, encoded) in [
                            (1, CompactReport::encode(&report).unwrap()),
                            (2, CompactReport::encode_adaptive(&report).unwrap()),
                        ] {
                            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
                            for (window, lo, hi) in
                                [(0, 1, horizon - 3), (1, horizon - 6, horizon - 3)]
                            {
                                let expected = oracle(&report, &anf, &terms, &queries, lo, hi);
                                let dense = || {
                                    index
                                        .temporal_differentials_pair_transitions(&anf, lo, hi)
                                        .unwrap()
                                };
                                let compressed =
                                    || index.temporal_differential_runs(&anf, lo, hi).unwrap();
                                let reference = dense();
                                let mut output =
                                    sensitivity_summaries(n, reference.sensitivities.clone());
                                output.extend(summaries(n, reference.hessians.clone()));
                                assert_eq!(output, expected);
                                let packed = compressed();
                                assert_eq!(packed.hessians, reference.hessians);
                                assert_eq!(
                                    packed.sensitivities.len(),
                                    reference.sensitivities.len()
                                );
                                let mut runs = 0;
                                for (p, d) in
                                    packed.sensitivities.iter().zip(&reference.sensitivities)
                                {
                                    assert_eq!((p.source, p.lo), (d.source, d.lo));
                                    assert!(p.runs.iter().all(|r| r.len > 0));
                                    assert!(p
                                        .runs
                                        .windows(2)
                                        .all(|w| w[0].signature != w[1].signature));
                                    let expanded: Vec<_> = p
                                        .runs
                                        .iter()
                                        .flat_map(|r| std::iter::repeat_n(r.signature, r.len))
                                        .collect();
                                    assert_eq!(expanded, d.signatures);
                                    runs += p.runs.len();
                                }
                                let anchors = sources * (hi - lo + 1);
                                let dense_bytes = anchors * std::mem::size_of::<u64>();
                                let compressed_bytes = runs
                                    * std::mem::size_of::<
                                        sml_core::boolean_causal_compact::TemporalGradientRun,
                                    >();
                                let time_dense = || {
                                    let start = Instant::now();
                                    let value = black_box(dense());
                                    let ns = start.elapsed().as_nanos();
                                    assert_eq!(value, reference);
                                    ns
                                };
                                let time_compressed = || {
                                    let start = Instant::now();
                                    let value = black_box(compressed());
                                    let ns = start.elapsed().as_nanos();
                                    assert_eq!(value, packed);
                                    ns
                                };
                                if adaptive {
                                    use sml_core::boolean_causal_compact::TemporalGradientPayload;
                                    let adaptive_query = || {
                                        index.temporal_differentials_adaptive(&anf, lo, hi).unwrap()
                                    };
                                    let selected = adaptive_query();
                                    assert_eq!(selected.hessians, reference.hessians);
                                    assert_eq!(selected.sensitivities.len(), sources);
                                    let mut selected_bytes = 0;
                                    let mut dense_sources = 0;
                                    for ((s, d), p) in selected
                                        .sensitivities
                                        .iter()
                                        .zip(&reference.sensitivities)
                                        .zip(&packed.sensitivities)
                                    {
                                        assert_eq!((s.source, s.lo), (d.source, d.lo));
                                        let db = d.signatures.len() * 8;
                                        let rb = p.runs.len() * std::mem::size_of::<sml_core::boolean_causal_compact::TemporalGradientRun>();
                                        assert_eq!(s.payload.payload_bytes(), db.min(rb));
                                        selected_bytes += s.payload.payload_bytes();
                                        match &s.payload {
                                            TemporalGradientPayload::Dense(values) => {
                                                assert_eq!(values, &d.signatures);
                                                assert!(db <= rb);
                                                dense_sources += 1;
                                            }
                                            TemporalGradientPayload::Runs(values) => {
                                                assert_eq!(values, &p.runs);
                                                assert!(rb < db);
                                            }
                                        }
                                    }
                                    let time_adaptive = || {
                                        let start = Instant::now();
                                        let value = black_box(adaptive_query());
                                        let ns = start.elapsed().as_nanos();
                                        assert_eq!(value, selected);
                                        ns
                                    };
                                    for repeat in 0..6 {
                                        let mut times = [0; 3];
                                        for offset in 0..3 {
                                            let backend = (repeat + offset) % 3;
                                            times[backend] = match backend {
                                                0 => time_dense(),
                                                1 => time_compressed(),
                                                _ => time_adaptive(),
                                            };
                                        }
                                        println!("{n},{horizon},{sources},{pattern},{family},{codec},{window},{repeat},{},{},{},{},{anchors},{runs},{dense_bytes},{compressed_bytes},{selected_bytes},{dense_sources}", repeat % 3, times[0], times[1], times[2]);
                                    }
                                    continue;
                                }
                                for repeat in 0..6 {
                                    let (a, b) = if repeat % 2 == 0 {
                                        (time_dense(), time_compressed())
                                    } else {
                                        let b = time_compressed();
                                        (time_dense(), b)
                                    };
                                    println!("{n},{horizon},{sources},{pattern},{family},{codec},{window},{repeat},{},{a},{b},{anchors},{runs},{dense_bytes},{compressed_bytes}", repeat % 2);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn gradient_consumption_panel() {
    println!("atoms,horizon,sources,pattern,family,codec,window,repeat,first,expanded_ns,direct_ns,anchors,payload_bytes");
    for n in [4, 8, 16] {
        for family in 0..3 {
            let (anf, terms) = formula(n, family);
            let queries: Vec<_> = (0..n).map(|i| vec![i]).collect();
            for horizon in [16, 128] {
                for sources in [1, 8] {
                    for pattern in 0..3 {
                        let report = fixture(horizon, sources, pattern);
                        for (codec, encoded) in [
                            (1, CompactReport::encode(&report).unwrap()),
                            (2, CompactReport::encode_adaptive(&report).unwrap()),
                        ] {
                            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
                            for (window, lo, hi) in
                                [(0, 1, horizon - 3), (1, horizon - 6, horizon - 3)]
                            {
                                use sml_core::boolean_causal_compact::TemporalGradientPayload;
                                let expected = oracle(&report, &anf, &terms, &queries, lo, hi);
                                let output =
                                    index.temporal_differentials_adaptive(&anf, lo, hi).unwrap();
                                let profiles = &output.sensitivities;
                                let payload_bytes: usize =
                                    profiles.iter().map(|p| p.payload.payload_bytes()).sum();
                                let expanded = || {
                                    let dense = profiles
                                        .iter()
                                        .map(|p| {
                                            let signatures = match &p.payload {
                                                TemporalGradientPayload::Dense(v) => v.clone(),
                                                TemporalGradientPayload::Runs(runs) => runs
                                                    .iter()
                                                    .flat_map(|r| {
                                                        std::iter::repeat_n(r.signature, r.len)
                                                    })
                                                    .collect(),
                                            };
                                            TemporalSensitivity {
                                                source: p.source,
                                                lo: p.lo,
                                                signatures,
                                            }
                                        })
                                        .collect();
                                    sensitivity_summaries(n, dense)
                                };
                                let direct = || {
                                    let mut hits = vec![Vec::new(); n];
                                    for profile in profiles {
                                        for (atom, hit) in profile.atom_hits(n).unwrap() {
                                            hits[atom].push(hit);
                                        }
                                    }
                                    hits
                                };
                                assert_eq!(expanded(), expected);
                                assert_eq!(direct(), expected);
                                let timed = |f: &dyn Fn() -> Results| {
                                    let start = Instant::now();
                                    let value = black_box(f());
                                    let ns = start.elapsed().as_nanos();
                                    assert_eq!(value, expected);
                                    ns
                                };
                                let anchors = sources * (hi - lo + 1);
                                for repeat in 0..6 {
                                    let (a, b) = if repeat % 2 == 0 {
                                        (timed(&expanded), timed(&direct))
                                    } else {
                                        let b = timed(&direct);
                                        (timed(&expanded), b)
                                    };
                                    println!("{n},{horizon},{sources},{pattern},{family},{codec},{window},{repeat},{},{a},{b},{anchors},{payload_bytes}", repeat % 2);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn algebraic_profile_panel() {
    println!("atoms,family,active,degree,monomials,factors,pair_occurrences,higher_pair_occurrences,structural_pairs,contextual_pairs,constant_only_pairs");
    for n in [4, 8, 16, 32] {
        for family in 0..3 {
            let (anf, terms) = formula(n, family);
            let profile = anf.algebraic_profile();
            let support = terms.iter().fold(0_u64, |bits, &term| bits | term);
            assert_eq!(profile.support, support);
            assert_eq!(profile.monomial_count, terms.len());
            assert_eq!(
                profile.factor_occurrences,
                terms
                    .iter()
                    .map(|term| term.count_ones() as usize)
                    .sum::<usize>()
            );
            println!(
                "{n},{family},{},{},{},{},{},{},{},{},{}",
                profile.support.count_ones(),
                anf.degree().unwrap_or(0),
                profile.monomial_count,
                profile.factor_occurrences,
                profile.pair_occurrences,
                profile.higher_pair_occurrences,
                profile.structural_pairs,
                profile.contextual_pairs,
                profile.constant_only_pairs
            );
        }
    }
}

fn temporal_profile_panel() {
    println!("atoms,family,horizon,sources,pattern,codec,window,source,anchors,intervals,flips,max_flips,visits,affected,factors,pairs,profile_ns");
    for n in [4, 8, 16] {
        for family in 0..3 {
            let (anf, terms) = formula(n, family);
            let support = anf.support();
            for horizon in [16, 128] {
                for sources in [1, 8] {
                    for pattern in 0..3 {
                        let report = fixture(horizon, sources, pattern);
                        for (codec, encoded) in [
                            (1, CompactReport::encode(&report).unwrap()),
                            (2, CompactReport::encode_adaptive(&report).unwrap()),
                        ] {
                            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
                            for (window, lo, hi) in
                                [(0, 1, horizon - 3), (1, horizon - 6, horizon - 3)]
                            {
                                let start = Instant::now();
                                let profiles = black_box(
                                    index.temporal_dynamics_profiles(&anf, lo, hi).unwrap(),
                                );
                                let ns = start.elapsed().as_nanos();
                                assert_eq!(profiles.len(), sources);
                                for (source, p) in profiles.iter().enumerate() {
                                    let effect =
                                        report.effects.iter().find(|e| e.source == source).unwrap();
                                    let assignments: Vec<_> = (lo..=hi)
                                        .map(|depth| {
                                            anf.atoms().iter().enumerate().fold(
                                                0_u64,
                                                |bits, (i, atom)| {
                                                    let present = (atom.min_lag..=atom.max_lag)
                                                        .any(|lag| {
                                                            let step =
                                                                &effect.steps[depth + lag - 1];
                                                            match atom.target {
                                                                EffectTarget::Coordinate(c) => {
                                                                    step.changed.contains(&c)
                                                                }
                                                                EffectTarget::Readout => {
                                                                    step.readout_changed
                                                                }
                                                            }
                                                        });
                                                    bits | (u64::from(present) << i)
                                                },
                                            ) & support
                                        })
                                        .collect();
                                    assert_eq!(
                                        (
                                            p.source,
                                            p.lo,
                                            p.anchors,
                                            p.support,
                                            p.initial_assignment
                                        ),
                                        (source, lo, assignments.len(), support, assignments[0])
                                    );
                                    let mut intervals = 1;
                                    let mut flips = 0;
                                    let mut max_flips = 0;
                                    let mut visits = 0;
                                    let mut affected = 0;
                                    let mut factors = 0;
                                    let mut pairs = 0;
                                    for w in assignments.windows(2) {
                                        let delta = w[0] ^ w[1];
                                        let count = delta.count_ones() as usize;
                                        intervals += usize::from(delta != 0);
                                        flips += count;
                                        max_flips = max_flips.max(count);
                                        for &term in &terms {
                                            visits += (term & delta).count_ones() as usize;
                                            if term & delta != 0 {
                                                affected += 1;
                                                let degree = term.count_ones() as usize;
                                                factors += degree;
                                                pairs += degree * degree.saturating_sub(1) / 2;
                                            }
                                        }
                                    }
                                    assert_eq!(
                                        (
                                            p.intervals,
                                            p.atom_flips,
                                            p.max_simultaneous_flips,
                                            p.incident_term_visits,
                                            p.affected_terms,
                                            p.affected_factors,
                                            p.affected_pairs
                                        ),
                                        (
                                            intervals, flips, max_flips, visits, affected, factors,
                                            pairs
                                        )
                                    );
                                    for i in 0..n {
                                        let bit = 1_u64 << i;
                                        assert_eq!(
                                            p.per_atom_active_anchors[i],
                                            assignments.iter().filter(|&&a| a & bit != 0).count()
                                        );
                                        assert_eq!(
                                            p.per_atom_flips[i],
                                            assignments
                                                .windows(2)
                                                .filter(|w| (w[0] ^ w[1]) & bit != 0)
                                                .count()
                                        );
                                    }
                                    println!("{n},{family},{horizon},{sources},{pattern},{codec},{window},{source},{},{intervals},{flips},{max_flips},{visits},{affected},{factors},{pairs},{ns}", p.anchors);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

// BCD-68: native outputs, matched trials, fixed disjoint holdout grid.
// Time profiling independently: it is not free at dispatch time.
fn work_calibration_panel() {
    println!("split,atoms,family,horizon,sources,pattern,codec,window,repeat,first,profile_ns,bitset_ns,event_ns,report_bytes,anchors,gradient_words,hessian_factor_words,hessian_pair_words,hessian_summary_words,initial_terms,initial_factors,incidence_visits,affected_terms,affected_factors,pair_bound,row_observations");
    for (split, widths, horizons) in [(0, [4, 8, 16], [16, 128]), (1, [6, 12, 24], [32, 96])] {
        for n in widths {
            for family in 0..3 {
                let (anf, terms) = formula(n, family);
                let mut queries: Vec<_> = (0..n).map(|i| vec![i]).collect();
                queries.extend(pairs(n));
                for horizon in horizons {
                    for sources in [1, 8] {
                        for pattern in 0..3 {
                            let report = fixture(horizon, sources, pattern);
                            for (codec, encoded) in [
                                (1, CompactReport::encode(&report).unwrap()),
                                (2, CompactReport::encode_adaptive(&report).unwrap()),
                            ] {
                                let index = InverseIndex::new(encoded.as_bytes()).unwrap();
                                for (window, lo, hi) in
                                    [(0, 1, horizon - 3), (1, horizon - 6, horizon - 3)]
                                {
                                    let profile =
                                        || index.temporal_work_model(&anf, lo, hi).unwrap();
                                    let bitset = || {
                                        (
                                            index.temporal_sensitivities(&anf, lo, hi).unwrap(),
                                            index.temporal_hessians(&anf, lo, hi).unwrap(),
                                        )
                                    };
                                    let event = || {
                                        let result = index
                                            .temporal_differentials_pair_transitions(&anf, lo, hi)
                                            .unwrap();
                                        (result.sensitivities, result.hessians)
                                    };
                                    let model = profile();
                                    let expected = bitset();
                                    assert_eq!(event(), expected);
                                    let mut hits = sensitivity_summaries(n, expected.0.clone());
                                    hits.extend(summaries(n, expected.1.clone()));
                                    assert_eq!(
                                        hits,
                                        oracle(&report, &anf, &terms, &queries, lo, hi)
                                    );
                                    let mut features = [0_u64; 12];
                                    for w in &model.sources {
                                        for (total, value) in features.iter_mut().zip([
                                            w.anchors as u64,
                                            w.bitset_gradient_factor_words,
                                            w.bitset_hessian_factor_words,
                                            w.bitset_hessian_pair_words,
                                            w.bitset_hessian_summary_words,
                                            w.incremental_initial_terms,
                                            w.incremental_initial_factors,
                                            w.incremental_incidence_visits,
                                            w.incremental_affected_terms,
                                            w.incremental_affected_factors,
                                            w.incremental_pair_toggle_bound,
                                            w.incremental_row_observations,
                                        ]) {
                                            *total += value;
                                        }
                                    }
                                    let feature_csv = features
                                        .iter()
                                        .map(u64::to_string)
                                        .collect::<Vec<_>>()
                                        .join(",");
                                    for (repeat, order) in [
                                        [0, 1, 2],
                                        [1, 2, 0],
                                        [2, 0, 1],
                                        [0, 2, 1],
                                        [1, 0, 2],
                                        [2, 1, 0],
                                    ]
                                    .into_iter()
                                    .enumerate()
                                    {
                                        let mut ns = [0; 3];
                                        for arm in order {
                                            match arm {
                                                0 => {
                                                    let (t, result) = timed(profile);
                                                    ns[0] = t;
                                                    assert_eq!(result, model);
                                                }
                                                1 => {
                                                    let (t, result) = timed(bitset);
                                                    ns[1] = t;
                                                    assert_eq!(result, expected);
                                                }
                                                _ => {
                                                    let (t, result) = timed(event);
                                                    ns[2] = t;
                                                    assert_eq!(result, expected);
                                                }
                                            }
                                        }
                                        println!(
                                            "{split},{n},{family},{horizon},{sources},{pattern},{codec},{window},{repeat},{},{},{},{},{},{feature_csv}",
                                            order[0],
                                            ns[0],
                                            ns[1],
                                            ns[2],
                                            encoded.as_bytes().len()
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

// Third, previously unused grid. Policy coefficients are frozen on DEV.
fn static_selection_panel(policy_path: &str) {
    let raw = std::fs::read_to_string(policy_path).unwrap();
    let coefficients: Vec<f64> = raw.split_whitespace().map(|v| v.parse().unwrap()).collect();
    assert_eq!(coefficients.len(), 16);
    let policy = TemporalStaticPolicy {
        bitset: TemporalLinearCost {
            intercept_ns: coefficients[0],
            coefficients_ns: coefficients[1..8].try_into().unwrap(),
        },
        event: TemporalLinearCost {
            intercept_ns: coefficients[8],
            coefficients_ns: coefficients[9..16].try_into().unwrap(),
        },
        min_savings_ns: 0.0,
    };
    println!("atoms,family,horizon,sources,pattern,codec,window,repeat,first,selected_engine,bitset_ns,event_ns,selected_ns");
    for n in [5, 10, 20] {
        for family in 0..3 {
            let (anf, terms) = formula(n, family);
            let mut queries: Vec<_> = (0..n).map(|i| vec![i]).collect();
            queries.extend(pairs(n));
            for horizon in [24, 80] {
                for sources in [1, 8] {
                    for pattern in 0..3 {
                        let report = fixture(horizon, sources, pattern);
                        for (codec, encoded) in [
                            (1, CompactReport::encode(&report).unwrap()),
                            (2, CompactReport::encode_adaptive(&report).unwrap()),
                        ] {
                            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
                            for (window, lo, hi) in
                                [(0, 1, horizon - 3), (1, horizon - 6, horizon - 3)]
                            {
                                let bitset = || {
                                    (
                                        index.temporal_sensitivities(&anf, lo, hi).unwrap(),
                                        index.temporal_hessians(&anf, lo, hi).unwrap(),
                                    )
                                };
                                let event = || {
                                    let result = index
                                        .temporal_differentials_pair_transitions(&anf, lo, hi)
                                        .unwrap();
                                    (result.sensitivities, result.hessians)
                                };
                                let select = || {
                                    index
                                        .temporal_differentials_static(&anf, lo, hi, &policy)
                                        .unwrap()
                                };
                                let expected = bitset();
                                assert_eq!(event(), expected);
                                let mut hits = sensitivity_summaries(n, expected.0.clone());
                                hits.extend(summaries(n, expected.1.clone()));
                                assert_eq!(hits, oracle(&report, &anf, &terms, &queries, lo, hi));
                                let chosen = select().engine;
                                for (repeat, order) in [
                                    [0, 1, 2],
                                    [1, 2, 0],
                                    [2, 0, 1],
                                    [0, 2, 1],
                                    [1, 0, 2],
                                    [2, 1, 0],
                                ]
                                .into_iter()
                                .enumerate()
                                {
                                    let mut ns = [0; 3];
                                    for arm in order {
                                        match arm {
                                            0 => {
                                                let (t, result) = timed(bitset);
                                                ns[0] = t;
                                                assert_eq!(result, expected);
                                            }
                                            1 => {
                                                let (t, result) = timed(event);
                                                ns[1] = t;
                                                assert_eq!(result, expected);
                                            }
                                            _ => {
                                                let (t, result) = timed(select);
                                                ns[2] = t;
                                                assert_eq!(result.engine, chosen);
                                                assert_eq!(
                                                    (
                                                        result.result.sensitivities,
                                                        result.result.hessians
                                                    ),
                                                    expected
                                                );
                                            }
                                        }
                                    }
                                    let engine =
                                        usize::from(chosen == TemporalEngine::PairTransitions);
                                    println!(
                                        "{n},{family},{horizon},{sources},{pattern},{codec},{window},{repeat},{},{engine},{},{},{}",
                                        order[0], ns[0], ns[1], ns[2]
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

// Exact same initial states; only incidence/buffer allocation differs.
fn reset_panel() {
    println!("atoms,family,sources,repeat,first,fresh_ns,reused_ns");
    for n in [4, 8, 16, 32] {
        for family in 0..3 {
            let (anf, _) = formula(n, family);
            let mask = (1_u64 << n) - 1;
            for sources in [1, 8, 32, 64] {
                let assignments: Vec<_> = (0..sources)
                    .map(|i| match i % 4 {
                        0 => 0,
                        1 => mask,
                        _ => (i as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) & mask,
                    })
                    .collect();
                let mut check = IncrementalDifferential::new(&anf, assignments[0]).unwrap();
                for &assignment in &assignments {
                    check.reset(assignment).unwrap();
                    let fresh = IncrementalDifferential::new(&anf, assignment).unwrap();
                    assert_eq!(check.gradient(), fresh.gradient());
                    assert_eq!(check.hessian_rows(), fresh.hessian_rows());
                }
                let fresh = || {
                    for &assignment in black_box(&assignments) {
                        let engine = IncrementalDifferential::new(&anf, assignment).unwrap();
                        black_box((engine.gradient(), engine.hessian_rows()));
                    }
                };
                let reused = || {
                    let mut inputs = black_box(&assignments).iter().copied();
                    let mut engine =
                        IncrementalDifferential::new(&anf, inputs.next().unwrap()).unwrap();
                    black_box((engine.gradient(), engine.hessian_rows()));
                    for assignment in inputs {
                        engine.reset(assignment).unwrap();
                        black_box((engine.gradient(), engine.hessian_rows()));
                    }
                };
                for repeat in 0..6 {
                    let (fresh_ns, reused_ns) = if repeat % 2 == 0 {
                        (timed(fresh).0, timed(reused).0)
                    } else {
                        let b = timed(reused).0;
                        (timed(fresh).0, b)
                    };
                    println!(
                        "{n},{family},{sources},{repeat},{},{fresh_ns},{reused_ns}",
                        repeat % 2
                    );
                }
            }
        }
    }
}

fn joint_bitset_panel() {
    println!("atoms,family,horizon,sources,pattern,codec,window,repeat,first,bitset_ns,event_ns,joint_ns");
    for n in [5, 10, 20] {
        for family in 0..3 {
            let (anf, terms) = formula(n, family);
            let mut queries: Vec<_> = (0..n).map(|i| vec![i]).collect();
            queries.extend(pairs(n));
            for horizon in [24, 80] {
                for sources in [1, 8] {
                    for pattern in 0..3 {
                        let report = fixture(horizon, sources, pattern);
                        for (codec, encoded) in [
                            (1, CompactReport::encode(&report).unwrap()),
                            (2, CompactReport::encode_adaptive(&report).unwrap()),
                        ] {
                            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
                            for (window, lo, hi) in
                                [(0, 1, horizon - 3), (1, horizon - 6, horizon - 3)]
                            {
                                let bitset = || {
                                    (
                                        index.temporal_sensitivities(&anf, lo, hi).unwrap(),
                                        index.temporal_hessians(&anf, lo, hi).unwrap(),
                                    )
                                };
                                let event = || {
                                    let result = index
                                        .temporal_differentials_pair_transitions(&anf, lo, hi)
                                        .unwrap();
                                    (result.sensitivities, result.hessians)
                                };
                                let joint = || {
                                    index
                                        .temporal_differentials_joint_bitset(&anf, lo, hi)
                                        .unwrap()
                                };
                                let expected = bitset();
                                assert_eq!(event(), expected);
                                let mut hits = sensitivity_summaries(n, expected.0.clone());
                                hits.extend(summaries(n, expected.1.clone()));
                                assert_eq!(hits, oracle(&report, &anf, &terms, &queries, lo, hi));
                                for (repeat, order) in [
                                    [0, 1, 2],
                                    [1, 2, 0],
                                    [2, 0, 1],
                                    [0, 2, 1],
                                    [1, 0, 2],
                                    [2, 1, 0],
                                ]
                                .into_iter()
                                .enumerate()
                                {
                                    let mut ns = [0; 3];
                                    for arm in order {
                                        match arm {
                                            0 => {
                                                let (t, result) = timed(bitset);
                                                ns[0] = t;
                                                assert_eq!(result, expected);
                                            }
                                            1 => {
                                                let (t, result) = timed(event);
                                                ns[1] = t;
                                                assert_eq!(result, expected);
                                            }
                                            _ => {
                                                let (t, result) = timed(joint);
                                                ns[2] = t;
                                                assert_eq!(
                                                    (result.sensitivities, result.hessians),
                                                    expected
                                                );
                                            }
                                        }
                                    }
                                    println!(
                                        "{n},{family},{horizon},{sources},{pattern},{codec},{window},{repeat},{},{},{},{}",
                                        order[0], ns[0], ns[1], ns[2]
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn fused_bitset_panel() {
    println!(
        "atoms,family,horizon,sources,pattern,codec,window,repeat,first,joint_ns,event_ns,fused_ns"
    );
    for n in [5, 10, 20] {
        for family in 0..3 {
            let (anf, terms) = formula(n, family);
            let mut queries: Vec<_> = (0..n).map(|i| vec![i]).collect();
            queries.extend(pairs(n));
            for horizon in [24, 80] {
                for sources in [1, 8] {
                    for pattern in 0..3 {
                        let report = fixture(horizon, sources, pattern);
                        for (codec, encoded) in [
                            (1, CompactReport::encode(&report).unwrap()),
                            (2, CompactReport::encode_adaptive(&report).unwrap()),
                        ] {
                            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
                            for (window, lo, hi) in
                                [(0, 1, horizon - 3), (1, horizon - 6, horizon - 3)]
                            {
                                let separate = || {
                                    (
                                        index.temporal_sensitivities(&anf, lo, hi).unwrap(),
                                        index.temporal_hessians(&anf, lo, hi).unwrap(),
                                    )
                                };
                                let event = || {
                                    let result = index
                                        .temporal_differentials_pair_transitions(&anf, lo, hi)
                                        .unwrap();
                                    (result.sensitivities, result.hessians)
                                };
                                let fused = || {
                                    index
                                        .temporal_differentials_fused_bitset(&anf, lo, hi)
                                        .unwrap()
                                };
                                let joint = || {
                                    let result = index
                                        .temporal_differentials_joint_bitset(&anf, lo, hi)
                                        .unwrap();
                                    (result.sensitivities, result.hessians)
                                };
                                let expected = separate();
                                assert_eq!(joint(), expected);
                                assert_eq!(event(), expected);
                                let mut hits = sensitivity_summaries(n, expected.0.clone());
                                hits.extend(summaries(n, expected.1.clone()));
                                assert_eq!(hits, oracle(&report, &anf, &terms, &queries, lo, hi));
                                for (repeat, order) in [
                                    [0, 1, 2],
                                    [1, 2, 0],
                                    [2, 0, 1],
                                    [0, 2, 1],
                                    [1, 0, 2],
                                    [2, 1, 0],
                                ]
                                .into_iter()
                                .enumerate()
                                {
                                    let mut ns = [0; 3];
                                    for arm in order {
                                        match arm {
                                            0 => {
                                                let (t, result) = timed(joint);
                                                ns[0] = t;
                                                assert_eq!(result, expected);
                                            }
                                            1 => {
                                                let (t, result) = timed(event);
                                                ns[1] = t;
                                                assert_eq!(result, expected);
                                            }
                                            _ => {
                                                let (t, result) = timed(fused);
                                                ns[2] = t;
                                                assert_eq!(
                                                    (result.sensitivities, result.hessians),
                                                    expected
                                                );
                                            }
                                        }
                                    }
                                    println!(
                                        "{n},{family},{horizon},{sources},{pattern},{codec},{window},{repeat},{},{},{},{}",
                                        order[0], ns[0], ns[1], ns[2]
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn zero_mask_panel() {
    println!(
        "atoms,family,horizon,sources,pattern,codec,window,repeat,first,fused_ns,event_ns,zero_ns"
    );
    for n in [5, 10, 20] {
        for family in 0..3 {
            let (anf, terms) = formula(n, family);
            let mut queries: Vec<_> = (0..n).map(|i| vec![i]).collect();
            queries.extend(pairs(n));
            for horizon in [24, 80] {
                for sources in [1, 8] {
                    for pattern in 0..3 {
                        let report = fixture(horizon, sources, pattern);
                        for (codec, encoded) in [
                            (1, CompactReport::encode(&report).unwrap()),
                            (2, CompactReport::encode_adaptive(&report).unwrap()),
                        ] {
                            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
                            for (window, lo, hi) in
                                [(0, 1, horizon - 3), (1, horizon - 6, horizon - 3)]
                            {
                                let separate = || {
                                    (
                                        index.temporal_sensitivities(&anf, lo, hi).unwrap(),
                                        index.temporal_hessians(&anf, lo, hi).unwrap(),
                                    )
                                };
                                let event = || {
                                    let result = index
                                        .temporal_differentials_pair_transitions(&anf, lo, hi)
                                        .unwrap();
                                    (result.sensitivities, result.hessians)
                                };
                                let zero = || {
                                    index
                                        .temporal_differentials_zero_mask_bitset(&anf, lo, hi)
                                        .unwrap()
                                };
                                let fused = || {
                                    let result = index
                                        .temporal_differentials_fused_bitset(&anf, lo, hi)
                                        .unwrap();
                                    (result.sensitivities, result.hessians)
                                };
                                let expected = separate();
                                assert_eq!(fused(), expected);
                                assert_eq!(event(), expected);
                                let mut hits = sensitivity_summaries(n, expected.0.clone());
                                hits.extend(summaries(n, expected.1.clone()));
                                assert_eq!(hits, oracle(&report, &anf, &terms, &queries, lo, hi));
                                for (repeat, order) in [
                                    [0, 1, 2],
                                    [1, 2, 0],
                                    [2, 0, 1],
                                    [0, 2, 1],
                                    [1, 0, 2],
                                    [2, 1, 0],
                                ]
                                .into_iter()
                                .enumerate()
                                {
                                    let mut ns = [0; 3];
                                    for arm in order {
                                        match arm {
                                            0 => {
                                                let (t, result) = timed(fused);
                                                ns[0] = t;
                                                assert_eq!(result, expected);
                                            }
                                            1 => {
                                                let (t, result) = timed(event);
                                                ns[1] = t;
                                                assert_eq!(result, expected);
                                            }
                                            _ => {
                                                let (t, result) = timed(zero);
                                                ns[2] = t;
                                                assert_eq!(
                                                    (result.sensitivities, result.hessians),
                                                    expected
                                                );
                                            }
                                        }
                                    }
                                    println!(
                                        "{n},{family},{horizon},{sources},{pattern},{codec},{window},{repeat},{},{},{},{}",
                                        order[0], ns[0], ns[1], ns[2]
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn word_local_panel() {
    println!(
        "atoms,family,horizon,sources,pattern,codec,window,repeat,first,zero_ns,event_ns,word_ns"
    );
    for n in [5, 10, 20] {
        for family in 0..3 {
            let (anf, terms) = formula(n, family);
            let mut queries: Vec<_> = (0..n).map(|i| vec![i]).collect();
            queries.extend(pairs(n));
            for horizon in [24, 80, 192] {
                for sources in [1, 8] {
                    for pattern in 0..3 {
                        let report = fixture(horizon, sources, pattern);
                        for (codec, encoded) in [
                            (1, CompactReport::encode(&report).unwrap()),
                            (2, CompactReport::encode_adaptive(&report).unwrap()),
                        ] {
                            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
                            for (window, lo, hi) in
                                [(0, 1, horizon - 3), (1, horizon - 6, horizon - 3)]
                            {
                                let separate = || {
                                    (
                                        index.temporal_sensitivities(&anf, lo, hi).unwrap(),
                                        index.temporal_hessians(&anf, lo, hi).unwrap(),
                                    )
                                };
                                let event = || {
                                    let result = index
                                        .temporal_differentials_pair_transitions(&anf, lo, hi)
                                        .unwrap();
                                    (result.sensitivities, result.hessians)
                                };
                                let word = || {
                                    index
                                        .temporal_differentials_word_local_bitset(&anf, lo, hi)
                                        .unwrap()
                                };
                                let zero = || {
                                    let result = index
                                        .temporal_differentials_zero_mask_bitset(&anf, lo, hi)
                                        .unwrap();
                                    (result.sensitivities, result.hessians)
                                };
                                let expected = separate();
                                assert_eq!(zero(), expected);
                                assert_eq!(event(), expected);
                                let mut hits = sensitivity_summaries(n, expected.0.clone());
                                hits.extend(summaries(n, expected.1.clone()));
                                assert_eq!(hits, oracle(&report, &anf, &terms, &queries, lo, hi));
                                for (repeat, order) in [
                                    [0, 1, 2],
                                    [1, 2, 0],
                                    [2, 0, 1],
                                    [0, 2, 1],
                                    [1, 0, 2],
                                    [2, 1, 0],
                                ]
                                .into_iter()
                                .enumerate()
                                {
                                    let mut ns = [0; 3];
                                    for arm in order {
                                        match arm {
                                            0 => {
                                                let (t, result) = timed(zero);
                                                ns[0] = t;
                                                assert_eq!(result, expected);
                                            }
                                            1 => {
                                                let (t, result) = timed(event);
                                                ns[1] = t;
                                                assert_eq!(result, expected);
                                            }
                                            _ => {
                                                let (t, result) = timed(word);
                                                ns[2] = t;
                                                assert_eq!(
                                                    (result.sensitivities, result.hessians),
                                                    expected
                                                );
                                            }
                                        }
                                    }
                                    println!(
                                        "{n},{family},{horizon},{sources},{pattern},{codec},{window},{repeat},{},{},{},{}",
                                        order[0], ns[0], ns[1], ns[2]
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn population_panel() {
    println!(
        "atoms,family,horizon,sources,pattern,codec,window,repeat,first,word_ns,event_ns,pop_ns"
    );
    for n in [5, 10, 20] {
        for family in 0..3 {
            let (anf, terms) = formula(n, family);
            let mut queries: Vec<_> = (0..n).map(|i| vec![i]).collect();
            queries.extend(pairs(n));
            for horizon in [24, 80, 192] {
                for sources in [1, 8] {
                    for pattern in 0..3 {
                        let report = fixture(horizon, sources, pattern);
                        for (codec, encoded) in [
                            (1, CompactReport::encode(&report).unwrap()),
                            (2, CompactReport::encode_adaptive(&report).unwrap()),
                        ] {
                            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
                            for (window, lo, hi) in
                                [(0, 1, horizon - 3), (1, horizon - 6, horizon - 3)]
                            {
                                let separate = || {
                                    (
                                        index.temporal_sensitivities(&anf, lo, hi).unwrap(),
                                        index.temporal_hessians(&anf, lo, hi).unwrap(),
                                    )
                                };
                                let event = || {
                                    let result = index
                                        .temporal_differentials_pair_transitions(&anf, lo, hi)
                                        .unwrap();
                                    (result.sensitivities, result.hessians)
                                };
                                let pop = || {
                                    index
                                        .temporal_differentials_population_bitset(&anf, lo, hi)
                                        .unwrap()
                                };
                                let word = || {
                                    let result = index
                                        .temporal_differentials_word_local_bitset(&anf, lo, hi)
                                        .unwrap();
                                    (result.sensitivities, result.hessians)
                                };
                                let expected = separate();
                                assert_eq!(word(), expected);
                                assert_eq!(event(), expected);
                                let mut hits = sensitivity_summaries(n, expected.0.clone());
                                hits.extend(summaries(n, expected.1.clone()));
                                assert_eq!(hits, oracle(&report, &anf, &terms, &queries, lo, hi));
                                for (repeat, order) in [
                                    [0, 1, 2],
                                    [1, 2, 0],
                                    [2, 0, 1],
                                    [0, 2, 1],
                                    [1, 0, 2],
                                    [2, 1, 0],
                                ]
                                .into_iter()
                                .enumerate()
                                {
                                    let mut ns = [0; 3];
                                    for arm in order {
                                        match arm {
                                            0 => {
                                                let (t, result) = timed(word);
                                                ns[0] = t;
                                                assert_eq!(result, expected);
                                            }
                                            1 => {
                                                let (t, result) = timed(event);
                                                ns[1] = t;
                                                assert_eq!(result, expected);
                                            }
                                            _ => {
                                                let (t, result) = timed(pop);
                                                ns[2] = t;
                                                assert_eq!(
                                                    (result.sensitivities, result.hessians),
                                                    expected
                                                );
                                            }
                                        }
                                    }
                                    println!(
                                        "{n},{family},{horizon},{sources},{pattern},{codec},{window},{repeat},{},{},{},{}",
                                        order[0], ns[0], ns[1], ns[2]
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

// Train and confirmation are separate processes; the latter reads a
// frozen policy and never contributes timing data to its coefficients.
fn multi_backend_panel(policy_path: Option<&str>) {
    use sml_core::boolean_causal_compact::{TemporalMultiEngine, TemporalMultiPolicy};
    let policy = policy_path.map(|path| {
        let raw = std::fs::read_to_string(path).unwrap();
        let values: Vec<f64> = raw.split_whitespace().map(|v| v.parse().unwrap()).collect();
        assert_eq!(values.len(), 27);
        TemporalMultiPolicy {
            costs: core::array::from_fn(|i| TemporalLinearCost {
                intercept_ns: values[9 * i],
                coefficients_ns: values[9 * i + 1..9 * i + 9].try_into().unwrap(),
            }),
            min_savings_ns: 0.0,
        }
    });
    let (widths, horizons) = if policy.is_some() {
        ([7, 14, 21], [48, 144, 224])
    } else {
        ([4, 8, 16], [16, 64, 128])
    };
    println!("atoms,family,horizon,sources,pattern,codec,window,repeat,first,report_bytes,anchors,initial_terms,initial_factors,hessian_pair_words,active_words,word_ns,pop_ns,event_ns,selected_ns,engine");
    for n in widths {
        for family in 0..3 {
            let (anf, terms) = formula(n, family);
            let mut queries: Vec<_> = (0..n).map(|i| vec![i]).collect();
            queries.extend(pairs(n));
            for horizon in horizons {
                for sources in [1, 8] {
                    for pattern in 0..3 {
                        let report = fixture(horizon, sources, pattern);
                        for (codec, encoded) in [
                            (1, CompactReport::encode(&report).unwrap()),
                            (2, CompactReport::encode_adaptive(&report).unwrap()),
                        ] {
                            let index = InverseIndex::new(encoded.as_bytes()).unwrap();
                            for (window, lo, hi) in
                                [(0, 1, horizon - 3), (1, horizon - 6, horizon - 3)]
                            {
                                let features = index.temporal_multi_features(&anf, lo, hi).unwrap();
                                let expected = index
                                    .temporal_differentials_joint_bitset(&anf, lo, hi)
                                    .unwrap();
                                let mut hits =
                                    sensitivity_summaries(n, expected.sensitivities.clone());
                                hits.extend(summaries(n, expected.hessians.clone()));
                                assert_eq!(hits, oracle(&report, &anf, &terms, &queries, lo, hi));
                                let arms = if policy.is_some() { 4 } else { 3 };
                                for repeat in 0..2 * arms {
                                    let mut ns = [0; 4];
                                    let mut engine = 3;
                                    for k in 0..arms {
                                        // Each arm occupies each position twice.
                                        let arm = if repeat < arms {
                                            (repeat + k) % arms
                                        } else {
                                            (repeat - arms + arms - k) % arms
                                        };
                                        let (t, result) = timed(|| match arm {
                                            0 => index
                                                .temporal_differentials_word_local_bitset(
                                                    &anf, lo, hi,
                                                )
                                                .unwrap(),
                                            1 => index
                                                .temporal_differentials_population_bitset(
                                                    &anf, lo, hi,
                                                )
                                                .unwrap(),
                                            2 => index
                                                .temporal_differentials_pair_transitions(
                                                    &anf, lo, hi,
                                                )
                                                .unwrap(),
                                            _ => {
                                                let selected = index
                                                    .temporal_differentials_multi(
                                                        &anf,
                                                        lo,
                                                        hi,
                                                        policy.as_ref().unwrap(),
                                                    )
                                                    .unwrap();
                                                engine = match selected.engine {
                                                    TemporalMultiEngine::WordLocal => 0,
                                                    TemporalMultiEngine::Population => 1,
                                                    TemporalMultiEngine::PairTransitions => 2,
                                                };
                                                selected.result
                                            }
                                        });
                                        ns[arm] = t;
                                        assert_eq!(result, expected);
                                    }
                                    println!(
                                        "{n},{family},{horizon},{sources},{pattern},{codec},{window},{repeat},{},{},{},{},{},{},{},{},{},{},{},{engine}",
                                        repeat % arms, features[1], features[2], features[4],
                                        features[5], features[6], features[7], ns[0], ns[1],
                                        ns[2], ns[3]
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--multi-backend") {
        let path = std::env::args().nth(2);
        multi_backend_panel(path.as_deref());
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--population") {
        population_panel();
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--word-local") {
        word_local_panel();
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--zero-mask") {
        zero_mask_panel();
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--fused-bitset") {
        fused_bitset_panel();
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--joint-bitset") {
        joint_bitset_panel();
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--reset-panel") {
        reset_panel();
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--static-selection") {
        static_selection_panel(&std::env::args().nth(2).expect("policy path"));
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--work-calibration") {
        work_calibration_panel();
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--temporal-profile") {
        temporal_profile_panel();
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--algebraic-profile") {
        algebraic_profile_panel();
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--gradient-consumption") {
        gradient_consumption_panel();
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--adaptive-gradient") {
        gradient_runs_panel(true);
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--gradient-runs") {
        gradient_runs_panel(false);
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--pair-transitions") {
        incremental_panel(7);
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--streamed-events") {
        incremental_panel(6);
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--events") {
        incremental_panel(5);
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--stable-intervals") {
        incremental_panel(4);
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--incremental") {
        incremental_panel(3);
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--workspace") {
        workspace_panel();
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("--prepared") {
        prepared_panel();
        return;
    }
    println!("atoms,horizon,sources,pattern,family,codec,window,order,repeat,first,independent_ns,shared_ns,queries,hits,report_bytes");
    for n in [4, 8, 16] {
        for family in 0..2 {
            let (anf, terms) = formula(n, family);
            for horizon in [16, 128] {
                for sources in [1, 8] {
                    for pattern in 0..3 {
                        let report = fixture(horizon, sources, pattern);
                        for (codec, compact) in [
                            (1, CompactReport::encode(&report).unwrap()),
                            (2, CompactReport::encode_adaptive(&report).unwrap()),
                        ] {
                            let index = InverseIndex::new(compact.as_bytes()).unwrap();
                            for (window, lo, hi) in
                                [(0, 1, horizon - 3), (1, horizon - 6, horizon - 3)]
                            {
                                for order in [1, 2] {
                                    let queries = if order == 1 {
                                        (0..n).map(|i| vec![i]).collect()
                                    } else {
                                        pairs(n)
                                    };
                                    let derivatives: Vec<_> = queries
                                        .iter()
                                        .map(|q| anf.derivative(q).unwrap())
                                        .collect();
                                    let expected = oracle(&report, &anf, &terms, &queries, lo, hi);
                                    let shared = || {
                                        if order == 1 {
                                            shared_first(&index, &anf, lo, hi)
                                        } else {
                                            shared_second(&index, &anf, lo, hi)
                                        }
                                    };
                                    let separate = || independent(&index, &derivatives, lo, hi);
                                    assert_eq!(shared(), expected);
                                    assert_eq!(separate(), expected);
                                    let hits: usize = expected.iter().map(Vec::len).sum();
                                    for repeat in 0..3 {
                                        let (a, ar, b, br) = if repeat % 2 == 0 {
                                            let (a, ar) = timed(separate);
                                            let (b, br) = timed(shared);
                                            (a, ar, b, br)
                                        } else {
                                            let (b, br) = timed(shared);
                                            let (a, ar) = timed(separate);
                                            (a, ar, b, br)
                                        };
                                        assert_eq!(ar, expected);
                                        assert_eq!(br, expected);
                                        let first = if repeat % 2 == 0 {
                                            "independent"
                                        } else {
                                            "shared"
                                        };
                                        println!("{n},{horizon},{sources},{pattern},{family},{codec},{window},{order},{repeat},{first},{a},{b},{},{hits},{}",
                                            queries.len(), compact.as_bytes().len());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
