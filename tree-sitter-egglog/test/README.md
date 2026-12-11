# Corpus provenance

The core programs in `corpus/` come from [egglog](https://github.com/egraphs-good/egglog) at commit
[`ceec1625`](https://github.com/egraphs-good/egglog/tree/ceec1625249faf51ec81763ae8b3f1faf0834750/tests)
(2026-12-07). Each corpus entry is named after its path under egglog's `tests/` folder.

Every entry is copied verbatim from egglog's `tests/`, except these five, which are not in
egglog's `tests/` and were written for this repository from egglog's Rust tests. Each starts
with a comment naming the test it was adapted from.

- `numeric-idents`
- `output`
- `proofs/prove-exists`
- `rule-options`
- `unextractable`

`corpus/experimental/` exercises syntax from [egglog-experimental at `617437d`](https://github.com/egraphs-good/egglog-experimental/tree/617437d2204edbf7a53013ca78006f742d07aa0d).
These entries adapt or combine syntax from the following files at that revision.

| Corpus file | Upstream sources |
| --- | --- |
| `macros.txt` | `tests/web-demo/for.egg`, `tests/web-demo/with-ruleset.egg`, `src/fresh_macro.rs` |
| `effect-safe.txt` | `tests/effsafe-dynamic-cost-regions.egg`, `tests/effsafe-extract.egg`, `src/effsafe_extract/mod.rs` |
| `schedules.txt` | `tests/repro-scheduler-scopes.egg`, `tests/web-demo/node-limit.egg`, `src/scheduling.rs` |
| `extraction.txt` | `tests/web-demo/multi-extract.egg`, `src/multi_extract.rs`, `src/keep_best.rs` |
| `primitives.txt` | `tests/primitive.egg`, `tests/fail-typecheck/primitive-malformed-input-sorts.egg`, `src/primitive.rs` |

The core call entry in `macros.txt` uses the experimental keywords as ordinary relation names
to check that those calls still parse.

To refresh the corpus, update the programs and their pinned revisions, then run
`tree-sitter test --update` to regenerate the expected trees.
