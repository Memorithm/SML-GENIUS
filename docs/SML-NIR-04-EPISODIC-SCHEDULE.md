# NIR-04: the scheduler behind the ordinary A26 reader

Lot NIR-04 of the native inference runtime roadmap. Base: `main` at `02757fd`. Entry point: `sml-tutor-a5 --a26-read IMAGE PIN EPISODIC PIN JOURNAL --nir-schedule WORKERS`, also accepted by `--a27-read`. Off by default. Interface: the A23 journal and its output columns, unchanged. Connection tracked in [issue 1365](https://github.com/Memorithm/SML-GENIUS/issues/1365).

## What it does

In a journal, a final question clears the memory. The conversations of a journal are therefore independent, and the first reader can answer several of them at once.

- A second position in the journal reads ahead, up to 8 conversations per worker and about 4 MiB of rows. One conversation is never held beyond that, nor beyond what its answers would declare.
- Each conversation becomes one pure operation of the NIR-01 scheduler, bound to the digests of both images. Its declared bytes count against a 64 MiB limit.
- The ordinary loop stays in charge. It reads every row, prints in journal order, and runs the A26 fallback itself, on one thread.
- Each computed answer carries a chained digest of the rows it was computed from. If the loop read other rows, the run stops with "the journal changed while it was read".
- A conversation that is too long to hold, or that the scheduler refuses or fails, runs in the loop row by row, as without the option. The receipt on stderr counts it: `NIR_SCHEDULE workers= conversations= scheduled= direct= windows= peak_declared_bytes=`.

Two other NIR options are already connected to this reader by separate work: the vote cache (#1372) and the syntax cache (#1376). `--nir-schedule` cannot be combined with them, nor with `--memory`, whose questions share one memory and are not independent.

## Same answers

Real A26 and episodic images, option off against 1 and 4 workers. Everything is compared except the elapsed time: answer, refusal, operator, evidence, cited sessions and bytes.

| Journals | Result |
|---|---|
| 15 journals, including open conversations, refusals, claims, typed rows and fallback questions | identical, none run directly |
| `scripts/episodic/check.sh`, option absent | every frozen answer matches |

There are no gains or losses in answers, by construction and by measurement.

`answers.sha256` changes for 8 claim sets. This comes from #1372, not from this lot: a claim now cites its evidence, where the columns were empty. The verdicts were compared on one of these sets, 124 rows, and are the same. All 8 still score 100 %.

## Cost

Five paired rotations on 4 shared CPU cores, medians. The model takes about 2 s to load in every case.

| 28,840 questions | Wall | Against off | CPU |
|---|---:|---:|---:|
| Off | 12.1 s | | 12.1 s |
| 1 worker | 16.6 s | **+37 %** | 16.1 s |
| 2 workers | 11.5 s | −4 % (from −11 to +1) | 15.1 s |
| 4 workers | 9.7 s | −19 % | 15.1 s |

- **Loss:** with one worker the option is slower, and it always costs about 25 to 35 % more CPU. A question takes a fraction of a millisecond, so the bookkeeping shows.
- **No effect on short use:** with 160 questions, every setting took 2.1 s, measured just before the bound on long conversations was added, nearly all of it loading. The first answer comes after about 2.0 s either way.
- Peak memory stays at 188 MB, also with 60,000 open questions in one conversation.
- The time column gives the computation of an answer, not the time it waited.

This does not justify a new default. It helps only long batches on several free cores.

## Tests

```bash
cargo test --locked -p sml-tutor --test nir_schedule
cargo test --locked -p sml-tutor --bin sml-tutor-a5 nir_schedule
```

They run the real command on a public image whose votes are all zero: 1, 3 and 64 workers against the serial reader, six kinds of bad row after the same answers and with the same error, a conversation beyond the declared memory, a very long conversation answered row by row, an unfinished conversation, an empty journal, and refused worker counts. Six deliberate defects were tried once, by hand. Five were detected. The sixth removes a length check that a later check repeats.

## Limits

- CPU only. No GPU was used, and no physical acceleration is claimed. NIR-05 needs an authorized run through RemoteOps.
- Timings come from a shared container and synthetic journals, not from a real workload.
- Declared bytes are an upper estimate, not a measurement.
- A single live question gains nothing, because there is nothing to run beside it.
- The A26 fallback is not scheduled: it owns mutable state.

## Rollback

Drop the option. Nothing is converted or written.

## Synthèse française

NIR-04 raccorde l'ordonnanceur natif à la vraie commande `--a26-read`, sur option. Les conversations d'un journal sont calculées à l'avance sur plusieurs fils, puis imprimées dans l'ordre. Sur les images réelles, les réponses, les refus et les preuves sont identiques dans les 15 lots. Le gain est de 19 % à 4 fils sur un très long journal, mais l'option ralentit de 37 % avec un seul fil et n'apporte rien sur un usage court. Elle reste donc désactivée par défaut.
