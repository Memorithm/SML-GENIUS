use super::*;

fn name(s: &str) -> bool {
    !s.is_empty()
        && s.trim() == s
        && !s.contains("  ")
        && s.chars()
            .all(|c| c.is_alphabetic() || matches!(c, ' ' | '-' | '\'' | '’'))
        && s.chars().any(char::is_alphabetic)
        && !s.split_whitespace().any(|w| {
            matches!(
                w,
                "and"
                    | "or"
                    | "not"
                    | "except"
                    | "et"
                    | "ou"
                    | "sans"
                    | "hors"
                    | "sauf"
                    | "pas"
                    | "ni"
                    | "excluding"
                    | "only"
                    | "other"
            )
        })
}
fn year(s: &str) -> bool {
    s.len() == 4 && s.bytes().all(|c| c.is_ascii_digit()) && s != "0000"
}

pub(super) fn intent(q: &str) -> Result<Intent> {
    fn parse(s: &str) -> Option<(Goal, &str, &str, &str)> {
        if let Some(t) = s.strip_prefix("how much did ") {
            let (o, b) = t.split_once(" spend on ")?;
            let (i, y) = b.rsplit_once(" in ")?;
            Some((Goal::Spend, o, i, y))
        } else if let Some(t) = s.strip_prefix("how many ") {
            let (i, b) = t.split_once(" did ")?;
            let (o, y) = b.split_once(" buy in ")?;
            Some((Goal::Units, o, i, y))
        } else if let Some(t) = s.strip_prefix("combien de ") {
            let (b, y) = t.rsplit_once(" en ")?;
            let (i, o) = b.split_once(" pour ")?;
            Some((Goal::Units, o, i, y))
        } else {
            let t = s.strip_prefix("combien ")?;
            let (o, b) = t
                .split_once(" a-t-elle dépensé pour les ")
                .or_else(|| t.split_once(" a-t-il dépensé pour les "))?;
            let (i, y) = b.rsplit_once(" en ")?;
            Some((Goal::Spend, o, i, y))
        }
    }
    let text = q.trim().to_lowercase();
    let (goal, o, i, y) = parse(text.strip_suffix('?').ok_or(Refusal::Question)?.trim_end())
        .ok_or(Refusal::Question)?;
    if !name(o) || !name(i) || !year(y) {
        return Err(Refusal::Question);
    }
    Ok(Intent {
        goal,
        owner: o.to_owned(),
        item: i.to_owned(),
        period: y.to_owned(),
    })
}

fn cell(line_start: usize, raw: &str, field: Field) -> Result<Cell> {
    let s = raw.trim_matches([' ', '\t']);
    if s.is_empty() {
        return Err(Refusal::Missing);
    }
    let start = line_start + raw.len() - raw.trim_start_matches([' ', '\t']).len();
    Ok(Cell {
        field,
        start,
        end: start + s.len(),
    })
}
pub(super) fn document(model: &Model, i: &Intent, p: &str, d: &mut Decision) -> Result<()> {
    let mut at = 0;
    let mut seen = BTreeSet::new();
    for (row, line) in p.split_inclusive('\n').enumerate() {
        let text = line.strip_suffix('\n').unwrap_or(line);
        let text = text.strip_suffix('\r').unwrap_or(text);
        if text.is_empty() || text.contains('\r') {
            return Err(Refusal::Shape);
        }
        let mut start = at;
        at += line.len();
        if row == 0 {
            let mut fields = BTreeSet::new();
            for head in text.split('|') {
                let f = model.classify(head, &mut d.role_votes)?;
                if !fields.insert(f) {
                    return Err(Refusal::AmbiguousField);
                }
                d.headers.push(cell(start, head, f)?);
                start += head.len() + 1;
            }
            if [Field::Id, Field::Owner, Field::Period, Field::Item]
                .iter()
                .any(|k| !fields.contains(k))
            {
                return Err(Refusal::Missing);
            }
            if i.goal == Goal::Units && !fields.contains(&Field::Count)
                || i.goal == Goal::Spend
                    && !fields.contains(&Field::Amount)
                    && !(fields.contains(&Field::Count) && fields.contains(&Field::Price))
            {
                return Err(Refusal::Missing);
            }
            continue;
        }
        let mut cells = Vec::new();
        for (c, raw) in text.split('|').enumerate() {
            let role = d.headers.get(c).ok_or(Refusal::Shape)?.field;
            cells.push(cell(start, raw, role)?);
            start += raw.len() + 1;
        }
        if cells.len() != d.headers.len() {
            return Err(Refusal::Shape);
        }
        let mut r = Record {
            cells,
            selection: Selection::Included,
        };
        let val = |f| r.value(p, f).ok_or(Refusal::Missing);
        let id = val(Field::Id)?;
        if !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err(Refusal::Shape);
        }
        if !seen.insert(id.to_ascii_lowercase()) {
            return Err(Refusal::DuplicateId);
        }
        let owner = val(Field::Owner)?.to_lowercase();
        let item = val(Field::Item)?.to_lowercase();
        let period = val(Field::Period)?;
        if !name(&owner) || !name(&item) || !year(period) {
            return Err(Refusal::Shape);
        }
        r.selection = if owner != i.owner {
            Selection::OtherOwner
        } else if period != i.period {
            Selection::OtherPeriod
        } else if item != i.item {
            Selection::OtherItem
        } else {
            Selection::Included
        };
        d.records.push(r)
    }
    if !d.records.iter().any(|r| r.selection == Selection::Included) {
        return Err(Refusal::Missing);
    }
    Ok(())
}
