//! Independent source contract and decimal oracle. Neither the learner's
//! votes nor the candidate's arithmetic outputs enter source qualification.
use super::{
    program::{Op, Type},
    *,
};

/// Single source of truth for both source verification and exhaustive
/// review. Learners can vote on a label, never change the contract.
pub(super) const CONTRACT: &[(&str, Field)] = &[
    ("id", Field::Id),
    ("line id", Field::Id),
    ("reference", Field::Id),
    ("référence", Field::Id),
    ("référence ligne", Field::Id),
    ("acheteur", Field::Owner),
    ("client", Field::Owner),
    ("buyer", Field::Owner),
    ("buyer name", Field::Owner),
    ("nom acheteur", Field::Owner),
    ("année", Field::Period),
    ("période", Field::Period),
    ("year", Field::Period),
    ("purchase year", Field::Period),
    ("année d'achat", Field::Period),
    ("produit", Field::Item),
    ("article", Field::Item),
    ("item", Field::Item),
    ("product", Field::Item),
    ("product category", Field::Item),
    ("type de produit", Field::Item),
    ("quantité", Field::Count),
    ("quantity", Field::Count),
    ("units", Field::Count),
    ("units purchased", Field::Count),
    ("quantité achetée", Field::Count),
    ("unit price", Field::Price),
    ("price per unit", Field::Price),
    ("prix unitaire", Field::Price),
    ("tarif unitaire", Field::Price),
    ("amount", Field::Amount),
    ("total", Field::Amount),
    ("line amount", Field::Amount),
    ("montant", Field::Amount),
    ("montant total", Field::Amount),
];
fn approved(s: &str) -> Result<Field> {
    let name = s.trim().to_lowercase();
    CONTRACT
        .iter()
        .find_map(|&(label, role)| (label == name).then_some(role))
        .ok_or(Refusal::UnverifiedField)
}
fn numeric(t: &str) -> Result<&str> {
    // Bound decimal school arithmetic before any multiplication, including
    // values used only for checking explicit and derived totals.
    if t.is_empty() || t.len() > 155 || !t.bytes().all(|c| c.is_ascii_digit()) {
        return Err(Refusal::UnsupportedNumber);
    }
    let raw = t.trim_start_matches('0');
    let t = if raw.is_empty() { "0" } else { raw };
    const MAX:&str="13407807929942597099574024998205846127479365820592393377723561443721764030073546976801874298166903427690031858186486050853753882811946569946433649006084095";
    if t.len() == MAX.len() && t > MAX {
        return Err(Refusal::UnsupportedNumber);
    }
    Ok(t)
}
fn money(s: &str) -> Result<(&str, &str)> {
    let (a, b) = s.split_once(' ').ok_or(Refusal::Dimension)?;
    if !matches!(b, "EUR" | "USD" | "GBP" | "CAD" | "CHF") {
        return Err(Refusal::Dimension);
    }
    Ok((numeric(a)?, b))
}

/// Both inputs are normalized by money(). Without a count, check only
/// whether an unsigned whole-unit purchase is possible. Never derive a count.
fn compatible_amount(total: &str, price: &str) -> bool {
    if price == "0" || total == "0" {
        return total == "0";
    }
    // Decimal remainder only. Before bringing down a digit the remainder
    // is below price, so one extra digit and at most nine subtractions suffice.
    let mut divisor = vec![0];
    divisor.extend(price.bytes().map(|d| d - b'0'));
    let mut remainder = vec![0u8; divisor.len()];
    for digit in total.bytes() {
        remainder.rotate_left(1);
        remainder[price.len()] = digit - b'0';
        while remainder >= divisor {
            let mut borrow = 0;
            for (r, &p) in remainder.iter_mut().zip(&divisor).rev() {
                let sub = p + borrow;
                borrow = u8::from(*r < sub);
                *r = *r + 10 * borrow - sub;
            }
        }
    }
    remainder.iter().all(|&d| d == 0)
}

