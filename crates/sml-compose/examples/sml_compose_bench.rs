//! CSL-1 benchmark: representations at equal TRAIN budget, scored on
//! disjoint DEV / TEST / out-of-domain TEST against direct oracles.
//!
//! Usage: `cargo run --release -p sml-compose --example sml_compose_bench [quick]`
//! Prints Markdown tables. No TEST row is ever seen by a learner or by the
//! representation choice; DEV is only reported.

use std::time::Instant;

use sml_compose::data::{sample_disjoint, Dataset, Dist};
use sml_compose::learn::compose::{Compose, ComposeConfig};
use sml_compose::learn::flat::{DenseAnf, SparseAnf};
use sml_compose::learn::junta::JuntaLut;
use sml_compose::learn::{portfolio, Budget, FitContext, Library, Model, StructureLearner};
use sml_compose::tasks::{self, Task};
use sml_core::circuit::{CircuitNodeSpec, CircuitSample, LatentBooleanCircuit, SignalRef};
use sml_core::train::GateTrainingConfig;

struct Row {
    task: String,
    learner: String,
    train: usize,
    fitted: usize,
    seeds: usize,
    dev: f64,
    test: f64,
    ood: f64,
    exact: usize,
    gates: f64,
    ops2: f64,
    depth: f64,
    bits: f64,
    bytes: f64,
    learn_ms: f64,
    ns_row: f64,
}

/// Portfolio wrapped as a learner so that it is measured like the others.
struct Portfolio<'a> {
    members: Vec<&'a dyn StructureLearner>,
    budget: Budget,
}

impl StructureLearner for Portfolio<'_> {
    fn name(&self) -> String {
        "portfolio".into()
    }

    fn fit(&self, data: &Dataset, ctx: &FitContext) -> Option<Model> {
        let min = if ctx.noise > 0.0 {
            1.0 - 2.0 * ctx.noise
        } else {
            1.0
        };
        let sel = portfolio(&self.members, data, ctx, &self.budget, 5, min);
        sel.chosen.map(|mut m| {
            m.learner = format!("portfolio:{}", m.learner);
            m
        })
    }
}

/// Gradient-trained two-input gate network with fixed random wiring (the
/// existing `sml_core::circuit` engine, kept as the binary-gate witness).
struct LatentGates {
    gates: usize,
    epochs: u32,
}

impl StructureLearner for LatentGates {
    fn name(&self) -> String {
        format!("latent-gates-g{}", self.gates)
    }

    fn fit(&self, data: &Dataset, ctx: &FitContext) -> Option<Model> {
        let n = data.inputs() as usize;
        let mut rng = sml_compose::data::Rng::new(ctx.seed ^ 0xC1C);
        let specs: Vec<CircuitNodeSpec> = (0..self.gates)
            .map(|g| {
                let mut s = || {
                    let k = rng.below((n + g) as u64) as usize;
                    if k < n {
                        SignalRef::Input(k as u16)
                    } else {
                        SignalRef::Gate((k - n) as u16)
                    }
                };
                CircuitNodeSpec {
                    left: s(),
                    right: s(),
                }
            })
            .collect();
        let samples: Vec<CircuitSample> = (0..data.len())
            .map(|r| CircuitSample {
                inputs: (0..n).map(|i| data.xs()[r] >> i & 1 == 1).collect(),
                target: data.y().get(r),
            })
            .collect();
        let out = SignalRef::Gate(self.gates as u16 - 1);
        let mut circuit = LatentBooleanCircuit::new(n, specs.clone(), out).ok()?;
        circuit
            .train(
                &samples,
                GateTrainingConfig {
                    epochs: self.epochs,
                    ..GateTrainingConfig::default()
                },
            )
            .ok()?;
        let tables = circuit.hard_tables().ok()?;
        let mut net = sml_compose::net::Net::new(data.inputs());
        let mut ids = Vec::new();
        for (spec, t) in specs.iter().zip(tables) {
            let sig = |s: SignalRef, net: &mut sml_compose::net::Net, ids: &Vec<u32>| match s {
                SignalRef::Input(i) => net.var(i as u8),
                SignalRef::Gate(g) => ids[g as usize],
            };
            let a = sig(spec.left, &mut net, &ids);
            let b = sig(spec.right, &mut net, &ids);
            ids.push(net.lut(vec![a, b], vec![u64::from(t.code())]));
        }
        Some(Model::new(self.name(), &net, *ids.last()?))
    }
}

