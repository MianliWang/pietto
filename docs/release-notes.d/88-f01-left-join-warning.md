### A WHERE test that drops unmatched rows in a project

An EXPLICIT_MODULES project now gets the single-file warning `PIE-S2383`
for one ordinary `left join` when a WHERE test such as `o.amount > 100`
rejects its unmatched rows. Project checking, compilation diagnostics and
the editor identify the first such test once per relation. A condition
in `on` can keep customers without a qualifying order. An `inner join`
makes the intent to keep only matches explicit. The warning itself changes
no SQL or exit codes. Its bytes count toward the document
and batch limits. A document near its limit may exceed it and trigger
the usual fallback or refusal. Conformance row `RG-R-12` covers the
text and JSON diagnostics of project `check` and `explain`.
