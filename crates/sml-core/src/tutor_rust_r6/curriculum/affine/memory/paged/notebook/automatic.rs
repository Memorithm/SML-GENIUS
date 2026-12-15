//! R8d. Only a contradiction before the exam may start a new lesson.
use super::*;
use recognition::{novelty::Screen, Strategy};

#[derive(Debug, PartialEq, Eq)]
pub enum Route {
    /// An exact archived function was recognized. No key is written.
    Known,
    /// Insufficient evidence to select a unique archived candidate.
    Unresolved,
    /// The one allowed exam rejected the archived nominee.
    Refuted,
    /// Novelty was witnessed. Only Learned and Reused append a revision.
    Study(Action),
}

pub struct Observation<'a> {
    pub route: Route,
    pub result: Report<'a>,
    /// Already included in result.counts.labels.
    pub screening_labels: usize,
    /// Separate internal work, with no reference queries.
    pub build_predictions: usize,
    /// Operation-table values read to select bank-aware screening questions.
    /// Separate from labels and tree construction; zero in historical modes.
    pub screening_bank_values: usize,
    /// The novel lesson reached its conjunction prefix cap. Balanced mode
    /// then hands off to adaptive selection. False when no study began.
    pub prefix_budget_exhausted: bool,
}

#[derive(Clone, Copy, Debug)]
enum ObservationMode {
    Mixed,
    Balanced,
    BankAware,
    DenseGuarded,
}