#[allow(clippy::too_many_arguments)]
fn run(
    task_name: &str,
    task: &Task,
    n: u8,
    learner: &dyn StructureLearner,
    train: usize,
    seeds: &[u64],
    noise: f64,
    library: Option<&Library>,
) -> Row {
    let mut r = Row {
        task: task_name.into(),
        learner: learner.name(),
        train,
        fitted: 0,
        seeds: seeds.len(),
        dev: 0.0,
        test: 0.0,
        ood: 0.0,
        exact: 0,
        gates: 0.0,
        ops2: 0.0,
        depth: 0.0,
        bits: 0.0,
        bytes: 0.0,
        learn_ms: 0.0,
        ns_row: 0.0,
    };
    let mut chosen = Vec::new();
    for &seed in seeds {
        let sets = sample_disjoint(
            n,
            &if n > 12 {
                [
                    (train, Dist::Uniform),
                    (512, Dist::Uniform),
                    (4096, Dist::Uniform),
                    (1024, Dist::Biased(0.2)),
                ]
            } else {
                [
                    (train, Dist::Uniform),
                    (256, Dist::Uniform),
                    (1536, Dist::Uniform),
                    (512, Dist::Biased(0.2)),
                ]
            },
            seed.wrapping_mul(0x9E37) ^ u64::from(n),
        );
        let oracle = |x| task.label(x);
        let tr = Dataset::labelled(n, sets[0].clone(), oracle);
        let tr = if noise > 0.0 {
            tr.with_label_noise(noise, seed)
        } else {
            tr
        };
        let dev = Dataset::labelled(n, sets[1].clone(), oracle);
        let test = Dataset::labelled(n, sets[2].clone(), oracle);
        let ood = Dataset::labelled(n, sets[3].clone(), oracle);
        let mut ctx = FitContext::exact(n);
        ctx.seed = seed;
        if noise > 0.0 {
            ctx.noise = 2.0 * noise;
        }
        if let Some(lib) = library {
            ctx.library = lib.clone();
        }
        let t0 = Instant::now();
        let model = learner.fit(&tr, &ctx);
        r.learn_ms += t0.elapsed().as_secs_f64() * 1e3;
        let Some(m) = model else { continue };
        r.fitted += 1;
        let (d, t, o) = (m.accuracy(&dev), m.accuracy(&test), m.accuracy(&ood));
        r.dev += d;
        r.test += t;
        r.ood += o;
        if t == 1.0 && o == 1.0 {
            r.exact += 1;
        }
        let c = m.cost();
        r.gates += c.gates as f64;
        r.ops2 += c.ops2 as f64;
        r.depth += f64::from(c.depth);
        r.bits += c.logical_bits as f64;
        r.bytes += c.bytes as f64;
        let reps = 20;
        let t1 = Instant::now();
        for _ in 0..reps {
            std::hint::black_box(m.predict(&test));
        }
        r.ns_row += t1.elapsed().as_secs_f64() * 1e9 / (reps * test.len()) as f64;
        chosen.push(m.learner.clone());
    }
    let k = r.fitted.max(1) as f64;
    for v in [
        &mut r.dev,
        &mut r.test,
        &mut r.ood,
        &mut r.gates,
        &mut r.ops2,
        &mut r.depth,
        &mut r.bits,
        &mut r.bytes,
        &mut r.ns_row,
    ] {
        *v /= k;
    }
    r.learn_ms /= seeds.len() as f64;
    if learner.name() == "portfolio" && !chosen.is_empty() {
        chosen.sort();
        chosen.dedup();
        r.learner = chosen.join(" + ");
    }
    r
}

fn header() {
    println!("| task | learner | TRAIN | fitted | exact TEST+OOD | DEV | TEST | OOD | gates | ops2 | depth | logical bits | bytes | learn ms | ns/row |");
    println!("|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|");
}

fn print(r: &Row) {
    let f = |v: f64| {
        if r.fitted == 0 {
            "-".to_string()
        } else {
            format!("{v:.4}")
        }
    };
    let g = |v: f64| {
        if r.fitted == 0 {
            "-".to_string()
        } else {
            format!("{v:.0}")
        }
    };
    println!(
        "| {} | {} | {} | {}/{} | {}/{} | {} | {} | {} | {} | {} | {} | {} | {} | {:.1} | {} |",
        r.task,
        r.learner,
        r.train,
        r.fitted,
        r.seeds,
        r.exact,
        r.seeds,
        f(r.dev),
        f(r.test),
        f(r.ood),
        g(r.gates),
        g(r.ops2),
        g(r.depth),
        g(r.bits),
        g(r.bytes),
        r.learn_ms,
        if r.fitted == 0 {
            "-".into()
        } else {
            format!("{:.2}", r.ns_row)
        }
    );
}

