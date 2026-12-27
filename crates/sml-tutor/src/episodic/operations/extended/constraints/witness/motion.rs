//! Constant speed in each leg. Speeds are converted to one distance per
//! time basis before composition. Stops consume time but never add distance.
use super::super::rates::period;
use super::*;

fn unit(t: &Hit) -> Option<Unit> {
    if t.ratio && t.after.starts_with("an hour") {
        return Unit::from("hour");
    }
    t.unit
}
fn duration(t: &Hit) -> Option<Unit> {
    unit(t).filter(|u| u.kind == "time")
}
fn length(t: &Hit) -> Option<Unit> {
    unit(t).filter(|u| u.kind == "length")
}
fn speed(f: &Frame<'_>, i: usize) -> Option<(Unit, Unit)> {
    let right = &f.right[i];
    for (spelling, d, t) in [
        ("mph", "mile", "hour"),
        ("km h", "km", "hour"),
        ("kmh", "km", "hour"),
        ("m s", "meter", "second"),
    ] {
        if right == spelling
            || right
                .strip_prefix(spelling)
                .is_some_and(|s| s.starts_with(' '))
        {
            return Some((Unit::from(d)?, Unit::from(t)?));
        }
    }
    let distance = length(&f.h[i])?;
    let time = period(right).filter(|u| u.kind == "time")?;
    Some((distance, time))
}
fn asked(f: &Frame<'_>, kind: &str, default: Unit) -> Option<Unit> {
    for (spelling, d, t) in [
        ("mph", "mile", "hour"),
        ("km h", "km", "hour"),
        ("kmh", "km", "hour"),
        ("m s", "meter", "second"),
    ] {
        if format!(" {} ", f.focus).contains(&format!(" {spelling} ")) {
            return Unit::from(if kind == "time" { t } else { d });
        }
    }
    let mut it = f
        .focus
        .split_whitespace()
        .filter(|w| w.len() > 1)
        .filter_map(Unit::from)
        .filter(|u| u.kind == kind);
    let u = it.next().unwrap_or(default);
    it.all(|other| u == other).then_some(u)
}
fn travel(f: &Frame<'_>) -> bool {
    has(
        f.focus,
        &["far", "distance", "loin", "parcourus", "parcourue"],
    ) || f
        .focus
        .split_whitespace()
        .filter_map(Unit::from)
        .any(|u| u.kind == "length")
}
fn speed_pair(f: &Frame<'_>) -> Option<Proof> {
    let (a, t) = speed(f, 0)?;
    let (b, s) = speed(f, 1)?;
    let v = src(1).in_units(b, a)?.mul(scale(t.factor.div(s.factor)?));
    let out = asked(f, "time", t)?;
    if f.h.len() == 3 {
        let d = src(2).in_units(length(&f.h[2])?, a)?;
        if speed(f, 2).is_some() {
            return None;
        }
        let time = if f.contains(&["head start", "d avance"])
            && has(f.q, &["catch", "catches", "rattrape", "rattraper"])
        {
            // Bind the head start to the named slower runner and the
            // pursuit to the named faster runner. A tie is undefined.
            let common = |s: &str, t: &str| {
                s.split_whitespace().any(|w| {
                    w.len() >= 2
                        && !matches!(
                            w,
                            "the"
                                | "her"
                                | "his"
                                | "if"
                                | "is"
                                | "an"
                                | "per"
                                | "hour"
                                | "runs"
                                | "at"
                                | "of"
                                | "and"
                                | "le"
                                | "la"
                                | "de"
                                | "si"
                                | "en"
                                | "par"
                                | "une"
                        )
                        && has(t, &[w])
                })
            };
            if !common(&f.left[0], &f.left[2]) || !common(&f.left[1], f.focus) {
                return None;
            }
            if f.h[0].n
                >= f.h[1]
                    .n
                    .mul(b.factor.div(a.factor)?)?
                    .mul(t.factor.div(s.factor)?)?
            {
                return None;
            }
            d.div(v.sub(src(0)))
        } else if has(f.q, &["wait", "attendre", "écart", "difference"]) && !travel(f) {
            d.clone().div(src(0)).sub(d.div(v)).abs()
        } else {
            return None;
        };
        return f.proof("relative_travel_time", time.in_units(t, out)?);
    }
    if f.h.len() == 4
        && duration(&f.h[3]).is_some()
        && has(&f.right[2], &["total", "tout"])
        && !travel(f)
        && has(f.q, &["minutes", "hours", "heures", "seconds", "secondes"])
    {
        // Bind the known leg by a repeated subject, not by the faster speed.
        let binds = |a: &str, b: &str| {
            a.split_whitespace().any(|w| {
                w.len() >= 4
                    && !matches!(
                        w,
                        "when"
                            | "drives"
                            | "driving"
                            | "drive"
                            | "speed"
                            | "limit"
                            | "then"
                            | "takes"
                            | "with"
                            | "travels"
                            | "roule"
                            | "pendant"
                            | "vitesse"
                    )
                    && has(b, &[w])
            })
        };
        let first = binds(&f.left[0], &f.left[3]);
        let second = binds(&f.left[1], &f.left[3]);
        if first == second || !binds(&f.left[usize::from(first)], f.q) {
            return None;
        }
        let (known, other) = if first { (src(0), v) } else { (v, src(0)) };
        let total = src(2).in_units(length(&f.h[2])?, a)?;
        let known_time = src(3).in_units(duration(&f.h[3])?, t)?;
        return f.proof(
            "remaining_travel_time",
            total
                .sub(known.mul(known_time))
                .div(other)
                .in_units(t, out)?,
        );
    }
    None
}

