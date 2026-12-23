// Single CPU. Does not read the replay harness, its test histories or scores.
#![allow(dead_code)]
#[path = "../../crates/sml-tutor/src/bin/sml-tutor-a5/learn16.rs"]
mod learn;
#[path = "../../crates/sml-tutor/src/bin/sml-tutor-a5/span13.rs"]
mod span;
use learn::*;
use span::{norm, Query, Sample, Specificity, Weights};
use std::io::Write;
use std::path::Path;
fn load(dir: &Path) -> Vec<(Weights, Specificity)> {
    let data = |name: &str| {
        std::fs::read(dir.join(name)).unwrap()[8..]
            .chunks_exact(4)
            .map(|p| f32::from_le_bytes(p.try_into().unwrap()))
            .collect::<Vec<_>>()
            .into_iter()
    };
    let mut s = data("spans.bin");
    let mut v = data("anchors.bin");
    (0..2)
        .map(|_| {
            (
                Weights {
                    span: s.by_ref().take(3 * span::DIM).collect(),
                    verify: std::array::from_fn(|_| s.next().unwrap()),
                    cutoff: s.next().unwrap(),
                },
                Specificity {
                    idf: v.by_ref().take(span::VOCAB).collect(),
                    cutoff: v.next().unwrap(),
                },
            )
        })
        .collect()
}
fn update<const D: usize>(w: &mut [f32; D], grad: &mut [f32; D], x: &[f32; D], y: bool) {
    let err = f32::from(u8::from(y)) - 1. / (1. + (-score(w, x)).exp());
    for i in 0..D {
        let d = err * x[i];
        grad[i] += d * d;
        w[i] += 0.18 * d / grad[i].sqrt();
    }
}
fn mix<T>(a: &mut [T], seed: &mut u64) {
    for i in (1..a.len()).rev() {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        a.swap(i, (*seed >> 32) as usize % (i + 1));
    }
}
fn synthetic(m: &mut Model) {
    let mut items = Vec::new();
    let mut pairs = Vec::new();
    for (prefix,objects,templates) in [
 ("my",["arrival","flight","payment","order","visit","rental","hotel","ferry","class","concert"],[
 "What is my A and B|Who was at A|How many days does A take|Can we compare A and B|Tell me about A or B|How many days until A|What did I say about A",
 "How many days were there between A and B|How many days elapsed between A and B|How many days passed from A to B|Days between A and B|What is the gap in days between A and B|How many days after A did B",
 "Which came first A or B|Which happened earlier A or B|Which was first A or B|What happened first A or B|Which did I do first A or B",
 "Which came last A or B|Which happened later A or B|Which was last A or B|What happened most recently A or B|Which was more recent A or B",
 "What is the total cost of A and B|How much did I spend in total on A and B|What is the combined duration of A and B|Add A and B|What was the sum of A and B|How many minutes in total for A and B",
 "What is the difference between A and B|What is the cost difference between A and B|What is the absolute difference in minutes between A and B|How much is the difference between A and B",
 "When did A happen|On what date did A occur|What was the date of A|What date was A|When was A"]),
 ("mon",["arrivée","trajet","paiement","achat","visite","séjour","hôtel","repas","atelier","spectacle"],[
 "Qui organise A et B|Quelle est la durée de A|Compare A et B|Explique A ou B|Combien de jours dure A|Que sais tu sur A et B|Quel est le but de A",
 "Combien de jours entre A et B|Combien de jours se sont écoulés entre A et B|Quel est le délai en jours entre A et B|Nombre de jours entre A et B|Combien de jours séparent A et B",
 "Quel événement a eu lieu en premier A ou B|Lequel est arrivé avant A ou B|Quel est le premier A ou B|Lequel a eu lieu en premier A ou B",
 "Quel événement a eu lieu en dernier A ou B|Lequel est arrivé après A ou B|Quel est le plus récent A ou B|Lequel a eu lieu en dernier A ou B",
 "Quel est le coût total de A et B|Combien au total pour A et B|Quelle est la durée totale de A et B|Additionne A et B|Quelle est la somme de A et B|Combien de minutes en tout pour A et B",
 "Quelle est la différence entre A et B|Quel est l'écart de prix entre A et B|Quel est l'écart en minutes entre A et B|Calcule la différence de durée entre A et B",
 "Quand a eu lieu A|À quelle date a eu lieu A|Quelle est la date de A|Quand était A|Quand ai je réalisé A"])
 ]{
 for (i,n) in objects.iter().enumerate(){for (j,k) in objects.iter().enumerate(){
 if i==j{continue}
 let a=format!("{prefix} {n} alpin{i}");
 let b=format!("{prefix} {k} marin{j}");
 for (op,group) in templates.iter().enumerate(){
 for s in group.split('|'){
   let q=s.split_whitespace().map(|w|match w{"A"=>a.as_str(),"B"=>b.as_str(),_=>w}).collect::<Vec<_>>().join(" ");
   items.push((cues(&q),op));
 }
 }
 let c=terms(&a);let o=terms(&b);
 for (line,bad,typed,y)in [
 (format!("notes {a} 12"),false,true,true),
 (format!("{k} {a}"),false,true,true),
 (a.clone(),true,true,false),
 (a.clone(),false,false,false),
 (b.clone(),false,true,false),
 (format!("{a} {b}"),false,true,false),
 (format!("{n} marin{j}"),false,true,false),
 (format!("alpin{i}"),false,true,false),
 (format!("other"),false,true,false)]{
   pairs.push((links(&c,&o,&terms(&line),bad,typed),y));
 }
 let c=terms(n);let o=terms(k);
 for (line,y) in [(n.to_string(),true),(k.to_string(),false),(format!("{n} {k}"),false)]{
   pairs.push((links(&c,&o,&terms(&line),false,true),y));
 }
 }}
 }
    let mut seed = 1617;
    let mut accum = vec![[1f32; N]; DIM];
    let mut grad = [1.; L];
    for epoch in 1..=6 {
        mix(&mut items, &mut seed);
        mix(&mut pairs, &mut seed);
        let mut ok = 0;
        for (x, y) in &items {
            let mut z = m.logits(x);
            let best = z.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            ok += usize::from(z[*y] == best);
            for v in &mut z {
                *v = (*v - best).exp()
            }
            let sum = z.iter().sum::<f32>();
            for &i in x {
                for (k, p) in z.iter().enumerate() {
                    let d = f32::from(u8::from(k == *y)) - p / sum;
                    accum[i][k] += d * d;
                    m.plan[i][k] += 0.12 * d / accum[i][k].sqrt();
                }
            }
        }
        for (x, y) in &pairs {
            update(&mut m.link, &mut grad, x, *y)
        }
        println!(
            "synthetic epoch {epoch} plan {} online {ok} link {} correct {}",
            items.len(),
            pairs.len(),
            pairs
                .iter()
                .filter(|(x, y)| (score(&m.link, x) > 0.) == *y)
                .count()
        );
    }
    println!("link {:?}", m.link);
}
fn sentences(s: &str) -> impl Iterator<Item = &str> {
    let mut start = 0;
    s.char_indices().filter_map(move |(i, c)| {
        let end = i + c.len_utf8();
        if end < s.len()
            && (!matches!(c, '.' | '!' | '?' | ';' | '。') || s.as_bytes()[end].is_ascii_digit())
        {
            return None;
        }
        let line = s[start..end].trim();
        start = end;
        (!line.ends_with('?') && (7..=512).contains(&line.len())).then_some(line)
    })
}
fn candidate(
    q: &str,
    t: &str,
    a: &str,
    w: &Weights,
    idf: &Specificity,
) -> Option<(Features, bool)> {
    let qa = Query::new(q);
    let mut rows = Vec::new();
    for phrase in sentences(t).take(16) {
        if qa.overlap(phrase).0 == 0 {
            continue;
        }
        let Some((i, j, p)) = Sample::new(&qa, phrase).prediction(&w.span) else {
            continue;
        };
        let text = &phrase[i..j];
        if text.len() > 128 || norm(text).is_empty() {
            continue;
        }
        let logit = span::logit(&w.verify, &span::evidence(&qa, phrase)) + 1.2 * p.max(1e-6).ln();
        rows.push(Witness {
            phrase,
            text,
            p,
            logit,
            gap: 0.,
        });
    }
    rows.sort_by(|x, y| y.logit.total_cmp(&x.logit));
    let (top, rest) = rows.split_first_mut()?;
    top.gap = rest.first().map_or(8., |s| top.logit - s.logit);
    Some((
        top.features(&qa, idf),
        !a.is_empty() && norm(top.text) == norm(a),
    ))
}
fn train(m: &mut Model, path: &str, dir: &Path) {
    let weights = load(dir);
    let corpus = std::fs::read_to_string(path).unwrap();
    let mut train = vec![];
    let mut dev = vec![];
    let mut past = [[""; 2]; 2];
    let mut counts = [0; 2];
    for line in corpus.lines() {
        let fields: Vec<_> = line.split('\t').collect();
        let [lang, fold, q, t, a] = fields[..] else {
            panic!()
        };
        let (l, d) = (usize::from(lang == "en"), usize::from(fold == "D"));
        let (model, idf) = &weights[l];
        counts[d] += 1;
        let previous = past[l][d];
        let absent = if t != previous { previous } else { "" };
        for (doc, key, neg) in [(t, a, false), (absent, "", true)] {
            if doc.is_empty() {
                continue;
            }
            if let Some((x, y)) = candidate(q, doc, key, model, idf) {
                if d == 0 {
                    train.push((x, y))
                } else {
                    dev.push((x, y, neg))
                }
            }
        }
        past[l][d] = t;
    }
    assert_eq!(counts, [17329, 2497]);
    println!(
        "natural {counts:?} train candidates {} exact {} dev candidates {}",
        train.len(),
        train.iter().filter(|r| r.1).count(),
        dev.len()
    );
    let mut seed = 1611;
    let mut grad = [1.; V];
    for _ in 0..10 {
        mix(&mut train, &mut seed);
        for (x, y) in &train {
            update(&mut m.verify, &mut grad, x, *y)
        }
    }
    let mut best = i32::MIN;
    for i in (-16..=32).rev() {
        let cut = i as f32 / 8.;
        let mut good = 0;
        let mut wrong = 0;
        let mut missing = 0;
        for (x, y, neg) in &dev {
            if score(&m.verify, x) < cut {
                continue;
            }
            if *neg {
                missing += 1
            } else if *y {
                good += 1
            } else {
                wrong += 1
            }
        }
        let u = 3 * good - 4 * wrong - 10 * missing;
        if missing <= 12 && u > best {
            m.cutoff = cut;
            best = u;
            println!("DEV cut {cut} exact {good} miss {wrong} absent {missing} score {u}")
        }
    }
    assert!(best > 0);
    println!("verify {:?} cutoff {}", m.verify, m.cutoff);
    personal(m, &weights);
}
// Personal statements use a different genre than PIAF/SQuAD. Estimate a
// separate operating point on synthetic personal dialogues. No replay data.
fn personal(m: &mut Model, weights: &[(Weights, Specificity)]) {
    let mut examples = Vec::new();
    for (i, (en, fr)) in [
        ("music", "musique"),
        ("cycling", "cyclisme"),
        ("chess", "échecs"),
        ("calligraphy", "calligraphie"),
        ("writing", "écriture"),
        ("robotics", "robotique"),
        ("theater", "théâtre"),
        ("math", "mathématiques"),
        ("swimming", "natation"),
        ("sewing", "couture"),
        ("piano", "piano"),
        ("ceramics", "céramique"),
        ("photography", "photographie"),
        ("sailing", "voile"),
        ("sculpture", "sculpture"),
        ("pottery", "poterie"),
        ("painting", "peinture"),
        ("diving", "plongée"),
    ]
    .iter()
    .enumerate()
    {
        let names = [
            "Amélie", "Inès", "Sophie", "Richard", "Léon", "Marion", "Arthur", "Solène", "Noam",
            "Lucas", "Yasmin", "Antoine",
        ];
        let cities = [
            "Paris",
            "Madrid",
            "Sydney",
            "Nantes",
            "Toronto",
            "Melbourne",
            "Rome",
            "Marseille",
            "Glasgow",
            "Hamburg",
            "Avignon",
            "Lisbon",
        ];
        for j in 0..names.len() {
            let (name, city) = (names[j], cities[(j * 5 + i) % cities.len()]);
            let price = format!("{} euros", 12 + i + 3 * j);
            let length = format!("{} minutes", 16 + 2 * i + j);
            let number = format!("{}", 3 + i + j);
            let set = [
                (
                    1,
                    format!("Where do I attend my {en} classes?"),
                    format!("I attend my {en} classes in {city}."),
                    city,
                ),
                (
                    1,
                    format!("Who is my {en} teacher?"),
                    format!("My {en} teacher is {name}."),
                    name,
                ),
                (
                    1,
                    format!("How long is my {en} lesson?"),
                    format!("My weekly {en} lesson lasts {length}."),
                    length.as_str(),
                ),
                (
                    1,
                    format!("What is the name of my {en} instructor?"),
                    format!("I am learning {en} and my instructor is called {name}."),
                    name,
                ),
                (
                    1,
                    format!("How much did I pay for my {en} course?"),
                    format!("I paid {price} for the {en} course."),
                    price.as_str(),
                ),
                (
                    1,
                    format!("How many {en} lessons have I taken?"),
                    format!("I have taken {number} {en} lessons so far."),
                    number.as_str(),
                ),
                (
                    1,
                    format!("Where did I meet my {en} coach?"),
                    format!("I met my {en} coach in {city} last summer."),
                    city,
                ),
                (
                    0,
                    format!("Qui dirige mon atelier de {fr} ?"),
                    format!("{name} dirige mon atelier de {fr}."),
                    name,
                ),
                (
                    0,
                    format!("Où se trouve mon club de {fr} ?"),
                    format!("Mon club de {fr} se trouve à {city}."),
                    city,
                ),
                (
                    0,
                    format!("Combien dure mon cours de {fr} ?"),
                    format!("Mon cours de {fr} dure {length}."),
                    length.as_str(),
                ),
                (
                    0,
                    format!("Combien de séances de {fr} ai-je suivies ?"),
                    format!("J’ai suivi {number} séances de {fr}."),
                    number.as_str(),
                ),
                (
                    0,
                    format!("Quel est le prix de mon stage de {fr} ?"),
                    format!("J’ai payé {price} pour mon stage de {fr}."),
                    price.as_str(),
                ),
                (
                    0,
                    format!("Où ai-je appris la pratique de {fr} ?"),
                    format!("J’ai appris la pratique de {fr} à {city}."),
                    city,
                ),
                (
                    0,
                    format!("Comment s’appelle mon professeur de {fr} ?"),
                    format!("Mon professeur de {fr} s’appelle {name}."),
                    name,
                ),
            ];
            for (j, (l, q, t, a)) in set.iter().enumerate() {
                let (w, idf) = &weights[*l];
                for (doc, key, missing) in
                    [(t, *a, false), (&set[j / 7 * 7 + (j + 3) % 7].2, "", true)]
                {
                    if let Some((x, y)) = candidate(q, doc, key, w, idf) {
                        examples.push((x, y, missing));
                    }
                }
            }
        }
    }
    let mut best = i32::MIN;
    for i in (-24..=32).rev() {
        let cut = i as f32 / 8.;
        let mut good = 0;
        let mut wrong = 0;
        let mut missing = 0;
        for (x, y, neg) in &examples {
            if score(&m.verify, x) < cut {
                continue;
            }
            if *neg {
                missing += 1
            } else if *y {
                good += 1
            } else {
                wrong += 1
            }
        }
        let u = 3 * good - 4 * wrong - 10 * missing;
        if missing <= 12 && u > best {
            m.personal = cut;
            best = u;
            println!("Personal DEV cut {cut} exact {good} miss {wrong} absent {missing} score {u}");
        }
    }
    assert!(best > 0);
    println!(
        "Personal DEV {} candidates cutoff {}",
        examples.len(),
        m.personal
    )
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(args.len(), 4);
    let mut m = Model {
        plan: vec![[0.; N]; DIM],
        link: [0.; L],
        verify: [0.; V],
        cutoff: 0.,
        personal: 0.,
    };
    synthetic(&mut m);
    train(&mut m, &args[1], Path::new(&args[2]));
    let mut bytes = b"SML16M01".to_vec();
    for x in m
        .plan
        .iter()
        .flatten()
        .chain(&m.verify)
        .chain([&m.cutoff, &m.personal])
        .chain(&m.link)
    {
        bytes.extend(x.to_le_bytes())
    }
    assert!(Model::read(&bytes).is_some());
    let mut out = std::fs::File::create_new(&args[3]).unwrap();
    out.write_all(&bytes).unwrap();
}
