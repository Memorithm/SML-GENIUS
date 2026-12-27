//! Bounded bilingual templates. Infer a program from role cues only.
use super::{expression::statistic, number::N, scan::Hit, units::Unit};
use crate::episodic::text;
#[path = "commerce.rs"]
mod commerce;
#[path = "composition.rs"]
mod composition;
use commerce::{monetary, proportions};

pub(super) type ResultValue = Option<(&'static str, N)>;
type Args<'a> = &'a [&'a Hit];
fn any(s: &str, terms: &[&str]) -> bool {
    s.split_whitespace().any(|w| terms.contains(&w))
}
fn contains(s: &str, terms: &[&str]) -> bool {
    terms.iter().any(|t| s.contains(t))
}
fn sum(a: &[N]) -> Option<N> {
    a.iter().try_fold(N::ZERO, |v, &w| v.add(w))
}
fn product(a: &[N]) -> Option<N> {
    a.iter().try_fold(N::ONE, |v, &w| v.mul(w))
}
fn result(op: &'static str, v: N) -> ResultValue {
    Some((op, v))
}
fn words(s: &str) -> String {
    text::tokenize(s)
        .into_iter()
        .map(|t| t.lower)
        .collect::<Vec<_>>()
        .join(" ")
}
fn target(q: &str) -> Option<Unit> {
    q.split_whitespace()
        .rev()
        .filter(|w| w.len() > 1 || matches!(*w, "h" | "m" | "g" | "l"))
        .find_map(Unit::from)
}
fn common(a: Args<'_>, dest: Option<Unit>) -> Option<Vec<N>> {
    let base = dest.or_else(|| a.first()?.unit);
    a.iter()
        .map(|t| match (t.unit, base) {
            (Some(u), Some(v)) => u.convert(t.n, v),
            (None, None) => Some(t.n),
            _ => None,
        })
        .collect()
}
fn multiple_currency(a: Args<'_>) -> bool {
    let mut m = a.iter().filter_map(|x| x.unit).filter(|u| u.money());
    m.next()
        .is_some_and(|first| m.any(|u| u.kind != first.kind))
}
fn negative(t: &Hit) -> bool {
    any(
        &t.before,
        &[
            "sold",
            "lost",
            "gave",
            "spent",
            "removed",
            "ate",
            "used",
            "paid",
            "donated",
            "returned",
            "vend",
            "vendu",
            "perdu",
            "perd",
            "donné",
            "donne",
            "retire",
            "dépensé",
            "utilise",
            "mange",
            "mangé",
            "retiré",
        ],
    )
}
fn rate(t: &Hit) -> bool {
    any(
        &t.after,
        &[
            "each", "per", "every", "apiece", "chacun", "chacune", "par", "pièce", "chaque",
        ],
    ) || any(&t.before, &["each", "every", "chaque", "chacun", "chacune"])
        || contains(
            &t.after,
            &["a day", "a week", "a month", "an hour", "a year"],
        )
}
fn average(q: &str) -> Option<&'static str> {
    [
        ("mean", &["average", "mean", "moyenne"][..]),
        ("median", &["median", "médiane", "mediane"]),
        (
            "minimum",
            &["min", "minimum", "smallest", "lowest", "petit", "basse"],
        ),
        (
            "maximum",
            &["max", "maximum", "largest", "highest", "grand", "haute"],
        ),
        ("range", &["range", "étendue"]),
    ]
    .into_iter()
    .find(|(_, terms)| any(q, terms))
    .map(|(op, _)| op)
}
fn geometry(q: &str, p: &str, a: Args<'_>) -> ResultValue {
    let v = common(a, None)?;
    let perimeter = any(q, &["perimeter", "périmètre"]);
    let area = any(q, &["area", "surface", "aire"]);
    let volume = any(q, &["volume"]);
    let terms = ["rectangle", "rectangular", "rectangulaire"];
    if any(p, &terms) || any(q, &terms) {
        if v.len() == 3 && volume {
            return result("volume", product(&v)?);
        }
        if v.len() == 2 && perimeter {
            return result("perimeter", sum(&v)?.mul(N::int(2))?);
        }
        if v.len() == 2 && area {
            return result("area", product(&v)?);
        }
    }
    if v.len() == 1 && (any(p, &["square", "carré", "cube"]) || any(q, &["carré", "cube"])) {
        if volume {
            return result("volume", v[0].pow(N::int(3))?);
        }
        if perimeter {
            return result("perimeter", v[0].mul(N::int(4))?);
        }
        if area {
            return result("area", v[0].pow(N::int(2))?);
        }
    }
    if v.len() == 2 && area && (p.contains("triangle") || q.contains("triangle")) {
        return result("area", product(&v)?.div(N::int(2))?);
    }
    None
}

fn rates(q: &str, a: Args<'_>) -> ResultValue {
    let dest = target(q);
    let per = any(
        q,
        &["per", "par", "average", "vitesse", "speed", "rate", "taux"],
    );
    if let [v, w] = a {
        // A rate divided by a quantity of the same kind as its numerator
        // instead asks for the number of periods.
        if per {
            let time = |t: &Hit| {
                t.unit
                    .is_some_and(|u| matches!(u.kind, "time" | "calendar"))
            };
            if time(v) != time(w) {
                let (x, d) = if time(v) { (w, v) } else { (v, w) };
                let mut denom = d.n;
                if let Some(unit) = dest.filter(|u| matches!(u.kind, "time" | "calendar")) {
                    denom = d.unit?.convert(denom, unit)?;
                }
                return result("rate", x.n.div(denom)?);
            }
        }
        let timed = |u: Unit| matches!(u.kind, "time" | "calendar");
        for (x, y) in [(v, w), (w, v)] {
            if !rate(x) {
                continue;
            }
            let words: Vec<_> = x.after.split_whitespace().collect();
            let denom = words
                .windows(2)
                .find(|pair| {
                    matches!(
                        pair[0],
                        "per" | "par" | "each" | "every" | "a" | "an" | "chaque"
                    )
                })
                .and_then(|pair| Unit::from(pair[1]));
            if y.unit.is_some_and(timed) {
                let periods = if let Some(period) = denom {
                    y.unit?.convert(y.n, period)?
                } else {
                    y.n
                };
                let mut value = x.n.mul(periods)?;
                if let (Some(u), Some(d)) = (x.unit, dest) {
                    if d.kind == u.kind {
                        value = u.convert(value, d)?
                    }
                }
                return result("rate_product", value);
            }
            if dest.is_some_and(timed) || any(q, &["long", "durée", "temps"]) {
                let numerator = match (x.unit, y.unit) {
                    (Some(u), Some(t)) => t.convert(y.n, u)?,
                    (None, None) => y.n,
                    _ => return None,
                };
                let result_value = numerator.div(x.n)?;
                return result(
                    "duration",
                    if let (Some(d), Some(u)) = (denom, dest) {
                        d.convert(result_value, u)?
                    } else {
                        result_value
                    },
                );
            }
        }
    }
    if let [x, y, z] = a {
        if z.sid.is_none()
            || contains(
                q,
                &[
                    "same rate",
                    "this rate",
                    "même rythme",
                    "cette vitesse",
                    "proportion",
                ],
            )
        {
            let (part, base) = match (x.unit, y.unit, z.unit) {
                (Some(u), Some(v), Some(w)) if v.kind == w.kind && u.kind != w.kind => (x, y),
                (Some(u), Some(v), Some(w)) if u.kind == w.kind && v.kind != w.kind => (y, x),
                _ if !z.noun.is_empty() && z.noun == y.noun && z.noun != x.noun => (x, y),
                _ if !z.noun.is_empty() && z.noun == x.noun && z.noun != y.noun => (y, x),
                _ if contains(q, &["same rate", "this rate", "même rythme", "proportion"]) => {
                    (x, y)
                }
                _ => return None,
            };
            let n = if let (Some(u), Some(v)) = (base.unit, z.unit) {
                v.convert(z.n, u)?
            } else {
                z.n
            };
            return result("proportion", part.n.div(base.n)?.mul(n)?);
        }
    }
    None
}

fn fold_counts(q: &str, p: &str, a: Args<'_>) -> ResultValue {
    let total = any(
        q,
        &[
            "total",
            "altogether",
            "combined",
            "together",
            "all",
            "sum",
            "somme",
            "tout",
            "ensemble",
            "now",
            "maintenant",
            "désormais",
        ],
    );
    let gap = any(
        q,
        &[
            "more",
            "fewer",
            "less",
            "difference",
            "longer",
            "further",
            "farther",
            "écart",
            "différence",
            "plus",
            "moins",
            "profit",
            "bénéfice",
        ],
    );
    let remains = any(
        q,
        &[
            "left",
            "remaining",
            "remain",
            "still",
            "restent",
            "reste",
            "restera",
            "restant",
            "reste-t-il",
        ],
    );
    let split = any(
        q,
        &[
            "each",
            "equally",
            "chacun",
            "chacune",
            "équitablement",
            "par",
            "per",
            "apiece",
        ],
    ) || contains(
        p,
        &[
            "divided equally",
            "shared equally",
            "evenly",
            "répartis",
            "partage",
            "répartit",
        ],
    );
    let groups = any(
        p,
        &[
            "each", "every", "per", "apiece", "chacun", "chacune", "chaque", "par", "packs",
            "boîtes", "boxes", "cartons", "sachets", "lots", "bags", "rows", "rangées", "dozen",
            "douzaine", "paquets", "packets", "groupes", "cases", "paquet",
        ],
    ) || contains(p, &["a day", "a week", "a month"]);
    let group_size = |t: &Hit| {
        rate(t)
            || any(
                &t.before,
                &[
                    "of",
                    "de",
                    "containing",
                    "contient",
                    "contiennent",
                    "contains",
                    "with",
                ],
            )
    };
    if let [x, y] = a {
        if any(q, &["product", "produit"]) {
            return result("product", x.n.mul(y.n)?);
        }
        if contains(
            q,
            &["how many times", "combien de fois", "ratio", "rapport"],
        ) {
            return result("ratio", x.n.max(y.n).div(x.n.min(y.n))?);
        }
        if any(
            q,
            &[
                "trips",
                "containers",
                "boxes",
                "buses",
                "bags",
                "trajets",
                "boîtes",
                "sacs",
                "voyages",
            ],
        ) && any(
            q,
            &[
                "minimum",
                "needed",
                "need",
                "required",
                "take",
                "faut",
                "nécessaires",
            ],
        ) && groups
        {
            let (n, d) = if rate(x) && !rate(y) {
                (y.n, x.n)
            } else {
                (x.n, y.n)
            };
            return result("ceiling_division", n.div(d)?.ceil());
        }
        if split
            && (contains(
                p,
                &[
                    "divided",
                    "shared",
                    "split",
                    "equally",
                    "evenly",
                    "partage",
                    "répart",
                    "distribute",
                ],
            ) || any(
                q,
                &[
                    "each", "equally", "chacun", "chacune", "apiece", "par", "per",
                ],
            ))
        {
            let noun = q
                .split_whitespace()
                .nth(2)
                .map(text::lemma)
                .unwrap_or_default();
            let flip = y.noun == noun && x.noun != noun
                || any(
                    &x.noun,
                    &[
                        "person", "child", "friend", "élève", "student", "enfant", "ami",
                    ],
                );
            return result("quotient", if flip { y.n.div(x.n)? } else { x.n.div(y.n)? });
        }
        if !remains
            && !gap
            && groups
            && (rate(x) || group_size(y))
            && (x.unit.is_none() || y.unit.is_none())
        {
            return result("product", x.n.mul(y.n)?);
        }
        if (gap || remains) && !any(p, &["twice", "double", "triple"]) {
            let v = common(a, target(q))?;
            return result("absolute_gap", v[0].sub(v[1])?.abs());
        }
        if contains(p, &["twice", "double", "triple"]) {
            let scaled = x.n.mul(y.n)?;
            let base = if x.spelled && any(&x.after, &["as", "the", "de", "du"]) {
                y.n
            } else {
                x.n
            };
            return if total {
                result("multiple_total", base.add(scaled)?)
            } else {
                result("product", scaled)
            };
        }
        if ((any(&x.after, &["more", "fewer", "less"])
            || any(&y.after, &["more", "fewer", "less"]))
            && any(p, &["than"]))
            || contains(
                p,
                &[
                    "more than",
                    "fewer than",
                    "less than",
                    "de plus que",
                    "de moins que",
                ],
            )
        {
            let base = if contains(&x.after, &["than", " que"]) {
                y.n
            } else {
                x.n
            };
            let delta = if contains(&x.after, &["than", " que"]) {
                x.n
            } else {
                y.n
            };
            let relative = if any(p, &["less", "fewer"]) || p.contains("de moins que") {
                base.sub(delta)?
            } else {
                base.add(delta)?
            };
            return if total {
                result("relative_total", base.add(relative)?)
            } else {
                result("relative", relative)
            };
        }
    }
    if let [x, y, z] = a {
        if remains && (rate(y) || rate(z)) && (negative(y) || negative(z)) {
            return result("balance", x.n.sub(y.n.mul(z.n)?)?);
        }
        if groups && (rate(x) || group_size(y)) && (negative(z) || remains) {
            return result("balance", x.n.mul(y.n)?.sub(z.n)?);
        }
        if groups && a.iter().filter(|x| rate(x)).count() >= 2 && total {
            return result("product_chain", product(&[x.n, y.n, z.n])?);
        }
        if total && rate(z) && x.noun == y.noun && !rate(x) {
            return result("sum_times", x.n.add(y.n)?.mul(z.n)?);
        }
        if split && z.sid.is_none() && x.noun == y.noun {
            return result("split_sum", x.n.add(y.n)?.div(z.n)?);
        }
    }
    if a.len() >= 4 && a.len() % 2 == 0 && groups && (total || gap) {
        let terms = a
            .chunks_exact(2)
            .map(|pair| (rate(pair[0]) || group_size(pair[1])).then(|| pair[0].n.mul(pair[1].n))?)
            .collect::<Option<Vec<_>>>()?;
        if gap && terms.len() == 2 {
            return result("gap_products", terms[0].sub(terms[1])?.abs());
        }
        return result("sum_products", sum(&terms)?);
    }
    if a.len() >= 2 && (remains || total || a.iter().skip(1).any(|x| negative(x))) {
        let values = common(a, target(q))?;
        let losses = a.iter().skip(1).any(|x| negative(x));
        if losses || remains {
            let mut n = values[0];
            for (hit, v) in a.iter().zip(values).skip(1) {
                n = if negative(hit) || !losses {
                    n.sub(v)?
                } else {
                    n.add(v)?
                }
            }
            return result("balance", n);
        }
        return result("sum", sum(&values)?);
    }
    None
}

pub(super) fn program(question: &str, passage: &str, items: &[Hit]) -> ResultValue {
    let q = &words(question);
    let p = &words(passage);
    let a = &items.iter().collect::<Vec<_>>()[..];
    if a.is_empty() || multiple_currency(a) {
        return None;
    }
    if let Some(result) = composition::compose(q, p, a) {
        return Some(result);
    }
    if a.len() == 1 && any(q, &["per", "par", "each", "chacun", "chacune"]) {
        return None;
    }
    if any(
        q,
        &[
            "area",
            "perimeter",
            "volume",
            "aire",
            "surface",
            "périmètre",
        ],
    ) {
        return geometry(q, p, a);
    }
    if a.iter().any(|x| x.ratio) || any(q, &["percentage", "percent", "pourcentage", "pourcent"]) {
        return proportions(q, p, a);
    }
    if let Some(op) = average(q) {
        if a.len() >= 2
            && !any(
                q,
                &["speed", "vitesse", "need", "needed", "required", "faut"],
            )
        {
            return result(op, statistic(op, common(a, target(q))?)?);
        }
    }
    if let Some(d) = target(q) {
        if a.iter().all(|t| t.unit.is_some_and(|u| u.kind == d.kind))
            && (a.len() == 1
                || any(
                    q,
                    &[
                        "total",
                        "all",
                        "tout",
                        "convert",
                        "convertir",
                        "combien",
                        "convertis",
                        "altogether",
                    ],
                ))
            && !any(
                q,
                &[
                    "left",
                    "remaining",
                    "reste",
                    "more",
                    "plus",
                    "moins",
                    "fewer",
                    "difference",
                    "écart",
                    "profit",
                    "change",
                    "buy",
                ],
            )
        {
            return result("convert", sum(&common(a, Some(d))?)?);
        }
    }
    if a.iter().any(|x| x.unit.is_some_and(Unit::money)) {
        if let Some(answer) = monetary(q, p, a) {
            return Some(answer);
        }
    }
    if let Some(answer) = rates(q, a) {
        return Some(answer);
    }
    fold_counts(q, p, a)
}