fn breaks(f: &Frame<'_>) -> Option<Proof> {
    if f.h.len() != 5
        || !travel(f)
        || !f.any(&[
            "break", "breaks", "rest", "rests", "pause", "pauses", "cooled", "repos",
        ])
    {
        return None;
    }
    let first = usize::from(duration(&f.h[0]).is_some());
    let span = if first == 1 { 0 } else { 4 };
    let d = length(&f.h[first])?;
    let base = duration(&f.h[first + 1])?;
    let time = |i: usize| src(i).in_units(duration(&f.h[i])?, base);
    let (moving, idle) = (first + 2, first + 3);
    if !has(
        &f.left[moving],
        &["after", "every", "après", "toutes", "tous"],
    ) || !has(
        &format!("{} {}", f.left[idle], f.right[idle]),
        &["break", "rest", "pause", "cooled", "repos"],
    ) {
        return None;
    }
    let cycle = time(moving)?.add(time(idle)?);
    let cycles = time(span)?.div(cycle.clone()).floor();
    let rem = time(span)?.sub(cycles.clone().mul(cycle));
    // min(remainder, active segment), including a partial final stop.
    let extra = rem
        .clone()
        .add(time(moving)?)
        .sub(rem.sub(time(moving)?).abs())
        .div(num(2));
    let active = cycles.mul(time(moving)?).add(extra);
    let distance = src(first).mul(active).div(src(first + 1));
    f.proof(
        "interrupted_travel",
        distance.in_units(d, asked(f, "length", d)?)?,
    )
}

fn fixed_route(f: &Frame<'_>) -> Option<Proof> {
    if f.h.len() != 3 {
        return None;
    }
    if f.contains(&["same trip", "same route", "même trajet"])
        && has(f.q, &["difference", "écart"])
        && has(f.q, &["speed", "vitesse"])
    {
        let t = duration(&f.h[0])?;
        let u = asked(f, "time", t)?;
        let d = length(&f.h[2])?;
        let dist = src(2).in_units(d, asked(f, "length", d)?)?;
        let v = |i: usize| Some(dist.clone().div(src(i).in_units(duration(&f.h[i])?, u)?));
        return f.proof("same_route_speed_gap", v(0)?.sub(v(1)?).abs());
    }
    if has(f.q, &["instead", "place"])
        && has(f.focus, &["long", "minutes", "hours", "heures", "temps"])
    {
        let t = duration(&f.h[0])?;
        let (a, u) = speed(f, 1)?;
        let (b, v) = speed(f, 2)?;
        let time = src(0)
            .in_units(t, u)?
            .mul(src(1))
            .div(src(2).in_units(b, a)?);
        return f.proof(
            "same_route_duration",
            time.in_units(v, asked(f, "time", t)?)?,
        );
    }
    None
}

