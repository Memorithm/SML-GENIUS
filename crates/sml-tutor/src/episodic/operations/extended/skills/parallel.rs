//! Multiple independent flows sharing one exposure time. Sum rates in
//! the requested unit per second, then check by summing separate journeys.
use super::super::super::units::Unit;
use super::{flows::period, has, Hit, Proof, Task, N};

pub(super) fn integrated(q: &str, p: &str, h: &[Hit]) -> Option<Proof> {
    if h.len() < 3
        || !has(
            q,
            &[
                "together",
                "altogether",
                "combined",
                "total",
                "ensemble",
                "tout",
            ],
        )
        || has(
            q,
            &[
                "average", "faster", "less", "more", "per", "each", "moins", "plus", "moyenne",
                "par",
            ],
        )
        || has(
            p,
            &[
                "then",
                "after",
                "later",
                "before",
                "stopped",
                "break",
                "another",
                "remaining",
                "plus",
                "moins",
                "puis",
                "ensuite",
                "après",
                "avant",
            ],
        )
        || h.iter().any(|a| a.percent || a.multiplier || a.ratio)
    {
        return None;
    }
    let mut targets = q
        .split_whitespace()
        .filter(|w| w.len() > 1)
        .filter_map(Unit::from)
        .filter(|u| matches!(u.kind, "volume" | "mass" | "length"));
    let target = targets.next()?;
    if targets.next().is_some() {
        return None;
    }
    let mut time = None;
    let mut per_second = N::ZERO;
    let mut paths = Vec::new();
    for a in h {
        let unit = a.unit?;
        if unit.kind == "time" {
            if time.replace((a.n, unit)).is_some() {
                return None;
            }
        } else {
            let duration = period(a)?;
            if duration.kind != "time" || a.sid.is_none() {
                return None;
            }
            let speed = unit.convert(a.n, target)?.div(duration.factor)?;
            per_second = per_second.add(speed)?;
            paths.push((a.n, unit, duration));
        }
    }
    let (ticks, clock) = time?;
    let distance = per_second.mul(clock.factor)?.mul(ticks)?;
    Proof::check(
        Task::Parallel,
        "shared_duration",
        distance,
        "sum(rates)*duration",
        |x| {
            paths
                .into_iter()
                .try_fold(x, |left, (speed, unit, period)| {
                    let individual = clock.convert(ticks, period)?.mul(speed)?;
                    left.sub(unit.convert(individual, target)?)
                })
        },
    )
}
