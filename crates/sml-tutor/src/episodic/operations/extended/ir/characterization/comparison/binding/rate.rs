//! A rate binds an output, an interval, and a requested window. Group size
//! is independent of elapsed time. Only explicit schedules may repeat it.
use super::{
    language,
    measure::{count, item, words},
    total, Equation, Kind, Role,
};

fn action(v: &str) -> Option<&'static str> {
    match v {
        "packs" | "pack" => Some("pack"),
        "produces" | "produce" => Some("produce"),
        "takes" | "take" => Some("take"),
        "prints" | "print" => Some("print"),
        "fills" | "fill" => Some("fill"),
        "uses" | "use" => Some("use"),
        "drinks" | "drink" => Some("drink"),
        "walks" | "walk" => Some("walk"),
        "travels" | "travel" => Some("travel"),
        "leaves" | "leave" => Some("leave"),
        "arrives" | "arrive" => Some("arrive"),
        "delivers" | "deliver" => Some("deliver"),
        "has" | "have" | "had" | "owns" | "own" | "owned" => None,
        _ => language::normalized_verb(v),
    }
}
fn matches_actor(owner: &str, asked: &str) -> bool {
    language::proper(owner) && (owner == asked || matches!(asked, "he" | "she"))
}
fn plural(s: &str) -> String {
    match s {
        "bus" | "box" | "dish" | "watch" => format!("{s}es"),
        _ => format!("{s}s"),
    }
}
struct Load<'a> {
    amount: &'a str,
    group: String,
    size: Option<&'a str>,
    output: String,
}
fn load<'a>(w: &[&'a str]) -> Option<Load<'a>> {
    let (&n, tail) = w.split_first()?;
    if !count(n) && !matches!(n, "a" | "an") {
        return None;
    }
    let at = tail
        .iter()
        .position(|&s| matches!(s, "that" | "with" | "containing"));
    let (group, rest) = tail.split_at(at.unwrap_or(tail.len()));
    let group = match group {
        [unit, "of", label @ ..] => format!("{} of {}", item(&[unit])?, item(label)?),
        _ => item(group)?,
    };
    let mut output = if matches!(n, "a" | "an") {
        plural(&group)
    } else {
        group.clone()
    };
    let size = if rest.is_empty() {
        None
    } else {
        let (m, u) = match rest {
            ["that", "are", m, u @ .., "each" | "each,"]
            | ["with" | "containing", m, u @ .., "each" | "each,"] => (*m, u),
            _ => return None,
        };
        if !count(m) {
            return None;
        }
        output = item(u)?;
        Some(m)
    };
    Some(Load {
        amount: n,
        group,
        size,
        output,
    })
}

fn capacity(q: &str, p: &str) -> Option<Equation> {
    let (first, recipe) = p.trim().strip_suffix('.')?.split_once(". ")?;
    let w = words(first);
    let [actor, "buys" | "bought" | "has" | "owns", rest @ ..] = w.as_slice() else {
        return None;
    };
    let load = load(rest)?;
    let r = words(recipe.trim());
    let ["It", "takes", n, unit @ .., "to", "make", "a" | "an", product] = r.as_slice() else {
        return None;
    };
    if item(unit)? != load.output || !count(n) {
        return None;
    }
    let ask = words(q.trim().strip_suffix('?')?);
    let ["How", "many", items, "can", who, "make"] = ask.as_slice() else {
        return None;
    };
    if plural(product) != *items || !matches_actor(actor, who) {
        return None;
    }
    let mut eq = Equation::new(Kind::Capacity, actor, items, &[actor]);
    eq.push(q, p, load.amount, "quantity", &load.group)?;
    eq.push(q, p, load.size?, "size", &load.output)?;
    eq.push(q, p, n, "required", &load.output)?;
    eq.mark(q, p, w.last()?, Role::Unit)?;
    Some(eq)
}
fn unit_gap(q: &str, p: &str) -> Option<Equation> {
    let (people, numbers, noun) = total::stocks(p)?;
    if people.len() != 2 {
        return None;
    }
    let (cond, query) = q
        .trim()
        .strip_suffix('?')?
        .strip_prefix("If they bought the ")?
        .split_once(", how much ")?;
    let w = words(cond);
    let (things, price, m) = match w.as_slice() {
        [things @ .., "at" | "for", price, m @ "each"]
        | [things @ .., "at" | "for", price, m @ "each", "at", "the", "store"] => {
            (things, price.strip_prefix('$')?, *m)
        }
        _ => return None,
    };
    if item(things)? != noun || !count(price) {
        return None;
    }
    let ask = words(query);
    let (a, b, qualifier, rest) = match ask.as_slice() {
        [qualifier @ ("more" | "less"), "money", "did", a, "pay", "than", b, rest @ ..] => {
            (*a, *b, *qualifier, rest)
        }
        _ => return None,
    };
    match rest {
        [] => {}
        ["for", "her" | "his" | "their" | "the", items @ ..] if item(items)? == noun => {}
        _ => return None,
    }
    if a == b || !people.contains(&a) || !people.contains(&b) {
        return None;
    }
    let (a, b) = if qualifier == "less" { (b, a) } else { (a, b) };
    let mut eq = Equation::new(Kind::UnitGap, "difference", "USD", &[a, b]);
    for s in [a, b] {
        eq.push(
            q,
            p,
            numbers[people.iter().position(|&v| v == s)?],
            "stock",
            &noun,
        )?
    }
    eq.push(q, p, price, "price", &format!("USD/{noun}"))?;
    eq.mark(q, p, m, Role::Unit)?;
    Some(eq)
}

