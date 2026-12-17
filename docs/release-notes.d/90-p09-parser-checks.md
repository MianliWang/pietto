### Keep parser failures local to the affected input

The syntax tree builder now reports a missing required child at the owning
rule and stops before returning a partial tree. The change builder also
rejects an incomplete declaration before returning any statements. Source migration requires manual review when it cannot establish
the bounds of an edit. The parser uses the matched token directly when
reporting retired spellings. Clippy checks these production modules for
new explicit panics and unchecked unwraps.
