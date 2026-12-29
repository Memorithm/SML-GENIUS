# Numerical reader: thirteen-stage qualification contract (R6)

The existing numeric reader stays unchanged by this opt-in research interface. A stage receipt describes the checked contract, not model accuracy. The report never admits an answer or writes a learning bank. The source and every external hypothesis are identified by their exact SHA-256. No benchmark or model assets are included.

| Stage | Interface/evidence today | Next qualification |
|---|---|---|
| 1 Comprehension | Native source bounds, segmentation and lexical observations | Independent representation of predicates and discourse, source-only |
| 2 Quantities | R3 exact source reconstruction, explicit unresolved list; explicit conversion and rate alternatives | Train implicit quantity discovery and verify conversions/constants |
| 3 Disambiguation | Unknown occurrences and ambiguity ledger; no forced interpretation | Compare competing senses, role and scope, unresolved refusal |
| 4 Entities, units, time | Candidate lexical spans and unit normalization | Identity/event binding; unit and temporal consistency |
| 5 Objective | Source-linked exact/lemma question-target alternatives and explicit units | Goal variable and expected dimension independently qualified |
| 6 Relations | Source-linked event and lexical-role graph, candidate co-reference and goal links; R2 external constraints and R6 source scope | Automatic typed relation graph and independent direction verification |
| 7 Formalism | Bounded affine and typed expression DAG (including rate dimensions) | Learned/formalism selection; nonlinear and discrete domains separate |
| 8 Decomposition | Nonzero-incidence connected components; all components preserved | Goal-directed subproblem scheduling, full contradiction check |
| 9 Synthesis | Bounded native typed proposal engine and optional analogue memory; external hypotheses remain distinct | Learn source relations; candidate recall and semantic admission remain unqualified |
| 10 Selection / stop | Native weakly supervised rankers tested in research only; not promoted | Calibrated objective, ambiguity, and matched-cost stopping |
| 11 Execution | R1 exact rational solve and certificate | Typed native ANF lowering where appropriate; CPU/GPU parity separately |
| 12 Verification | Independent arithmetic replay; explicit output-unit normalization; limited source-only target transfer witness | Separate semantic Witness, counterfactual and provenance tests |
| 13 Arbitration / learning | Agreement between limited verified goal receipts, no final admission or learning write | Independently verified answer admission, paired retention and learned corrections |

`cargo run -p sml-tutor --example numeric_problem_probe` takes a bounded JSON line with `question`, `passage`, and `pipeline_hypotheses` (empty for source-only, or supplied grounded proposals for a diagnostic). The report distinguishes `checked`, `candidate`, and `blocked`; `admissible` is always false. A compiled graph may be decomposed and solved in diagnostic mode even while upstream semantic evidence is missing. This is intentionally not an automatic reader result and never an end-to-end accuracy gain. A source span lying inside a declared relation is a necessary provenance check, not proof of meaning. A disconnected inconsistent component remains a refusal. Every future stage must have real paired source-only measurements and preserve previously solved cases before promotion; no use of historical evaluation labels in training.

The optional `synthesize:true` research input generates bounded source-grounded typed programs. The `pipeline_programs` field accepts external expression hypotheses for diagnostic replay. Neither path promotes a model or changes the existing reader. The narrow transfer witness checks the target-specific source-occurrence polynomial rather than numeric coincidence; agreement is still non-admissible pending general semantic and anti-regression qualification. The optional native rank probe consumes explicitly separate TRAIN program hypotheses and raw EVAL sources; it never fits on EVAL labels.

The optional `audit_with_memory` path instantiates stored weak symbolic program templates using new source occurrences, never their original numbers or answers. It preserves all candidates as research-only. The target-unit contract uses only an explicit interrogative unit (e.g. how many centimeters); incidental units and conflicting interrogatives never determine the answer dimension. A converted value is still not semantic proof. The source relation graph keeps exact occurrence identity, lexical role hypotheses, source order and candidate goal/co-reference edges; no automatic semantic truth is asserted.
