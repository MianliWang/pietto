### Import hints name the remedy, never a second declaration

A call of a def or relationship that the calling module cannot import got
the hint of `0.1.9`, `...which a module cannot import: declare it in this
module`, although modules import defs and relationships since `0.1.10`;
a second declaration is another declaration, not the imported one.
PIE-S2103 now says why the call does not bind and what to write, and
PIE-S2705 names the kind of a def or relationship imported under a
relation or type kind. Only messages and the JSON `suggestion` change:
every program checks as before, with the same codes, locations and order
([PIE-S2103, PIE-S2705](../spec/diagnostics.md)). A def gets the same texts
with `def`.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-S2705 | `from "a.pietto" import source OrderCustomer`, where `a.pietto` exports `relationship OrderCustomer` (any relation or type kind) | `Unknown imported declaration: source OrderCustomer from "a.pietto"` | `Imported declaration has another kind: source OrderCustomer from "a.pietto" is a relationship; write relationship OrderCustomer` |
| PIE-S2103 | a call of `OrderCustomer` after that import | `...of a.pietto, which a module cannot import: declare it in this module` | `...exported by a.pietto, but this module imports it as a source: write relationship OrderCustomer` |
| PIE-S2103 | a call whose only declaring module imports the calling one | `...of a.pietto, which a module cannot import: declare it in this module` | `...of a.pietto, which imports this module: move it to a module that both import` |
| PIE-S2103 | a call whose only declaring module has a path that is not valid UTF-8 | `...which a module cannot import: declare it in this module` | `...whose path no Pietto string spells: move it to a module that both import` |
| PIE-S2103 | a call of a name that the calling module declares, such as `shape OrderCustomer`, or imports otherwise | `...of a.pietto, which a module cannot import: declare it in this module` | `...exported by a.pietto, a name this module already declares or imports: import it with from "a.pietto" import relationship OrderCustomer as <name>, then call <name>(...)` |
