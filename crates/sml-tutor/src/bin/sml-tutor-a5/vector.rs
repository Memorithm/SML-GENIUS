// Shared A10 word hashing and model layout. Hash collisions are intentional.
pub const N: usize = 1 << 17;
pub const DIM: usize = 128;
pub const TRI: usize = 1 << 24;
pub fn key(word: &str) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for b in word.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x100000001b3);
    }
    h ^= h >> 32;
    h.wrapping_mul(0x9e3779b97f4a7c15)
}
pub fn index(k: u64) -> usize {
    (k as usize) & (N - 1)
}
pub fn informative(w: &str) -> bool {
    w.len() >= 3
        && w.len() <= 64
        && !matches!(
            w,
            "the"
                | "and"
                | "that"
                | "for"
                | "from"
                | "was"
                | "has"
                | "are"
                | "had"
                | "were"
                | "with"
                | "this"
                | "which"
                | "its"
                | "also"
                | "his"
                | "her"
                | "their"
                | "they"
                | "been"
                | "not"
                | "but"
                | "she"
                | "into"
                | "who"
                | "one"
                | "les"
                | "des"
                | "dans"
                | "pour"
                | "une"
                | "que"
                | "qui"
                | "sur"
                | "est"
                | "son"
                | "par"
                | "aux"
                | "avec"
                | "ses"
                | "sont"
                | "comme"
                | "cette"
                | "été"
                | "plus"
                | "entre"
                | "lors"
                | "pas"
                | "elle"
                | "après"
                | "ces"
                | "dont"
                | "deux"
        )
}
