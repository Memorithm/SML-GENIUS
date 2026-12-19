# Wikimedia FR/EN paired-pilot preflight

This is **input preflight only**, not training or promotion. It binds the
same train/DEV manifest to the Tutor exporter and the native trainer. It
does not open a checkpoint, measure a score, establish historical
non-overlap, or unlock the eight-pass historical continuation. An
independent operator must pin the Hugging Face revision, manifest digest,
checkpoint-receipt digest, and the certified Tutor plan. The native
preflight checks the plan bytes and scope, not the certificate: obtain
the plan from the authenticated Tutor exporter and retain its certificate.

The UTF-8 manifest starts with the following lines (fields are separated
by single tabs, every line ends in LF):

```text
SML_WIKIMEDIA_FR_EN_PILOT_V1
<40 lowercase hex characters: dataset repository commit>
role	language	page	revision	group	bytes	sha256	license
```

Rows consist of TRAIN then DEV, language `fr` or `en`, Wikipedia page and
revision identifiers, the shared Wikidata QID (`Q` followed by its numeric
identifier), positive byte count, a lowercase SHA-256 digest, and
`CC-BY-SA-4.0`. Keep the language and revision so the original article and
its contributor history can be credited. Content files are named
`<sha256>.utf8` inside the private pilot root. The verifier never fetches a
URL. The pilot allows up to 512 documents and 2 MiB of text; no TEST
rows, duplicate digests/pages/revisions, or QIDs across splits. A QID
collision check and exact byte digests are not near-duplicate detection
or proof of new content relative to the parent. Do not publish the
manifest, texts, planning store or weights through this preflight.

1. With the verified, versioned Tutor knowledge store, use
   `sml-tutor-export-native-plan ... --prospective-wikimedia-v1 SOURCE_REV`.
   It accepts only the frozen TRAIN digests and keeps existing store
   version, certificate and plan-object checks. A plan certificate must
   name the lesson ID returned by
   `LessonSpec::native_train_order_v1(corpus_manifest_sha, plan_object_sha).id()`.
   A certificate for a different object or a generic lesson is not
   reusable, even for an otherwise valid permutation. This check binds
   bytes; it neither issues a certificate nor attests model mastery.
2. Run `sml-sparse-gradient-stream-fit --verify-prospective-wikimedia-v1
   ROOT MANIFEST MANIFEST_SHA SOURCE_REV PARENT_METRICS_SHA PLAN PLAN_SHA`.
   It reads every admitted text by digest, checks UTF-8, and rejects an
   identical control/Tutor order, missing/duplicate TRAIN rows, and any
   DEV digest inserted in the plan. A success marker gives counts only.
3. Before any run, seal the actual common checkpoint bytes and add an
   explicitly bounded one-pass continuation that measures both arms and
   preserves parent immutability. Do not use the historical eight-pass
   CLI or reinterpret Wikimedia as CC BY.

## Français

Contrôle préalable uniquement. Le formateur et l’exportateur Tutor lisent
le même inventaire Wikipédia FR/EN, par version et empreinte, sans
assimiler CC BY-SA à CC BY. Le plan ne peut changer que l’ordre des textes
TRAIN. DEV reste séparé et TEST est interdit. Le contrôle n’ouvre ni les
poids ni un entraînement, et ne démontre ni l’indépendance historique
des textes ni un gain de Tutor.
