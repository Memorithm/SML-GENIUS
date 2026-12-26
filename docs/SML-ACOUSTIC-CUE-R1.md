# Acoustic cue research and training campaign R1

An isolated native learner, not an enabled dialogue organ. No A26/A27 image or production default is modified. An acoustic cue suggests a possible conversational event, not proof of intent, identity or honesty.

Entry: `sml-tutor-acoustic-probe TASK INPUT.tsv EXPECTED_SHA256 NEW_PRIVATE_OUTPUT_DIR`. Tasks: ami-boundary, ami-elicitation, vox-boundary, vox-question. Input rows: split, binary label, optional paired-example identifier, 34 comma-separated finite f32 features. Use exact input hashes and separately documented provenance, label construction and disjoint speaker groups. Pair IDs may not cross splits; each must have exactly one positive and one negative. No speaker identities or raw audio are read by this tool. Private checkpoint directories are new and created exclusively.

Three feature profiles: energy (6), prosody (28), prosody with geometry (34). Energy includes duration, active fraction, energy dispersion/range and edge silence; prosody adds pitch/voicing and temporal directional changes; geometry includes three side lengths, area, normalized area and cosine. Refer to the versioned feature preparation for exact order. Native signed integer Boolean threshold votes (including optional AND/XOR) are learned from TRAIN only; DEV chooses the profile, round count and abstention threshold. TEST is measured once, never used for selection. Finite rule and input budgets are capacity constraints, not evidence that these values are optimal.

| Campaign | Objective | Qualification |
|---|---|---|
| AC-1 | Acoustic act ending vs within-event continuation | Human annotated real conversations, speaker/session grouping, false cuts and missed handovers, causal windows only |
| AC-2 | Pitch contour, emphasis, pauses, hesitations, rhythm | Human annotated French/English dialogue, pitch/energy baselines, noise/microphone and speaking-style strata |
| AC-3 | Questions, clarification, requests, turn-taking | Acoustic-only vs text-only vs fused contextual baseline; precision, recall and abstention |
| AC-4 | Addressed speech vs side conversation and overlap | Explicit addressee annotations; held-out speakers/sessions; false activation and missed requests; ambiguous cases abstain |
| AC-5 | Streaming native Rust integration with Tutor and dialogue | Real waveform input, separable extraction/checkpoint/stream timing, p50/p95/p99, RSS and throughput; paired OFF/ON dialogue evaluation; no interruption or automatic promotion |
| AC-6 | Continual controlled improvement | Rights-reviewed source packets, fixed independent evaluation, replay/regression checks, private checkpoints and rollback |

Use documented data rights allowing intended use, quarantine uncertain sources; never collect private household conversations. Split by speaker and session before fitting (also by source and language for transfer). Track source hashes, duplicate/overlap controls, exact label definitions, confidence intervals clustered by speaker, class prevalence, false-alert operating points, latency of the complete streaming path and resource costs. Synthetic engineering tests do not qualify the conversational model. No claim is made that intonation reveals deception or concealed intent.

FR : campagnes sur de vrais dialogues FR/EN, voix et sessions inédites, contrôle des fausses activations, latence réelle de bout en bout, intégration progressive et réversible avec Tutor. La tête reste isolée ; ni poids A26/A27 ni conversation privée ne sont modifiés ou utilisés.