fn periodic_gap(q: &str, p: &str) -> Option<Equation> {
    let w = words(p.trim().strip_suffix('.')?);
    let [a, daily @ "daily", kind @ ("income" | "pay" | "wage" | "salary"), "is", x, "while" | "and", b, "daily", same, "is", y] =
        w.as_slice()
    else {
        return None;
    };
    let (a, b) = (a.strip_suffix("'s")?, b.strip_suffix("'s")?);
    if a == b || !language::proper(a) || !language::proper(b) || kind != same {
        return None;
    }
    let (x, y) = (
        x.trim_end_matches(',').strip_prefix('$')?,
        y.strip_prefix('$')?,
    );
    let ask = words(q.trim().strip_suffix('?')?);
    let ["Working", n, "days", per @ "a", "week,", "how", "much", "is", "the", "difference", "between", "their", "weekly", label] =
        ask.as_slice()
    else {
        return None;
    };
    if !count(x) || !count(y) || !count(n) || !(kind == label || plural(kind) == *label) {
        return None;
    }
    let mut eq = Equation::new(Kind::PeriodicGap, "difference", "USD/week", &[a, b]);
    eq.push(q, p, x, "daily", "USD/day")?;
    eq.push(q, p, y, "daily", "USD/day")?;
    eq.push(q, p, n, "working_days", "days/week")?;
    eq.mark(q, p, daily, Role::Period)?;
    eq.mark(q, p, per, Role::Period)?;
    Some(eq)
}

fn drift(q: &str, p: &str) -> Option<Equation> {
    let (start, motion) = p.trim().strip_suffix('.')?.split_once(". ")?;
    let w = words(start);
    let [owner, "starts", "at", "an", axis @ ("elevation" | "altitude"), "of", x, length] =
        w.as_slice()
    else {
        return None;
    };
    if !matches!(*length, "feet" | "meters" | "inches" | "yards" | "miles") {
        return None;
    }
    let s = words(motion.trim());
    let [who, direction, "at", "a", "rate", "of", rate, dist, per @ "per", time, "for", duration, period] =
        s.as_slice()
    else {
        // A direction may be stated twice and must agree both times.
        let [who, "travels", dir, "at", "a", "rate", "of", rate, dist, again, per @ "per", time, "for", duration, period] =
            s.as_slice()
        else {
            return None;
        };
        if !matches!((*dir, *again), ("downward", "down") | ("upward", "up")) {
            return None;
        }
        return motion_plan(
            q,
            p,
            [
                owner, who, axis, x, length, dir, rate, dist, per, time, duration, period,
            ],
        );
    };
    motion_plan(
        q,
        p,
        [
            owner, who, axis, x, length, direction, rate, dist, per, time, duration, period,
        ],
    )
}
fn motion_plan(
    q: &str,
    p: &str,
    [owner, who, axis, x, length, dir, rate, dist, per, time, duration, period]: [&str; 12],
) -> Option<Equation> {
    if !count(x)
        || !count(rate)
        || !count(duration)
        || !language::proper(owner)
        || (!matches!(who, "He" | "She") && !matches_actor(owner, who))
        || dist != length
        || !matches!(time, "second" | "minute" | "hour" | "day")
        || plural(time) != period
    {
        return None;
    }
    let verb = match dir {
        "descends" | "downward" => "decrease",
        "ascends" | "climbs" | "upward" => "increase",
        _ => return None,
    };
    let a = words(q.trim().strip_suffix('?')?);
    let ["What", "is", person, asked, "now"] = a.as_slice() else {
        return None;
    };
    if axis != *asked || (!matches!(*person, "his" | "her") && person.strip_suffix("'s")? != owner)
    {
        return None;
    }
    let mut eq = Equation::new(Kind::Drift, axis, length, &[owner]);
    eq.push(q, p, x, "initial", length)?;
    eq.push(q, p, rate, verb, &format!("{length}/{time}"))?;
    eq.push(q, p, duration, "duration", period)?;
    eq.mark(q, p, per, Role::Period)?;
    Some(eq)
}

