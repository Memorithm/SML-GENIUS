# Security Policy

## Scope and supported versions

SML-GENIUS is a research repository. There are no released versions: every
crate is `0.1.0`, `publish = false` or unpublished, and only the current
`main` branch receives fixes. Older commits, research branches and archived
evidence are not patched.

Security-relevant surfaces include, in particular:

- `crates/sml-publication` (external weight admission, signed production
  publication, promotion review) and `policy/` trust roots;
- `crates/sml-tutor` (`sml-tutord` supervisor, knowledge store, journal and
  archives);
- `crates/sml-store` / `crates/sml-runtime` parsers of persisted artifacts;
- `.github/workflows/` (runner selection, untrusted PR isolation, tokens);
- the only `unsafe` crate, `crates/sml-native-kernels`.

Research results, benchmark numbers and model-quality claims are not security
issues; please open a normal issue for those.

## Reporting a vulnerability

Please **do not** open a public issue or pull request for a suspected
vulnerability.

Report it privately through GitHub's
[private vulnerability reporting](https://github.com/Memorithm/SML-GENIUS/security/advisories/new)
("Report a vulnerability" in the repository's Security tab). Include the
affected commit, a minimal reproduction and the impact you observed.

What to expect:

- the maintainer aims to acknowledge reports within 7 days;
- an assessment (accepted, needs more information, or declined with reasons)
  after triage;
- for accepted reports, a fix on `main` with a regression test, and a GitHub
  security advisory crediting you unless you ask otherwise.

Never include production secrets, private keys or tokens in a report.