pub(in crate::episodic::operations::extended::ir) fn arithmetic(
    a: &str,
    b: &str,
    product: bool,
) -> String {
    let digits = |s: &str| {
        s.bytes()
            .rev()
            .map(|n| u32::from(n - b'0'))
            .collect::<Vec<_>>()
    };
    let x = digits(a);
    let y = digits(b);
    let mut out = vec![0u32; x.len() + y.len() + 1];
    if product {
        for (i, u) in x.iter().enumerate() {
            for (j, v) in y.iter().enumerate() {
                out[i + j] += u * v;
            }
        }
    } else {
        for terms in [&x, &y] {
            for (s, v) in out.iter_mut().zip(terms) {
                *s += v;
            }
        }
    }
    for i in 0..out.len() - 1 {
        out[i + 1] += out[i] / 10;
        out[i] %= 10;
    }
    while out.len() > 1 && out.last() == Some(&0) {
        out.pop();
    }
    out.into_iter()
        .rev()
        .map(|n| char::from(b'0' + n as u8))
        .collect()
}

fn question_matches(q: &str, goal: Goal, o: &str, x: &str, t: &str) -> bool {
    let ask = q.trim().trim_end_matches('?').trim_end().to_lowercase();
    match goal {
        Goal::Units => {
            ask == format!("how many {x} did {o} buy in {t}")
                || ask == format!("combien de {x} pour {o} en {t}")
        }
        Goal::Spend => {
            ask == format!("how much did {o} spend on {x} in {t}")
                || ask == format!("combien {o} a-t-elle dépensé pour les {x} en {t}")
                || ask == format!("combien {o} a-t-il dépensé pour les {x} en {t}")
        }
    }
}
/// Re-read by raw columns. Reconstruct the question from each possible scope,
/// validate spans by pointer offset, and compute a separate row-wise oracle.
pub(super) fn check_sources(q: &str, p: &str, i: &Intent, d: &Decision) -> Result<String> {
    let mut lines = p.lines();
    let titles = lines
        .next()
        .ok_or(Refusal::Missing)?
        .split('|')
        .map(str::trim)
        .collect::<Vec<_>>();
    let mut keys = BTreeMap::new();
    let matches = |raw: &str, c: &Cell| {
        c.start == raw.as_ptr() as usize - p.as_ptr() as usize && c.end == c.start + raw.len()
    };
    if titles.len() != d.headers.len() || lines.clone().count() != d.records.len() {
        return Err(Refusal::Shape);
    }
    for (idx, (&name, c)) in titles.iter().zip(&d.headers).enumerate() {
        let key = approved(name)?;
        if key != c.field || !matches(name, c) || keys.insert(key, idx).is_some() {
            return Err(Refusal::Binding);
        }
    }
    let mut expected = String::from("0");
    let mut unit = None;
    let mut included = 0;
    for (line, row) in lines.zip(&d.records) {
        let cols = line.split('|').map(str::trim).collect::<Vec<_>>();
        if cols.len() != keys.len() || row.cells.len() != keys.len() {
            return Err(Refusal::Shape);
        }
        for (&field, &index) in &keys {
            let c = row.cells.get(index).ok_or(Refusal::Binding)?;
            if c.field != field || !matches(cols[index], c) {
                return Err(Refusal::Binding);
            }
        }
        let value = |k| keys.get(&k).map(|&j| cols[j]);
        let o = value(Field::Owner).ok_or(Refusal::Missing)?.to_lowercase();
        let x = value(Field::Item).ok_or(Refusal::Missing)?.to_lowercase();
        let t = value(Field::Period).ok_or(Refusal::Missing)?;
        let selected = question_matches(q, i.goal, &o, &x, t);
        if (row.selection == Selection::Included) != selected {
            return Err(Refusal::Binding);
        }
        if !selected {
            continue;
        }
        if (o, x, t) != (i.owner.clone(), i.item.clone(), i.period.as_str()) {
            return Err(Refusal::Binding);
        }
        included += 1;
        let qty = value(Field::Count).map(numeric).transpose()?;
        let amount = value(Field::Amount).map(money).transpose()?;
        let price = value(Field::Price).map(money).transpose()?;
        let computed = match (qty, price) {
            (Some(n), Some((u, _))) => Some(arithmetic(n, u, true)),
            _ => None,
        };
        if let (Some((total, c)), Some((rate, k))) = (amount, price) {
            if k != c {
                return Err(Refusal::Dimension);
            }
            let consistent = match computed.as_deref() {
                Some(value) => value == total,
                None => compatible_amount(total, rate),
            };
            if !consistent {
                return Err(Refusal::Conflict);
            }
        }
        let row_value = match i.goal {
            Goal::Units => qty.ok_or(Refusal::Missing)?,
            Goal::Spend => {
                let (_, ccy) = amount.or(price).ok_or(Refusal::Missing)?;
                if unit.replace(ccy).is_some_and(|prev| prev != ccy) {
                    return Err(Refusal::Dimension);
                }
                computed
                    .as_deref()
                    .or(amount.map(|s| s.0))
                    .ok_or(Refusal::Missing)?
            }
        };
        expected = arithmetic(&expected, row_value, false);
    }
    if included == 0 {
        return Err(Refusal::Missing);
    }
    Ok(expected)
}