fn repetition(q: &str, p: &str) -> Option<Equation> {
    let s = p.trim().strip_suffix('.')?;
    let (place, subject) = if let Some(row) = s.strip_prefix("At a ") {
        let (scene, rest) = row.split_once(", ")?;
        let t = words(scene);
        let [unit, site] = t.as_slice() else {
            return None;
        };
        if !matches!(*site, "station" | "terminal" | "stop" | "depot" | "port") {
            return None;
        }
        (Some((*unit, *site)), rest)
    } else {
        (None, s)
    };
    let row = words(subject);
    let [owner, verb, tail @ ..] = row.as_slice() else {
        return None;
    };

    let i = 1 + tail
        .get(1..)?
        .iter()
        .position(|s| matches!(*s, "every" | "per" | "each" | "a" | "an"))?;
    let (payload, period) = tail.split_at(i);
    let (&marker, period) = period.split_first()?;
    let (interval, clock, schedule) = match period {
        [t @ "half-hour", rest @ ..] if marker == "every" => (*t, "minutes", rest),
        [n, u, rest @ ..] if count(n) && marker == "every" => (*n, *u, rest),
        [u, rest @ ..] => (marker, *u, rest),
        _ => return None,
    };
    let query = words(q.trim().strip_suffix('?')?);
    let (load, duration, scale) = if let Some((unit, site)) = place {
        if !matches!(*owner, "a" | "an")
            || verb != &unit
            || payload.len() != 1
            || !matches!(payload[0], "leaves" | "arrives")
        {
            return None;
        }
        let ["How", "many", things, v, "the", location, "for" | "in", d, u] = query.as_slice()
        else {
            return None;
        };
        if plural(unit) != *things || site != *location || action(v)? != action(payload[0])? {
            return None;
        }
        (
            Load {
                amount: owner,
                group: unit.into(),
                size: None,
                output: things.to_string(),
            },
            *d,
            *u,
        )
    } else {
        let load = load(payload)?;
        let pos = query.iter().position(|s| *s == "does")?;
        if query.get(..2)? != ["How", "many"] || item(query.get(2..pos)?)? != load.output {
            return None;
        }
        let (person, v, d, u) = match query.get(pos..)? {
            ["does", person, v, "in" | "over" | "for", d, u] => (*person, *v, *d, *u),
            ["does", person, v, d @ ("each" | "a" | "an" | "per"), u] => (*person, *v, *d, *u),
            _ => return None,
        };
        if !matches_actor(owner, person) || action(verb)? != action(v)? {
            return None;
        }
        (load, d, u)
    };
    if !count(duration) && !matches!(duration, "a" | "an" | "per" | "each") {
        return None;
    }
    let mut eq = Equation::new(Kind::Repetition, owner, &load.output, &[owner]);
    eq.push(q, p, load.amount, "quantity", &load.group)?;
    eq.push(q, p, interval, "interval", clock)?;
    if let ["for", n, u, "a" | "per" | "each", outer] = schedule {
        if !count(n)
            || !matches!(*outer, "day" | "week" | "month" | "year")
            || (scale != *outer && plural(outer) != scale)
        {
            return None;
        }
        eq.push(q, p, n, "duration", u)?;
    } else if schedule.is_empty() {
        eq.push(q, p, duration, "duration", scale)?;
    } else {
        return None;
    }
    if let Some(size) = load.size {
        eq.push(q, p, size, "size", &load.output)?
    }
    if !schedule.is_empty() {
        eq.push(q, p, duration, "sessions", scale)?
    }
    eq.mark(
        q,
        p,
        marker,
        if marker == "each" {
            Role::Unit
        } else {
            Role::Period
        },
    )?;
    Some(eq)
}

pub(super) fn read(q: &str, p: &str) -> Option<Equation> {
    periodic_gap(q, p)
        .or_else(|| unit_gap(q, p))
        .or_else(|| capacity(q, p))
        .or_else(|| drift(q, p))
        .or_else(|| repetition(q, p))
}
