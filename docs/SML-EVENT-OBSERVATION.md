# Read-only event observations

This optional SML-GENIUS path imports **one suggestion** from a separately admitted event journal. It does not import the source reader, a model or training labels. The existing immutable raw-context artifact supplies the passage and its identity. The baseline mask is provided separately by the caller; the CLI does not implement a baseline reader. A consumer always returns the same selected baseline, even if a different suggestion is structurally valid.

## Reproducible boundary

1. Produce an immutable raw context segment with the existing raw context store API. Call `sml-event-observe bind SEGMENT Q A B C D` for its request digest. The digest includes the exact passage hash, segment identity, absolute stream offset, question and ordered choices. It is not a signature.
2. Run the reviewed event producer separately. It supplies a bounded UTF-8 receipt, at most 2,048 bytes, in this order (all lines end with LF):

   ```text
   SML_EVENT_OBSERVATION_V1
   producer=<40 lowercase hex digits>
   request=<64 lowercase hex digits>
   mask=<0, 1, 2, 4 or 8>
   span=<relative start>:<relative exclusive end>
   ```

   A nonzero mask is a single choice. It requires 1–16 distinct, nonoverlapping spans in increasing order. Zero means abstention and carries no spans. Offsets refer to exact raw UTF-8 bytes; the consumer verifies bounds and boundaries. Claiming a valid span does not prove that the span supports the answer.
3. Compare `sml-event-observe off SEGMENT BASE_MASK Q A B C D` with `sml-event-observe on SEGMENT BASE_MASK PRODUCER_SHA RECEIPT Q A B C D`. The latter also reports the separate proposal and its absolute provenance. OFF has no observation input. The caller must independently verify and pin the producer before authorizing a receipt; a revision recorded in text alone proves nothing about who produced it.
4. Evidence that affects the final answer is an independent, later evaluation. Use a frozen reader, fixed splits and paired frozen cases. Report abstentions, old correct answers lost, transferred gains on unseen language, spans actually supporting the answer, and cost. No weights, labels, background tasks or remote resources are modified by this interface.

## Français

Le fournisseur peut proposer une réponse et citer des passages exacts. Le modèle garde sa réponse de référence ; la proposition apparaît seulement à côté pour permettre un contrôle avec et sans journal. Un reçu ancien, une permutation de choix ou un intervalle invalide est refusé. Ce raccord ne prouve ni que la proposition dit vrai ni que le lecteur est meilleur.
