# Corpus provenance

The programs in `corpus/` come from [egglog](https://github.com/egraphs-good/egglog) at commit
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

To refresh, copy the programs from a newer egglog commit into the corpus entries, update the
commit above, and run `tree-sitter test --update` to regenerate the expected trees.
