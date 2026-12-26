//! Experimental causal conversation control. No microphone, ASR, synthesis,
//! authorization inference, dispatch or mutation. Host supplies independent
//! echo-isolated inbound activity, explicit recipient context and release
//! evidence; all three are unknown/refused by default. Cue is advisory only.
use super::acoustic_head::{AcousticCheckpoint, CueError, CueKind, FeatureProfile};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Activity {
    Speech,
    Quiet,
    Unknown,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Address {
    ToModel,
    Elsewhere,
    Unknown,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Output {
    Idle,
    Speaking,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Listen,
    Hold,
    Answer,
    Yield,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TurnReason {
    Listening,
    AwaitSpeech,
    AwaitRelease,
    AwaitAddress,
    AwaitQuiet,
    Stale,
    AlreadyAnswered,
    Speaking,
    InboundInterruption,
    CueSupported,
    FixedConfirmedPause,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Decision {
    pub action: Action,
    pub reason: TurnReason,
}
pub struct Features<'a> {
    /// Host monotonic timestamp of the end of the actual causal DSP window.
    pub end_ms: u64,
    pub past: &'a [f32],
}
pub struct Observation<'a> {
    pub now_ms: u64,
    /// Monotonically increasing host turn identity, not a speaker identity.
    pub turn: u64,
    pub incoming: Activity,
    pub address: Address,
    /// Independently confirmed endpoint; NOT acoustic act-end or transfer cue.
    pub confirmed_release: bool,
    pub output: Output,
    pub features: Option<Features<'a>>,
}
const MAX_STEP_MS: u64 = 250;
const CUE_MAX_AGE_MS: u64 = 1_500;
const FAST_QUIET_MS: u64 = 300;
const CONFIRMED_QUIET_MS: u64 = 900;

pub struct TurnController {
    checkpoint: AcousticCheckpoint,
    last: Option<(u64, u64)>,
    speech_seen: bool,
    quiet_since: Option<u64>,
    answered: bool,
    yield_pending: Option<u64>,
}
impl TurnController {
    /// This head predicts observed speaker transfer, not full EOT or addressee.
    pub fn new(checkpoint: AcousticCheckpoint) -> Result<Self, CueError> {
        checkpoint.propose(
            CueKind::ObservedSpeakerTransfer,
            FeatureProfile::Prosody,
            &[0.; 28],
        )?;
        Ok(Self {
            checkpoint,
            last: None,
            speech_seen: false,
            quiet_since: None,
            answered: false,
            yield_pending: None,
        })
    }
    fn reset_observation(&mut self) {
        self.speech_seen = false;
        self.quiet_since = None;
    }
    pub fn decide(&mut self, o: Observation<'_>) -> Decision {
        use Action::*;
        use TurnReason::*;
        let d = |action, reason| Decision { action, reason };
        // An active or unknown inbound stream must never be talked over.
        // Yield is an idempotent host stop proposal, not a command.
        if o.output == Output::Speaking && o.incoming != Activity::Quiet {
            if self.yield_pending.is_none() {
                self.yield_pending = Some(
                    self.last
                        .filter(|(t, _)| self.answered && *t <= o.turn)
                        .map_or(o.turn, |(t, _)| t),
                );
            }
            self.reset_observation();
            if self.last.is_none_or(|(t, n)| o.turn >= t && o.now_ms > n) {
                self.last = Some((o.turn, o.now_ms));
            }
            return d(Yield, InboundInterruption);
        }
        let prior = self.last;
        if let Some((turn, time)) = prior {
            if o.turn < turn || o.now_ms <= time {
                self.reset_observation();
                return d(Hold, Stale);
            }
            if o.now_ms - time > MAX_STEP_MS {
                self.reset_observation();
            }
            if o.turn > turn {
                self.reset_observation();
                self.answered = false;
            }
        }
        self.last = Some((o.turn, o.now_ms));
        if o.output == Output::Speaking {
            self.answered = true;
            return d(Hold, Speaking);
        }
        if let Some(interrupted) = self.yield_pending.take() {
            self.reset_observation();
            // Never restart the interrupted answer. A fresh incoming turn
            // may re-arm only after the output host acknowledges Idle.
            self.answered = o.turn <= interrupted;
            if self.answered {
                return d(Hold, AlreadyAnswered);
            }
        }
        match o.incoming {
            Activity::Unknown => {
                self.reset_observation();
                return d(Hold, AwaitSpeech);
            }
            Activity::Speech => {
                self.speech_seen = true;
                self.quiet_since = None;
                return d(Listen, Listening);
            }
            Activity::Quiet => {}
        }
        if self.answered {
            return d(Hold, AlreadyAnswered);
        }
        if !self.speech_seen {
            return d(Hold, AwaitSpeech);
        }
        let start = *self.quiet_since.get_or_insert(o.now_ms);
        if o.address != Address::ToModel {
            return d(Hold, AwaitAddress);
        }
        if !o.confirmed_release {
            return d(Hold, AwaitRelease);
        }
        let quiet = o.now_ms - start;
        if quiet < FAST_QUIET_MS {
            return d(Hold, AwaitQuiet);
        }
        let cue = o.features.as_ref().is_some_and(|f| {
            f.end_ms <= start
                && o.now_ms - f.end_ms <= CUE_MAX_AGE_MS
                && matches!(
                    self.checkpoint.propose(
                        CueKind::ObservedSpeakerTransfer,
                        FeatureProfile::Prosody,
                        f.past
                    ),
                    Ok(Some(_))
                )
        });
        if cue || quiet >= CONFIRMED_QUIET_MS {
            self.answered = true;
            return d(
                Answer,
                if cue {
                    CueSupported
                } else {
                    FixedConfirmedPause
                },
            );
        }
        d(Hold, AwaitQuiet)
    }
}

#[cfg(test)]
mod tests {
    use super::super::acoustic_head::{AcousticExample, AcousticHead};
    use super::*;
    fn controller() -> TurnController {
        let ex = [
            AcousticExample {
                samples: vec![0.; 28],
                label: false,
            },
            AcousticExample {
                samples: vec![1.; 28],
                label: true,
            },
        ];
        let head = AcousticHead::train(&ex, 1, false).unwrap();
        TurnController::new(
            AcousticCheckpoint::new(
                CueKind::ObservedSpeakerTransfer,
                FeatureProfile::Prosody,
                0,
                head,
            )
            .unwrap(),
        )
        .unwrap()
    }
    fn obs(
        now: u64,
        turn: u64,
        incoming: Activity,
        address: Address,
        release: bool,
        output: Output,
    ) -> Observation<'static> {
        Observation {
            now_ms: now,
            turn,
            incoming,
            address,
            confirmed_release: release,
            output,
            features: None,
        }
    }
    #[test]
    fn no_answer_without_address_release_and_speech() {
        let mut c = controller();
        let positive = [1.; 28];
        for i in 0..15 {
            let mut o = obs(
                i * 100,
                1,
                if i == 0 {
                    Activity::Speech
                } else {
                    Activity::Quiet
                },
                Address::Elsewhere,
                true,
                Output::Idle,
            );
            o.features = Some(Features {
                end_ms: 100,
                past: &positive,
            });
            assert_ne!(c.decide(o).action, Action::Answer);
        }
        for i in 15..27 {
            let mut o = obs(
                i * 100,
                1,
                Activity::Quiet,
                Address::ToModel,
                false,
                Output::Idle,
            );
            o.features = Some(Features {
                end_ms: 100,
                past: &positive,
            });
            assert_ne!(c.decide(o).action, Action::Answer);
        }
        let mut c = controller();
        for i in 0..15 {
            assert_ne!(
                c.decide(obs(
                    i * 100,
                    1,
                    Activity::Quiet,
                    Address::ToModel,
                    true,
                    Output::Idle
                ))
                .action,
                Action::Answer
            );
        }
    }
    #[test]
    fn learned_cue_only_shortens_confirmed_pause_and_answers_once() {
        let mut c = controller();
        let positive = [1.; 28];
        let mut answers = 0;
        for i in 0..14 {
            let mut o = obs(
                i * 100,
                1,
                if i == 0 {
                    Activity::Speech
                } else {
                    Activity::Quiet
                },
                Address::ToModel,
                true,
                Output::Idle,
            );
            o.features = Some(Features {
                end_ms: 100,
                past: &positive,
            });
            let d = c.decide(o);
            if d.action == Action::Answer {
                answers += 1;
                assert_eq!(i, 4);
                assert_eq!(d.reason, TurnReason::CueSupported);
            }
        }
        assert_eq!(answers, 1);
    }
    #[test]
    fn missing_or_future_features_wait_for_confirmed_fallback() {
        let mut c = controller();
        let positive = [1.; 28];
        let mut answers = 0;
        for i in 0..14 {
            let mut o = obs(
                i * 100,
                1,
                if i == 0 {
                    Activity::Speech
                } else {
                    Activity::Quiet
                },
                Address::ToModel,
                true,
                Output::Idle,
            );
            o.features = Some(Features {
                end_ms: 10_000,
                past: &positive,
            });
            let d = c.decide(o);
            if d.action == Action::Answer {
                answers += 1;
                assert_eq!(i, 10);
                assert_eq!(d.reason, TurnReason::FixedConfirmedPause);
            }
        }
        assert_eq!(answers, 1);
    }
    #[test]
    fn interruption_yields_and_repeated_or_stale_turn_cannot_restart() {
        let mut c = controller();
        assert_eq!(
            c.decide(obs(
                100,
                1,
                Activity::Speech,
                Address::Unknown,
                false,
                Output::Speaking
            ))
            .action,
            Action::Yield
        );
        assert_eq!(
            c.decide(obs(
                200,
                1,
                Activity::Quiet,
                Address::ToModel,
                true,
                Output::Idle
            ))
            .action,
            Action::Hold
        );
        assert_eq!(
            c.decide(obs(
                100,
                1,
                Activity::Quiet,
                Address::ToModel,
                true,
                Output::Idle
            ))
            .reason,
            TurnReason::Stale
        );
        for i in 3..16 {
            assert_ne!(
                c.decide(obs(
                    i * 100,
                    1,
                    Activity::Quiet,
                    Address::ToModel,
                    true,
                    Output::Idle
                ))
                .action,
                Action::Answer
            );
        }
    }
    #[test]
    fn new_turn_can_rearm_after_old_answer_yield_acknowledged() {
        let mut c = controller();
        assert_eq!(
            c.decide(obs(
                100,
                1,
                Activity::Quiet,
                Address::ToModel,
                true,
                Output::Speaking
            ))
            .reason,
            TurnReason::Speaking
        );
        assert_eq!(
            c.decide(obs(
                200,
                2,
                Activity::Speech,
                Address::ToModel,
                false,
                Output::Speaking
            ))
            .action,
            Action::Yield
        );
        assert_eq!(
            c.decide(obs(
                300,
                2,
                Activity::Speech,
                Address::ToModel,
                false,
                Output::Speaking
            ))
            .action,
            Action::Yield
        );
        assert_eq!(
            c.decide(obs(
                400,
                2,
                Activity::Speech,
                Address::ToModel,
                false,
                Output::Idle
            ))
            .action,
            Action::Listen
        );
        let mut answers = 0;
        for i in 5..17 {
            if c.decide(obs(
                i * 100,
                2,
                Activity::Quiet,
                Address::ToModel,
                true,
                Output::Idle,
            ))
            .action
                == Action::Answer
            {
                assert_eq!(i, 14);
                answers += 1;
            }
        }
        assert_eq!(answers, 1);
    }
    #[test]
    fn gaps_unknown_and_wrong_head_refuse_fast_answer() {
        let mut c = controller();
        c.decide(obs(
            100,
            1,
            Activity::Speech,
            Address::ToModel,
            false,
            Output::Idle,
        ));
        assert_eq!(
            c.decide(obs(
                1000,
                1,
                Activity::Quiet,
                Address::ToModel,
                true,
                Output::Idle
            ))
            .reason,
            TurnReason::AwaitSpeech
        );
        let x = AcousticExample {
            samples: vec![0.; 28],
            label: false,
        };
        let y = AcousticExample {
            samples: vec![1.; 28],
            label: true,
        };
        let h = AcousticHead::train(&[x, y], 1, false).unwrap();
        assert!(TurnController::new(
            AcousticCheckpoint::new(CueKind::AnnotatedActEnd, FeatureProfile::Prosody, 0, h)
                .unwrap()
        )
        .is_err());
    }
}
