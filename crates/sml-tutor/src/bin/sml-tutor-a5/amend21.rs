//! Parse explicit multi-sentence location corrections. A parse failure
//! for the named subject must not resurrect its earlier state.
use super::*;

pub(super) fn signal(s: &str) -> bool {
    let s = folded(s);
    strip_any(
        &s,
        &[
            "je rectifie ",
            "je corrige ",
            "je me suis trompé.",
            "je me suis trompée.",
            "rectification.",
            "correction.",
            "i was mistaken.",
            "i was wrong.",
            "my earlier note was wrong.",
            "my previous message was wrong.",
            "i need to correct ",
        ],
    )
    .is_some()
}

pub(super) fn normalize(s: &str, key: &str) -> std::result::Result<Option<String>, ()> {
    if !signal(s) || !format!(" {} ", norm(s)).contains(&format!(" {} ", norm(key))) {
        return Ok(None);
    }
    let (_, body) = s.split_once(". ").ok_or(())?;
    if body.contains(['.', '?', '!', '[', ']']) {
        return Err(());
    }
    let body = body.trim();
    let (subject, place, start, old) = if let Some(part) = opening(body, &["c'est à ", "c’est à "])
    {
        let (place, rest) = part.split_once(" que ").ok_or(())?;
        let (subject, rest) = rest.split_once(" est ").ok_or(())?;
        let (state, rest) = rest.split_once(" depuis le ").ok_or(())?;
        if !matches!(
            state,
            "amarré"
                | "amarrée"
                | "situé"
                | "située"
                | "installé"
                | "installée"
                | "basé"
                | "basée"
                | "localisé"
                | "localisée"
        ) {
            return Err(());
        }
        let (d, old) = rest
            .split_once(", pas à ")
            .or_else(|| rest.split_once(", et non à "))
            .ok_or(())?;
        (subject, place, d, old)
    } else if let Some((subject, rest)) = body
        .split_once(" was actually in ")
        .or_else(|| body.split_once(" was in "))
        .or_else(|| body.split_once(" has been in "))
    {
        let (place, rest) = rest
            .split_once(" from ")
            .or_else(|| rest.split_once(" since "))
            .ok_or(())?;
        let (d, old) = rest
            .split_once(", rather than ")
            .or_else(|| rest.split_once(", not "))
            .ok_or(())?;
        (subject, place, d, old)
    } else if let Some((subject, rest)) = body
        .split_once(" se trouve à ")
        .or_else(|| body.split_once(" est à "))
    {
        let (place, rest) = rest.split_once(" depuis le ").ok_or(())?;
        let (d, old) = rest
            .split_once(", et non à ")
            .or_else(|| rest.split_once(", pas à "))
            .ok_or(())?;
        (subject, place, d, old)
    } else {
        return Err(());
    };
    if folded(subject) != key {
        return Ok(None);
    }
    let day = calendar(start)
        .or_else(|| sessions::absolute(start))
        .and_then(reason16::iso)
        .ok_or(())?;
    if words(place).chain(words(old)).any(|w| {
        matches!(
            w.as_str(),
            "maybe"
                | "probably"
                | "probablement"
                | "or"
                | "ou"
                | "and"
                | "et"
                | "perhaps"
                | "possibly"
                | "pas"
                | "not"
        )
    }) {
        return Err(());
    }
    let place = clean(place).ok_or(())?;
    let old = clean(old).ok_or(())?;
    Ok(Some(format!(
        "Correction for {day}: {key} is in {place} instead of {old}"
    )))
}