/// Reconstruct the required set of operands and check every typed edge.
/// Each source and each row is consumed exactly once, with no dangling node.
pub(super) fn check_graph(p: &str, i: &Intent, d: &Decision, unit: &str) -> Result<()> {
    let bad = Refusal::Program;
    let mut need = BTreeSet::new();
    for (j, r) in d.records.iter().enumerate() {
        if r.selection != Selection::Included {
            continue;
        }
        if i.goal == Goal::Units {
            need.insert((j, Field::Count));
        } else if r.cell(Field::Amount).is_some() {
            need.insert((j, Field::Amount));
        } else {
            need.insert((j, Field::Count));
            need.insert((j, Field::Price));
        }
    }
    let expected = match i.goal {
        Goal::Units if unit == i.item => Type::Units,
        Goal::Spend => Type::Currency,
        _ => return Err(bad),
    };
    let mut live = BTreeSet::new();
    let g = &d.graph;
    for (index, n) in g.iter().enumerate() {
        match n.op {
            Op::Source { row, field } => {
                if !need.remove(&(row, field)) {
                    return Err(bad);
                }
                let correct = match field {
                    Field::Count => Type::Units,
                    Field::Price | Field::Amount => {
                        let raw = d.records[row].value(p, field).ok_or(bad)?;
                        if money(raw)?.1 != unit {
                            return Err(Refusal::Dimension);
                        }
                        if field == Field::Price {
                            Type::CurrencyPerUnit
                        } else {
                            Type::Currency
                        }
                    }
                    _ => return Err(bad),
                };
                if n.dimension != correct {
                    return Err(bad);
                }
            }
            Op::Extend { count, price } => {
                if !live.remove(&count) || !live.remove(&price) || n.dimension != Type::Currency {
                    return Err(bad);
                }
                if !matches!((g[count].op,g[price].op),
                    (Op::Source{row:x,field:Field::Count},Op::Source{row:y,field:Field::Price}) if x==y)
                {
                    return Err(bad);
                }
            }
            Op::Combine { left, right } => {
                if !live.remove(&left)
                    || !live.remove(&right)
                    || n.dimension != expected
                    || g[left].dimension != expected
                    || g[right].dimension != expected
                {
                    return Err(bad);
                }
            }
        }
        live.insert(index);
    }
    if !need.is_empty()
        || live.len() != 1
        || !live.contains(&d.root.ok_or(bad)?)
        || g.last().ok_or(bad)?.dimension != expected
    {
        return Err(bad);
    }
    Ok(())
}
