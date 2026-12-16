# Phase91 project compilation and reuse

Start with [project SQL emission](../../project-package.md#project-sql-emission).
One call already prepares the project once. Each selected table or query
still gets its own plan, source bindings, checks and document. The
[compile API](../../spec/python-compile-api-v1.md#resources-and-scope)
reads every input afresh on the next call.

## S01 · Reduce copying inside emission

The PostgreSQL and MySQL document builder owns the parsed contract. Keep
the target's environment and move the whole contract into the request.
For all four targets, borrow the batch's ordered documents while writing
the artifacts. Check the protected inputs as before and publish the
manifest last. Keep the batch size limit, the complete output and every
failure unchanged.

Use the previous compiler as the byte oracle for each selector and for
the batch. Also compare the files with their manifest and measure peak
memory during publication. The [first audit](completion-audit.md) records
the result and the limits of a separate experiment with JSON parsing.

## When an answer can change

Before considering reuse across calls, compare **complete documents**.
Identical SQL can come from different source positions. A change to a
module outside the selected query can prevent the whole project from
checking. A different physical column in an otherwise identical contract
can change the SQL itself.

* Reopen and validate the [trusted sources](../../project-package.md#trusted-source-identity),
  project configuration, module selection and contract. A missing input or
  failed check must still produce its own result. For a package root keep
  the [complete dependency checks](../../project-package.md#what-is-checked)
  including manifest, lock, package identities and pinned contents.
* Distinguish each owner occurrence, module, selector and command mode.
  Preserve the full ordered source set, binding evidence, diagnostics,
  source ranges, owner order and multiplicity. The target, literal policy,
  rewrite rules and compiler semantics can also affect an answer.
* Compare edits, errors and reversions with fresh calls. Verify both the
  individual results and their combined status, including the output limit.
  A proof of reuse would have to cover additions, removals and changes in
  available evidence as well as edits to an existing definition.

These are necessary checks. This review establishes no sufficient key
for persistent caching or for retaining Project IR across calls.
