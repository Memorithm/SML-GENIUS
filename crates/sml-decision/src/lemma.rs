//! Shared inflection rules. No dependency on either meaning or lexicon construction.
/// Suffix rules tried in order for a word missing from the lexicon.
pub const LEMMA_RULES: [(&str, &str); 7] = [
    ("ies", "y"),
    ("es", ""),
    ("s", ""),
    ("ed", ""),
    ("ed", "e"),
    ("ing", ""),
    ("ing", "e"),
];

/// Lemma candidates of an inflected word, in rule order.
pub fn lemma_candidates(word: &str) -> Vec<String> {
    LEMMA_RULES
        .iter()
        .filter_map(|(suf, rep)| {
            let stem = word.strip_suffix(suf)?;
            (stem.len() >= 2).then(|| format!("{stem}{rep}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn lexicon_and_meaning_share_ordered_lookup_and_prefer_exact_forms() {
        let codes = crate::dec6_lexicon::lexicon_codes("city\t1\t-\t-\ncitie\t2\t-\t-\n").unwrap();
        assert_eq!(
            crate::dec6_lexicon::lemma_candidates("cities"),
            ["city", "citi", "citie"]
        );
        assert!(codes.code("city").is_some());
        assert_eq!(codes.code("cities"), codes.code("city"));
        let exact = crate::dec5_meaning::WordCodes::from_codes(
            [("city".to_string(), 1), ("cities".to_string(), 2)].into(),
            true,
        );
        assert_eq!(exact.code("cities"), Some(2));
        assert_eq!(exact.code("unknown"), None);
    }
}