impl<'a> Notebook<'a> {
    /// The key and expected revision are the destination for a novel
    /// function only. A known historical function never rolls back a key.
    /// Use study explicitly to bind an alias or restore an older version.
    pub fn observe(
        &mut self,
        key: u64,
        expected_revision: usize,
        reference: &[u8],
    ) -> Result<Observation<'a>> {
        self.run(
            key,
            expected_revision,
            reference,
            48,
            ObservationMode::Mixed,
            |p| reference[usize::from(p)],
        )
    }

    /// Opt in to balanced learning only after novelty is witnessed.
    /// Screening answers are part of the same 192-label lesson budget.
    /// Known historical functions still leave every key unchanged.
    pub fn observe_balanced(
        &mut self,
        key: u64,
        expected_revision: usize,
        reference: &[u8],
    ) -> Result<Observation<'a>> {
        self.run(
            key,
            expected_revision,
            reference,
            48,
            ObservationMode::Balanced,
            |p| reference[usize::from(p)],
        )
    }

    /// Opt in to bank-aware novelty challenges and balanced acquisition.
    /// Selection keeps the same shared 192-label budget and one independent
    /// exam. The operation bank chooses questions, never target answers.
    pub fn observe_bank_aware(
        &mut self,
        key: u64,
        expected_revision: usize,
        reference: &[u8],
    ) -> Result<Observation<'a>> {
        self.run(
            key,
            expected_revision,
            reference,
            48,
            ObservationMode::BankAware,
            |p| reference[usize::from(p)],
        )
    }

    /// Keep dense challenges and adapt only the dispersed screening prefix.
    /// The same Balanced learner reuses all screening answers within its
    /// 192-label budget, with at most one independent target exam.
    pub fn observe_dense_guarded(
        &mut self,
        key: u64,
        expected_revision: usize,
        reference: &[u8],
    ) -> Result<Observation<'a>> {
        self.run(
            key,
            expected_revision,
            reference,
            48,
            ObservationMode::DenseGuarded,
            |p| reference[usize::from(p)],
        )
    }

    #[cfg(test)]
    pub(crate) fn short_control(&mut self, key: u64, reference: &[u8]) -> Result<Observation<'a>> {
        self.run(key, 0, reference, 16, ObservationMode::Mixed, |p| {
            reference[usize::from(p)]
        })
    }

    fn run(
        &mut self,
        key: u64,
        expected_revision: usize,
        reference: &[u8],
        limit: usize,
        mode: ObservationMode,
        mut ask: impl FnMut(u16) -> u8,
    ) -> Result<Observation<'a>> {
        if reference.len() != DOMAIN {
            return Err("R8d requires a complete byte-pair reference".into());
        }
        if self.revision(key) != expected_revision {
            return Err("stale R8d revision".into());
        }
        let index = self.archive_recognizer(Strategy::Balanced);
        let build_predictions = index.build_predictions();
        let mut transcript = Vec::new();
        let mut screening_bank_values = 0;
        let mut collect = |a, b| {
            let p = u16::from_be_bytes([a, b]);
            let y = ask(p);
            transcript.push((p, y));
            y
        };
        let screen = match mode {
            ObservationMode::BankAware => {
                let report = index.screen_bank_aware(limit, &mut collect);
                screening_bank_values = report.bank_values;
                report.decision
            }
            ObservationMode::DenseGuarded => {
                let report = index.screen_dense_guarded(limit, &mut collect);
                screening_bank_values = report.bank_values;
                report.decision
            }
            ObservationMode::Mixed | ObservationMode::Balanced => index.screen(limit, collect),
        };
        let screening_labels = transcript.len();
        let mut counts = Counts {
            labels: screening_labels,
            coordinates_inspected: screening_labels,
            ..Counts::default()
        };
        let (route, result, prefix_budget_exhausted) = match screen {
            Screen::Novel => {
                if self.revisions >= MAX_REVISIONS {
                    return Err("R8d revision limit reached".into());
                }
                let report = match mode {
                    ObservationMode::Mixed => self.pages.first.resume_mixed(
                        &mut self.pages.second,
                        reference,
                        &transcript,
                        ask,
                    ),
                    ObservationMode::Balanced
                    | ObservationMode::BankAware
                    | ObservationMode::DenseGuarded => self.pages.first.resume_balanced(
                        &mut self.pages.second,
                        reference,
                        &transcript,
                        ask,
                    ),
                }?;
                self.record(key, &report);
                (
                    Route::Study(report.decision.action),
                    report.decision.result,
                    report.prefix_budget_exhausted,
                )
            }
            Screen::Unresolved => (
                Route::Unresolved,
                Report {
                    outcome: Outcome::Unresolved,
                    counts,
                },
                false,
            ),
            Screen::Compatible(play) => {
                let skill = Skill {
                    bank: self.pages.first.bank,
                    ..play.0
                };
                let outcome = skill.examine(reference, None, &mut counts);
                let route = if matches!(outcome, Outcome::Exact(_)) {
                    Route::Known
                } else {
                    Route::Refuted
                };
                (route, Report { outcome, counts }, false)
            }
        };
        Ok(Observation {
            route,
            result,
            screening_labels,
            build_predictions,
            screening_bank_values,
            prefix_budget_exhausted,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::super::super::tests::domain;
    use super::*;

    #[test]
    fn one_transcript_and_no_implicit_rollback() {
        let bank = Bank {
            tables: (0..4).map(|i| vec![i; DOMAIN]).collect(),
        };
        let mut m = Notebook::new(&bank);
        let mut saved = Vec::new();
        for (rev, mask) in [7u8, 15, 31, 63].into_iter().enumerate() {
            let t = domain(|a, b| {
                if b & 1 != 0 {
                    3
                } else {
                    u8::from(a & mask == mask)
                }
            });
            let mut seen = std::collections::BTreeSet::new();
            let report = m
                .run(41, rev, &t, 48, ObservationMode::Mixed, |p| {
                    let [a, b] = p.to_be_bytes();
                    assert!(!TRAIN.contains(&(a, b)) && !DEV.contains(&(a, b)));
                    assert!(seen.insert(p));
                    t[usize::from(p)]
                })
                .unwrap();
            assert_eq!(report.route, Route::Study(Action::Learned));
            assert_eq!(report.result.counts.labels, seen.len());
            assert!(seen.len() <= 192);
            assert_eq!(report.result.counts.exam_comparisons, DOMAIN);
            assert_eq!(m.revision(41), rev + 1);
            saved.push(t);
        }
        let frozen = m.snapshot();
        assert!(m
            .run(41, 0, &saved[0], 48, ObservationMode::Mixed, |_| panic!())
            .is_err());
        assert!(m.observe(41, 4, &[0; 2]).is_err());
        assert_eq!(m.observe(41, 4, &saved[0]).unwrap().route, Route::Known);
        assert_eq!(m.observe(7, 0, &saved[0]).unwrap().route, Route::Known);
        assert_eq!(m.revision(7), 0);
        let mut bad = saved[0].clone();
        bad[0] = 255;
        let r = m.observe(41, 4, &bad).unwrap();
        assert_eq!(r.route, Route::Refuted);
        assert_eq!(r.result.counts.exam_comparisons, 1);
        assert_eq!(
            m.observe(41, 4, &vec![255; DOMAIN]).unwrap().route,
            Route::Study(Action::Outside)
        );
        assert_eq!(
            m.run(41, 4, &saved[0], 0, ObservationMode::Mixed, |_| panic!())
                .unwrap()
                .route,
            Route::Unresolved
        );
        assert_eq!(m.snapshot(), frozen);
    }

    #[test]
    fn failed_new_binding_is_never_committed() {
        let bank = Bank {
            tables: (0..4).map(|i| vec![i; DOMAIN]).collect(),
        };
        let mut m = Notebook::new(&bank);
        let t = domain(|a, b| if b & 1 != 0 { 3 } else { u8::from(a & 7 == 7) });
        m.observe(0, 0, &t).unwrap();
        let before = m.snapshot();
        let mut novel = domain(|a, b| if b & 1 != 0 { 2 } else { u8::from(a & 7 == 7) });
        novel[0] = 255;
        let r = m.observe(0, 1, &novel).unwrap();
        assert_eq!(r.route, Route::Study(Action::Refuted));
        assert_eq!(r.result.counts.exam_comparisons, 1);
        assert_eq!(m.snapshot(), before);
        novel[0] = 0;
        assert_eq!(
            m.observe(0, 1, &novel).unwrap().route,
            Route::Study(Action::Reused)
        );
        assert_eq!((m.rule_count(), m.revision_count()), (1, 2));
    }
}

#[cfg(test)]
mod balanced_tests;

#[cfg(test)]
mod stream_tests;

#[cfg(test)]
mod bank_aware_tests;

#[cfg(test)]
mod dense_guarded_tests;
