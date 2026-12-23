// A13. All statistical decisions run locally. Neither candidate answers nor
// verifier outputs are fed into the index as observations.
use super::a12::{body, language, missing_text};
use super::*;
#[path = "align17.rs"]
mod align;
#[path = "bounds15.rs"]
mod bounds;
#[path = "judge14.rs"]
mod judge;
#[path = "learn16.rs"]
mod learn;
#[path = "path17.rs"]
mod path17;
#[path = "plan18.rs"]
mod plan18;
#[path = "reason16.rs"]
mod reason16;
#[path = "span13.rs"]
mod span;
#[path = "temporal20.rs"]
mod temporal;
pub(crate) use temporal::chronology;
#[path = "writer13.rs"]
mod writer;
use span::{norm, Query, Sample, Weights};
pub(crate) struct Decoder {
    models: [Weights; 2],
    judge: Option<judge::Judge>,
    reasoning: Option<learn::Model>,
    aligner: Option<align::Aligner>,
    planner: Option<plan18::Planner>,
    strict: bool,
    editor: Option<bounds::Editor>,
    mode: Mode,
    writer: writer::Writer,
    specific: [span::Specificity; 2],
}
pub(crate) struct Reply {
    pub(crate) raw: String,
    pub(crate) verified: (String, usize),
}
pub(super) fn load(root: &Path, mode: Mode) -> Result<Decoder> {
    let p = root.join("spans.bin");
    let size = 8 + 8 * (3 * span::DIM + span::SUPPORT + 1);
    if !fs::symlink_metadata(root)?.is_dir()
        || !fs::symlink_metadata(&p)?.is_file()
        || fs::metadata(&p)?.len() != size as u64
    {
        return Err("bad A13 weights".into());
    }
    let b = fs::read(&p)?;
    if Digest::of(&b).to_hex() != "857e3d843c5ed4bc555f2c2fe31fd8271a85533372827906a808677aaaa9c7aa"
        || !b.starts_with(b"SML13J01")
    {
        return Err("unknown A13 weights".into());
    }
    let mut v = b[8..]
        .chunks_exact(4)
        .map(|a| f32::from_le_bytes(a.try_into().unwrap()));
    let models = std::array::from_fn(|_| Weights {
        span: v.by_ref().take(3 * span::DIM).collect(),
        verify: std::array::from_fn(|_| v.next().unwrap()),
        cutoff: v.next().unwrap(),
    });
    let f = root.join("anchors.bin");
    if !fs::symlink_metadata(&f)?.is_file() || fs::metadata(&f)?.len() != 2097168 {
        return Err("bad A13 frequencies".into());
    }
    let b = fs::read(&f)?;
    if Digest::of(&b).to_hex() != "63c6d050780a053aa6a44623ba666c59346b7848a8d3aa9628d8567829ae51da"
    {
        return Err("unknown A13 frequencies".into());
    }
    let mut v = b[8..]
        .chunks_exact(4)
        .map(|a| f32::from_le_bytes(a.try_into().unwrap()));
    let specific = std::array::from_fn(|_| span::Specificity {
        idf: v.by_ref().take(span::VOCAB).collect(),
        cutoff: v.next().unwrap(),
    });
    let judge = if mode.edited() || matches!(mode, Mode::A14 | Mode::A14Wide) {
        let path = root.join("judge.bin");
        let meta = fs::symlink_metadata(&path)?;
        if !meta.is_file() || meta.len() != 28290 {
            return Err("invalid A14 size".into());
        }
        let blob = fs::read(path)?;
        if Digest::of(&blob).to_hex()
            != "4b32ec8198b1aa185f00d7bf515a53bdbd777627503f3de77bdce6d42847b9ff"
        {
            return Err("unknown A14 weights".into());
        }
        Some(judge::Judge::read(&blob).ok_or("invalid A14 model")?)
    } else {
        None
    };
    let editor = if mode.edited() {
        let path = root.join("editor.bin");
        let meta = fs::symlink_metadata(&path)?;
        if !meta.is_file() || meta.len() != 1048608 {
            return Err("invalid editor size".into());
        }
        let blob = fs::read(path)?;
        if Digest::of(&blob).to_hex()
            != "0bd79dfd8858165c1708e9f2f3f9029e2058f882bcc80208e1cf2b436a386e2e"
        {
            return Err("unknown A15 weights".into());
        }
        Some(bounds::Editor::read(&blob).ok_or("invalid editor")?)
    } else {
        None
    };
    let reasoning = if mode.reasoning() {
        let path = root.join("reason.bin");
        let meta = fs::symlink_metadata(&path)?;
        if !meta.is_file() || meta.len() != 114820 {
            return Err("invalid A16 size".into());
        }
        let bytes = fs::read(path)?;
        if Digest::of(&bytes).to_hex()
            != "d577db575cacf88202f7a688de5e6128a7202e45dcd5117f1158d91acb2eed89"
        {
            return Err("unknown A16 weights".into());
        }
        Some(learn::Model::read(&bytes).ok_or("invalid A16 model")?)
    } else {
        None
    };
    let aligner = if mode.alignment() {
        let path = root.join("align.bin");
        let meta = fs::symlink_metadata(&path)?;
        if !meta.is_file() || meta.len() != align::BYTES as u64 {
            return Err("invalid A17 size".into());
        }
        let b = fs::read(path)?;
        if Digest::of(&b).to_hex()
            != "d2e8937ed564d4d24133a9ae5ab3be5faf72945c9fceb8b50a251398f1f957b5"
        {
            return Err("unknown A17 weights".into());
        }
        Some(align::Aligner::decode(&b).ok_or("invalid A17 model")?)
    } else {
        None
    };
    let planner = if mode.planner() {
        let path = root.join("plan.bin");
        let meta = fs::symlink_metadata(&path)?;
        if !meta.is_file() || meta.len() != plan18::SIZE as u64 {
            return Err("invalid A18 size".into());
        }
        let bytes = fs::read(path)?;
        if Digest::of(&bytes).to_hex()
            != "701b6e4a4adf5d310b457d6c3c5903b35b0f7b4474811883420969fe97e63d22"
        {
            return Err("unknown A18 weights".into());
        }
        Some(plan18::Planner::decode(&bytes).ok_or("invalid A18 model")?)
    } else {
        None
    };
    Ok(Decoder {
        planner,
        aligner,
        reasoning,
        editor,
        mode,
        models,
        judge,
        strict: mode.reasoning() || matches!(mode, Mode::A14 | Mode::A15 | Mode::Support),
        writer: writer::Writer::load(&root.join("discourse.bin"), mode)?,
        specific,
    })
}
fn has(q: &str, terms: &[&str]) -> bool {
    q.split_whitespace().any(|w| terms.contains(&w))
}
fn abstain(s: &str) -> bool {
    matches!(s, UNKNOWN | "I don't know.")
}
fn guarded(q: &str, s: &str) -> bool {
    let q = norm(q);
    let compact = s.split(" [").next().unwrap_or("");
    let v = norm(compact);
    let amount = has(
        &q,
        &[
            "total",
            "sum",
            "somme",
            "difference",
            "différence",
            "écart",
            "combien",
            "cost",
            "price",
            "coût",
            "prix",
            "amount",
        ],
    ) || q.contains("how many");
    if amount
        && !compact.chars().any(|c| c.is_ascii_digit())
        && !has(
            &v,
            &[
                "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
                "zero", "deux", "trois", "quatre", "cinq", "aucun", "none",
            ],
        )
    {
        return false;
    }
    true
}
fn aggregation(q: &str) -> bool {
    has(
        q,
        &[
            "total",
            "combined",
            "ensemble",
            "solde",
            "écart",
            "altogether",
            "différence",
            "difference",
            "restant",
            "remaining",
            "somme",
            "cumul",
        ],
    )
}
fn time_scoped(q: &str) -> bool {
    has(
        q,
        &[
            "during", "before", "after", "between", "durant", "pendant", "entre", "avant", "après",
        ],
    ) || (has(
        q,
        &[
            "first",
            "last",
            "premiers",
            "premières",
            "derniers",
            "dernières",
        ],
    ) && has(
        q,
        &[
            "days", "weeks", "months", "years", "jours", "semaines", "mois", "ans",
        ],
    ))
}
struct Proposal<'a> {
    id: u64,
    s: &'a str,
    doc: &'a str,
    text: &'a str,
    score: f32,
    m: usize,

    p: f32,
}
impl Decoder {
    pub(crate) fn answer(
        &self,
        x: &Index,
        q: &str,
        ids: &[u64],
        cap: usize,
        base: (String, usize),
    ) -> Reply {
        let fr = language(q);
        let na = missing_text(fr);
        let query = norm(q);
        let qa = Query::new(q);
        let personal = has(
            &query,
            &["my", "i", "me", "mon", "ma", "mes", "je", "j", "mine"],
        );
        let model = &self.models[usize::from(!fr)];
        let mut proposals = vec![];
        let mut seen = BTreeSet::new();
        for &id in ids.iter().take(16) {
            let (doc, user) = body(&x.docs[&id].text);
            if user == Some(false) && personal {
                continue;
            }
            for s in selector::phrases(doc) {
                if s.len() > cap || !seen.insert(s) {
                    continue;
                }
                let (m, _) = qa.overlap(s);
                if m == 0 {
                    continue;
                }
                let Some((lo, hi, p)) = Sample::new(&qa, s).prediction(&model.span) else {
                    continue;
                };
                let text = &s[lo..hi];
                if text.len() > 128 || norm(text).is_empty() {
                    continue;
                }
                let z = span::evidence(&qa, s);
                let score = span::logit(&model.verify, &z) + 1.2 * p.max(1e-6).ln();
                proposals.push(Proposal {
                    id,
                    s,
                    doc: if doc.len() <= cap { doc } else { s },
                    text,
                    score,
                    m,

                    p,
                });
            }
        }
        proposals.sort_by(|x, y| y.score.total_cmp(&x.score));
        let mut raw = proposals
            .first()
            .map_or_else(|| na.to_owned(), |p| format!("{} [#{}]", p.text, p.id));
        let suffix = base.0.split_once(" [").map_or("", |(_, s)| s);
        let computed = !abstain(&base.0)
            && (!suffix.starts_with('#') || suffix.contains(" • ") || base.0.starts_with("1. "));
        let skip = aggregation(&query)
            || has(
                &query,
                &[
                    "why",
                    "pourquoi",
                    "deduce",
                    "infer",
                    "déduire",
                    "choisir",
                    "choose",
                    "compare",
                    "résume",
                    "summarize",
                ],
            );
        let scoped =
            time_scoped(&query) && has(&query, &["many", "much", "combien", "total", "amount"]);
        let verified = if let Some(report) = self.writer.report(x, q, cap) {
            report
        } else if computed {
            base
        } else if let Some(judge) = self.judge.as_ref().filter(|_| {
            fr && !personal
                && !skip
                && !scoped
                && !request(q)
                && !time_scoped(&query)
                && !has(&query, &["depuis", "restant", "reste", "actuellement"])
                && ids
                    .iter()
                    .any(|id| x.docs[id].text.split_whitespace().take(12).count() >= 12)
        }) {
            // Reserve operations and personal history for the existing dialogue paths.
            let prior = if !abstain(&base.0) && guarded(q, &base.0) {
                Some(base)
            } else {
                self.accept(&proposals, q, model, personal)
            };
            let ctx = judge::Context::new(q, model, &self.specific[0]);
            let items = ids
                .iter()
                .take(16)
                .map(|id| (*id, body(&x.docs[id].text).0));
            match judge.best(items, &ctx, cap) {
                None => {
                    raw = na.into();
                    (na.into(), 0)
                }
                Some(best) => {
                    let proposal = format!("{} [#{}]", best.text, best.id);
                    let same = proposal == raw;
                    raw = proposal;
                    let old = prior.filter(|v| v.0.ends_with(&format!(" [#{}]", best.id)));
                    // The prior and the reranker can disagree about boundaries.
                    // Give precedence to an already verified span from the same
                    // document when both have sufficient support.
                    let agreement =
                        old.as_ref().is_some_and(|v| v.0 == raw) || old.is_none() && same;
                    let acceptable = judge.admit(&best, old.is_some(), agreement)
                        && (!self.strict || ctx.anchored(best.support, old.is_some()));
                    if let Some(editor) = &self.editor {
                        let broad = self.mode == Mode::A15Wide;
                        let cut = editor.policy[usize::from(broad)];
                        let score = if broad {
                            bounds::route(best.relevance, best.rank)
                        } else {
                            best.rank
                        };
                        let extra = best.relevance >= cut.support
                            && score >= cut.floor
                            && bounds::backed(&ctx.document(best.support));
                        if !acceptable && !extra {
                            (na.into(), 0)
                        } else {
                            let tag = format!(" [#{}]", best.id);
                            let old_span = old
                                .as_ref()
                                .and_then(|v| v.0.strip_suffix(&tag))
                                .filter(|&t| best.support.contains(t));
                            let seed = old_span.unwrap_or(best.text);
                            let valid = |text: &str| {
                                !text.is_empty()
                                    && !text.contains(['[', ']', '?', '!'])
                                    && best.support.contains(text)
                                    && guarded(q, text)
                                    && !format!(" {query} ").contains(&format!(" {} ", norm(text)))
                            };
                            let revised = (self.mode != Mode::Support)
                                .then(|| editor.rank(q, best.support, seed))
                                .flatten()
                                .filter(|v| v.gain > cut.min_gain && valid(v.text));
                            let text = revised.map_or(seed, |r| r.text);
                            if valid(text) && best.support.len() <= cap {
                                (format!("{text}{tag}"), best.support.len())
                            } else {
                                (na.into(), 0)
                            }
                        }
                    } else if !acceptable {
                        (na.into(), 0)
                    } else if let Some(reference) = old {
                        reference
                    } else if best.support.contains(best.text)
                        && guarded(q, best.text)
                        && !format!(" {query} ").contains(&format!(" {} ", norm(best.text)))
                    {
                        (raw.clone(), best.support.len())
                    } else {
                        (na.into(), 0)
                    }
                }
            }
        } else if scoped || skip {
            (na.into(), 0)
        } else if !abstain(&base.0) && guarded(q, &base.0) {
            base
        } else {
            self.accept(&proposals, q, model, personal)
                .unwrap_or_else(|| (na.into(), 0))
        };
        let verified = if let Some(m) = &self.reasoning {
            let plan = (self.mode != Mode::Verify)
                .then(|| reason16::run(m, x, q, ids, cap, fr))
                .flatten();
            if let Some(result) = plan {
                // Keep an existing explained calculation when the new plan also
                // succeeded, except when an explicit explanation was requested.
                if computed && !abstain(&verified.0) && !abstain(&result.0) && !request(q) {
                    verified
                } else {
                    result
                }
            } else if self.mode != Mode::Plan
                && abstain(&verified.0)
                && personal
                && !skip
                && !scoped
                && !request(q)
                && !time_scoped(&query)
            {
                reason16::rescue(m, x, q, &proposals, &self.specific[usize::from(!fr)])
                    .unwrap_or(verified)
            } else {
                verified
            }
        } else {
            verified
        };
        let verified = self
            .aligner
            .as_ref()
            .and_then(|model| {
                let model_span = &self.models[usize::from(!fr)];
                let lookup =
                    path17::Lookup::new(x, q, ids, model, &self.specific[usize::from(!fr)]);
                if self.mode != Mode::Read17 {
                    if let Some(result) = lookup.compose(cap, fr, abstain(&verified.0)) {
                        return Some(result);
                    }
                }
                if self.mode != Mode::Pair17
                    && personal
                    && abstain(&verified.0)
                    && !scoped
                    && !skip
                    && !request(q)
                    && !time_scoped(&query)
                {
                    return lookup.extract(cap, model_span);
                }
                None
            })
            .unwrap_or(verified);
        // A20 adds a time-scoped read. Unrelated requests retain all of A19.
        let prior_mode = if self.mode.temporal() {
            Mode::A19
        } else {
            self.mode
        };
        let verified = if let (Some(planner), Some(aligner)) = (&self.planner, &self.aligner) {
            path17::Lookup::new(x, q, ids, aligner, &self.specific[usize::from(!fr)])
                .quantity(planner, cap, fr, prior_mode, &verified.0)
                .unwrap_or(verified)
        } else {
            verified
        };
        let verified = if self.mode.temporal() {
            let old = temporal::answer(x, q, cap, fr, self.mode != Mode::A20State, &verified.0)
                .unwrap_or(verified);
            if self.mode.indirect() || matches!(self.mode, Mode::A21Link | Mode::A21) {
                temporal::across_mode(x, q, cap, self.mode).unwrap_or(old)
            } else {
                old
            }
        } else {
            verified
        };
        Reply { raw, verified }
    }
    pub(crate) fn audit(&self, x: &Index, q: &str, ids: &[u64]) -> Option<Vec<u64>> {
        if self.mode != Mode::Audit17 {
            return None;
        }
        Some(
            path17::Lookup::new(
                x,
                q,
                ids,
                self.aligner.as_ref()?,
                &self.specific[usize::from(!language(q))],
            )
            .ranked(),
        )
    }
    fn accept(
        &self,
        ps: &[Proposal<'_>],
        q: &str,
        w: &Weights,
        personal: bool,
    ) -> Option<(String, usize)> {
        let content = Query::new(q);
        let idf = &self.specific[usize::from(!language(q))];
        let top = ps.first()?;
        let key = norm(top.text);
        let (found, ratio) = idf.alignment(&content, top.s);
        let (article, coverage) = idf.alignment(&content, top.doc);
        let document_backing = top.doc.len() <= 1024 && article >= idf.cutoff;
        let names = q
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .skip(1)
            .filter(|w| w.chars().count() >= 3 && w.chars().next().is_some_and(char::is_uppercase))
            .map(str::to_lowercase)
            .collect::<BTreeSet<_>>();
        let mut present = 0;
        for n in &names {
            if words(top.doc).any(|w| w == *n) {
                present += 1
            }
        }
        let anchored = present > 0 && present == names.len();
        let topic_named = anchored && (top.m >= 2 || found >= 0.65 * idf.cutoff);
        let topical = (found >= idf.cutoff && top.m >= 2)
            || (document_backing && top.m >= 2 && found >= 0.6 * idf.cutoff)
            || (topic_named && (coverage >= 0.45 || found >= 0.72 * idf.cutoff));
        if !topical
            || top.p < 0.03
            || top.score < w.cutoff - 5.0
            || format!(" {} ", norm(q)).contains(&format!(" {key} "))
            || !guarded(q, top.text)
        {
            return None;
        }
        let query = norm(q);
        if has(&query, &["remaining", "left", "restant", "reste"])
            && !has(&norm(top.s), &["remaining", "left", "restant", "reste"])
        {
            return None;
        }
        if personal {
            if present != names.len()
                || top.p < 0.12
                || top.m < 2
                || !admissible(q, top.s, top.text)
            {
                return None;
            }
            // For a duration question, check that the object itself is grounded.
            // Shared adjectives or verbs alone do not identify the activity.
            let duration = query.starts_with("how long ") || query.starts_with("combien de temps ");
            if (duration || query.starts_with("when ") || query.starts_with("quand "))
                && !content.final_topic(top.s)
            {
                return None;
            }
            if (ratio < 0.72 && (!anchored || coverage < 0.82 || !document_backing))
                || !a12::compatible(q, top.s, top.text)
            {
                return None;
            }
        }
        if ps
            .iter()
            .skip(1)
            .any(|t| top.score - t.score < 0.2 && norm(t.text) != key)
        {
            return None;
        }
        Some((format!("{} [#{}]", top.text, top.id), top.doc.len()))
    }
}

pub(crate) fn imperative(q: &str) -> bool {
    matches!(
        words(q).next().as_deref(),
        Some("présente" | "outline" | "brief" | "describe" | "report" | "bilan")
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn confidence_is_normalized_and_uses_source_offsets() {
        let s = "Sur l’île, Zoé a reçu 20 €. ";
        let q = Query::new("Qui a reçu 20 € ?");
        let sample = Sample::new(&q, s);
        let ps = sample.distribution(&vec![0.; 3 * span::DIM]);
        let total = ps.iter().map(|t| t.2).sum::<f32>();
        assert!((total - 1.).abs() < 1e-5);
        assert!(ps
            .iter()
            .any(|(a, b, _)| &s[sample.seq[*a].lo..sample.seq[*b].hi] == "Zoé"));
        assert!(ps.iter().all(|(a, b, _)| b - a < span::MAX))
    }
    #[test]
    fn amount_period_and_topic_are_checked() {
        assert!(!guarded("What is the total cost?", "the train [#0]"));
        assert!(guarded("Combien de livres ?", "12 [#4]"));
        assert!(time_scoped("how many books in the last two weeks"));
        assert!(!time_scoped("how many books since my retirement"));
        let q = Query::new("How long have I owned old paintings?");
        assert!(!q.final_topic("I have owned old cars for a year."));
        assert!(q.final_topic("I have owned old paintings for a year."));
    }
}