fn main() {
    let quick = std::env::args().any(|a| a == "quick");
    let seeds: Vec<u64> = if quick {
        vec![1, 2]
    } else {
        vec![1, 2, 3, 4, 5]
    };
    let n = 24u8;
    let suite: Vec<(&str, Task)> = vec![
        ("parity-12", tasks::random_parity(n, 12, 101)),
        ("sparse-anf-6t-d4", tasks::random_sparse_anf(n, 6, 4, 102)),
        (
            "prod-parities-3x3",
            tasks::product_of_parities(n, 3, 3, 103),
        ),
        (
            "prod-parities-4x4",
            tasks::product_of_parities(n, 4, 4, 104),
        ),
        ("sum-2-products", tasks::sum_of_two_products(n, 105)),
        ("masked-ip-3+8", tasks::masked_inner_product(n, 3, 8, 106)),
        (
            "majority-3-parities-w3",
            tasks::majority_of_parities(n, 3, 107),
        ),
        ("random-junta-6", tasks::random_junta(n, 6, 108)),
    ];
    let dense: Vec<DenseAnf> = (1..=3).map(|degree| DenseAnf { degree }).collect();
    let sparse: Vec<SparseAnf> = (2..=4).map(|degree| SparseAnf { degree }).collect();
    let lut = JuntaLut { k: 8 };
    let compose = Compose::default();
    let nofactor = Compose {
        cfg: ComposeConfig {
            use_factors: false,
            ..ComposeConfig::default()
        },
    };
    let nosplit = Compose {
        cfg: ComposeConfig {
            use_splits: false,
            ..ComposeConfig::default()
        },
    };
    let mut members: Vec<&dyn StructureLearner> = Vec::new();
    for d in &dense {
        members.push(d);
    }
    for s in &sparse {
        members.push(s);
    }
    members.push(&lut);
    members.push(&compose);
    let port = Portfolio {
        members: members.clone(),
        budget: Budget::default(),
    };
    let mut all: Vec<&dyn StructureLearner> = members.clone();
    all.push(&nofactor);
    all.push(&nosplit);
    all.push(&port);
    let sizes: &[usize] = if quick {
        &[256, 1024]
    } else {
        &[128, 256, 512, 1024, 2048, 4096]
    };

    let only = std::env::var("CSL_TASK").ok();
    let suite: Vec<(&str, Task)> = suite
        .into_iter()
        .filter(|(nm, _)| only.as_deref().is_none_or(|o| nm.contains(o)))
        .collect();
    println!("# CSL-1 results (n = {n}, seeds = {})\n", seeds.len());
    println!("## A. Exact labels\n");
    header();
    for (name, task) in &suite {
        for &train in sizes {
            for l in &all {
                print(&run(name, task, n, *l, train, &seeds, 0.0, None));
            }
        }
    }

    println!("\n## B. TRAIN label noise 3 % (DEV/TEST clean, tolerance 6 %)\n");
    header();
    for (name, task) in suite
        .iter()
        .filter(|(nm, _)| ["parity-12", "prod-parities-3x3", "masked-ip-3+8"].contains(nm))
    {
        for &train in &[1024usize, 4096] {
            for l in [
                &dense[0] as &dyn StructureLearner,
                &dense[1],
                &lut,
                &compose,
            ] {
                print(&run(name, task, n, l, train, &seeds, 0.03, None));
            }
        }
    }

    println!("\n## C. Budgeted choice (logical-bit ceiling)\n");
    header();
    for cap in [256u64, 1024, 4096] {
        let p = Portfolio {
            members: members.clone(),
            budget: Budget {
                max_logical_bits: Some(cap),
                ..Budget::default()
            },
        };
        for (name, task) in &suite {
            let mut r = run(name, task, n, &p, 1024, &seeds, 0.0, None);
            r.task = format!("{name} @<= {cap} bits");
            print(&r);
        }
    }

    println!("\n## D. New relations: reuse of a learned sub-expression\n");
    header();
    let a = tasks::product_of_parities(n, 3, 3, 103);
    let Task::SumOfProducts { terms, .. } = &a else {
        unreachable!()
    };
    let mut b_terms = terms.clone();
    b_terms.push(vec![1u128 << 23 | 1u128 << 22]);
    let b = Task::SumOfProducts { n, terms: b_terms };
    let mut c_terms = terms.clone();
    c_terms[0].push(1u128 << 21);
    let c = Task::SumOfProducts { n, terms: c_terms };
    let sets = sample_disjoint(n, &[(1024, Dist::Uniform)], 77);
    let ma = compose
        .fit(
            &Dataset::labelled(n, sets[0].clone(), |x| a.label(x)),
            &FitContext::exact(n),
        )
        .expect("A learned");
    let lib = Library::from_models(n, &[&ma], 32);
    for (name, task) in [("B = A xor parity", &b), ("C = A and x21", &c)] {
        for &train in &[32usize, 64, 128, 256] {
            let mut cold = run(name, task, n, &compose, train, &seeds, 0.0, None);
            cold.learner = "compose (cold)".into();
            print(&cold);
            let mut warm = run(name, task, n, &compose, train, &seeds, 0.0, Some(&lib));
            warm.learner = "compose (library from A)".into();
            print(&warm);
            print(&run(name, task, n, &dense[2], train, &seeds, 0.0, None));
        }
    }

    println!("\n## E. Binary-gate witness (n = 12, gradient, fixed wiring)\n");
    header();
    let n12 = 12u8;
    let small: Vec<(&str, Task)> = vec![
        ("parity-6", tasks::random_parity(n12, 6, 201)),
        (
            "prod-parities-3x2",
            tasks::product_of_parities(n12, 3, 2, 202),
        ),
        ("random-junta-4", tasks::random_junta(n12, 4, 203)),
    ];
    let latent = LatentGates {
        gates: 32,
        epochs: if quick { 60 } else { 200 },
    };
    for (name, task) in &small {
        for l in [&latent as &dyn StructureLearner, &compose, &dense[1], &lut] {
            print(&run(
                name,
                task,
                n12,
                l,
                512,
                &seeds[..2.min(seeds.len())],
                0.0,
                None,
            ));
        }
    }
}