fn itinerary(f: &Frame<'_>) -> Option<Proof> {
    let mean = phrase(f.focus, &["average speed", "mean speed", "vitesse moyenne"]);
    if f.h.len() == 4
        && mean
        && has(
            f.focus,
            &["next", "remaining", "must", "need", "doit", "prochaines"],
        )
        && f.h[3].sid.is_none()
    {
        let (d, t) = speed(f, 0)?;
        let (a, b) = speed(f, 3)?;
        let start = src(1).in_units(duration(&f.h[1])?, t)?;
        let rest = src(2).in_units(duration(&f.h[2])?, t)?;
        let goal = src(3).in_units(a, d)?.mul(scale(t.factor.div(b.factor)?));
        let distance = goal
            .mul(start.clone().add(rest.clone()))
            .sub(src(0).mul(start));
        return f.proof(
            "required_speed",
            distance
                .div(rest)
                .in_units(d, asked(f, "length", d)?)?
                .mul(scale(asked(f, "time", t)?.factor.div(t.factor)?)),
        );
    }
    if mean
        && has(
            f.focus,
            &[
                "need", "have", "next", "would", "must", "target", "doit", "doivent", "faut",
            ],
        )
    {
        return None;
    }
    if !mean && !travel(f) {
        return None;
    }
    if f.any(&[
        "than",
        "faster",
        "slower",
        "behind",
        "before",
        "left",
        "rest",
        "wait",
        "remaining",
        "pause",
        "plus",
        "moins",
        "reste",
        "stops",
        "back",
        "same",
    ]) || f.contains(&["per gallon", "per liter", "par litre"])
    {
        return None;
    }
    let ((d, t), i) = (0..f.h.len()).find_map(|i| Some((speed(f, i)?, i)))?;
    let out = asked(f, "length", d)?;
    let mut distances = Vec::new();
    let mut times = Vec::new();
    let mut j = 0;
    while j < f.h.len() {
        let a = if speed(f, j).is_some() {
            j
        } else if duration(&f.h[j]).is_some() {
            j + 1
        } else {
            if mean || !has(f.q, &["total", "altogether", "all", "tout", "ensemble"]) {
                return None;
            }
            distances.push(src(j).in_units(length(&f.h[j])?, out)?);
            j += 1;
            continue;
        };
        let b = 2 * j + 1 - a;
        if j + 1 >= f.h.len() {
            return None;
        }
        let (du, tu) = speed(f, a)?;
        let dt = src(b).in_units(duration(&f.h[b])?, tu)?;
        distances.push(src(a).in_units(du, out)?.mul(dt.clone()));
        times.push(dt.in_units(tu, t)?);
        j += 2;
    }
    if times.is_empty()
        || (i > 0 && times.len() > 1 && !mean && !has(f.q, &["total", "all", "tout", "entire"]))
    {
        return None;
    }
    let mut total = sum(distances.into_iter())?;
    if mean {
        if times.len() < 2 {
            return None;
        }
        return f.proof(
            "time_weighted_speed",
            total.div(sum(times.into_iter())?.in_units(t, asked(f, "time", t)?)?),
        );
    }
    if f.contains(&["a week", "per week", "chaque semaine", "par semaine"]) {
        let days = super::schedule::weekday_span(f.b)?;
        total = total.mul(num(days));
    } else if f.any(&["daily", "weekly", "every", "each", "chaque"]) {
        return None;
    }
    f.proof("travel_legs", total)
}
fn consumption(f: &Frame<'_>) -> Option<Proof> {
    if !f.plain()
        || !phrase(
            &f.right[0],
            &[
                "miles per gallon",
                "kilometers per liter",
                "kilomètres par litre",
            ],
        )
    {
        return None;
    }
    let d = length(&f.h[0])?;
    let gallon = has(&f.right[0], &["gallon"]);
    let target = if gallon {
        &["gallons", "gallon"][..]
    } else {
        &["liters", "liter", "litres", "litre"][..]
    };
    if !has(f.focus, target)
        || f.any(&[
            "more",
            "less",
            "fewer",
            "fuelled",
            "refueled",
            "additional",
            "extra",
        ])
    {
        return None;
    }
    if f.h.len() == 3
        && has(f.focus, &["difference", "écart", "différence"])
        && has(&f.right[1], target)
        && f.any(&["tank", "réservoir"])
        && f.any(&["advertised", "estimated", "estimée", "annoncée"])
    {
        let actual = src(2).in_units(length(&f.h[2])?, d)?.div(src(1));
        return f.proof("efficiency_gap", src(0).sub(actual).abs());
    }
    if !f.contains(&[
        "ran out",
        "used up",
        "consumed",
        "use in total",
        "did it use",
        "did he use",
        "did she use",
        "a consommé",
        "a utilisé",
    ]) || f.any(&["left", "remaining", "reste", "restent", "twice", "back"])
    {
        return None;
    }
    let mut distances = Vec::new();
    for (i, t) in f.h.iter().enumerate().skip(1) {
        if speed(f, i).is_some() || has(&f.right[i], &["per", "par", "each", "chaque"]) {
            return None;
        }
        distances.push(src(i).in_units(length(t)?, d)?);
    }
    f.proof("fuel_for_route", sum(distances.into_iter())?.div(src(0)))
}

pub(super) fn solve(f: &Frame<'_>) -> Option<Proof> {
    if let Some(answer) = consumption(f) {
        return Some(answer);
    }
    if f.h.iter().any(|h| h.percent || h.multiplier)
        || f.any(&[
            "money",
            "cost",
            "spend",
            "spends",
            "paid",
            "coûte",
            "argent",
            "gallons",
            "remaining",
            "further",
            "farther",
        ])
    {
        return None;
    }
    if !f.h.iter().any(|h| length(h).is_some() || h.noun == "mph") {
        return None;
    }
    if f.h.len() >= 3 && speed(f, 0).is_some() && speed(f, 1).is_some() {
        return speed_pair(f);
    }
    breaks(f)
        .or_else(|| fixed_route(f))
        .or_else(|| itinerary(f))
}
