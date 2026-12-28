# Before replacing a legacy report

Start with the intended grain, the physical relations and the readers of
one report. Record the source engine, exact version and session settings,
parameter types, schema and privileges. Keep the source query, its
downstream interface and a rollback path. Compilation alone cannot show
that an existing reader will see the same data.

[`pietto import scan`](../import.md#read-an-inventory) lists the SQL files in
a directory. [`pietto import convert`](../import.md#try-one-report) converts
supported statements and points to constructs it refuses. Neither runs SQL.

## Compare behavior

If you have both result files, [`pietto import compare-results A B`](../import.md#compare-two-results)
compares columns by position and counts duplicate rows. It ignores row order
and reports column name differences without treating them as unequal values.
Check the expected ordering, labels and exact types separately.

On a controlled copy with the same inputs, compare column labels in order,
types, NULLs, duplicate counts and errors. Match rows as a multiset unless
the query specifies an order. Respect the choices allowed by ties, especially
at a limit. Repeat with a changed snapshot. Include empty input, one absent
match, all-NULL measures, a duplicate, a boundary value and an update or
deletion. Record which observations remain unknown.

When a database upgrade is involved, separate three observations.

| Observation | What it can distinguish |
| --- | --- |
| Original report on the old engine | The historical behavior to preserve |
| Original report on the new engine | Changes due to the engine, settings or schema |
| Generated SQL on the new engine | Further differences introduced by the translation and compiler |

If the middle observation is unavailable, keep the attribution open. If
only saved results remain, retain their provenance and limits. Recheck a
parser upgrade separately on the same text and database. In particular,
inspect newly accepted queries, dropped syntax, precedence, name binding,
output labels and changed locations. A successful parse carries no
execution authority.

## Three examples that need more evidence

Run [relational.sql](../../tools/proofs/relational.sql) only in a fresh
disposable PostgreSQL instance as its administrator. The script creates
its own local objects and two roles in a transaction, checks the results
and rolls back. Stop on the first failure. Discard the instance afterwards.
The examples ran on PostgreSQL 18.6. They exercise native SQL directly.
Pietto never executes them during compilation.

### Recursive input

In the diamond from 1 through 2 and 3 to 4, counting paths gives two
occurrences of 4. Counting reachable vertices gives one. Adding the edge
from 4 back to 1 reaches a fixed point with UNION over the vertex. Include
depth and the same vertex can occur again in a different row. The depth
predicate in the example is an explicit part of that query. Inferring it
would change the answer. An empty anchor and an anchor containing one NULL
also differ.

Use [finite graph replay](../../tools/pietto-review/GRAPH.md) to inspect these cases.
Use a [recursive let](../language.md#recursive-relation-lets) for a literal
graph or a walk over integer source columns. With `union distinct`, the
finite set of seeds and destinations bounds the set of reachable vertices.
With `union all limit N`, each path contributes a row up to depth N.
A more general recursive relation needs an explicit anchor, a typed step,
per-column type and nullability convergence, a row equality rule and a
termination policy for each target. Preserve multiplicity in provenance.
A recursion bound in a parser cannot establish termination of the query.
Keep ordinary module and local binding cycles under the current rules.
For queries outside these forms, keep the original materialized result
under its current owner.

### Different providers

Two sources report 40 and 60 at one epoch, then 10 and 90 at the next.
Both totals are 100. Combining the first 40 with the later 90 yields 130.
The test uses local rows labelled by provider and epoch. It cannot
establish distributed snapshot isolation.

Use the [plan review](../../tools/pietto-review/PLAN.md) to compare observations.
For each input identify the provider, catalog, binding, role and time
boundary. For each operation establish where it is evaluated and which
equality, order, precision and time zone apply. The example loses one
unit through floating point, changes the local time of an instant and
distinguishes case folding from exact comparison. Reject a proposed
transfer when policy disallows moving the data, the receiver cannot
read the exact type, or the required common snapshot is unknown.
Compiling a query supplies none of those permissions.
The standalone [federation review](../../tools/pietto-review/FEDERATION.md)
can record the steps for a simple query and recheck them against the
original SQL, completed review and separate snapshot evidence.

### Visibility

Reading the same ledger through a caller-authority view gives the east
role two rows, one non-NULL value and a total of 12. The west role gets
one row and 20. The owner-authority view yields three rows and 32 for
both roles. The example also exercises an alias, a join and a revoked
grant. After revocation the caller view fails with SQLSTATE `42501`.

Compare [reader evidence](../../tools/pietto-review/PLAN.md) for each intended role.
Keep the actual view and policy path. Verify row filters, masks, tenant
identity and grants with each intended reader, again after changes in
access. A projection, aggregate, exported schema, cache entry or saved
result cannot grant fresh access. Do not replace a view with a base table
or distribute an export on the strength of column equality.

## Stopping conditions

- [Inspect the whole script](../../tools/pietto-review/EFFECTS.md). A SELECT body does not describe the effects of a model build. Keep
  hooks, incremental branches, writes, schema changes and materializations
  in their original system. A top-level query can contain modifying CTEs,
  locking reads, SELECT INTO or functions with effects. No automatic
  execution of imported text. Reconsider writes only with a change in
  scope covering privileges, transaction boundaries, retries and recovery.
- [Finite delivery](../execution.md) ends at a particular attempt. Stopping
  after the final batch can leave delivery incomplete. Saved checkpoints
  describe captured output. They cannot resume a changing source. A future
  continuous query goes beyond [finite replay](../../tools/pietto-review/STREAM.md)
  and would need an owner for event time, watermarks, late
  data, retractions, duplicates, retention, cancellation and recovery.
- A [review](../../skills/pietto-review/SKILL.md) can explain and compile
  code. Preserve human edits. Changing a source, upstream binding, target,
  role or proposed effect invalidates an earlier review. A trusted local
  operator can [approve one candidate](../../tools/pietto-review/ACTIONS.md)
  for a new directory. Reconcile partial or unknown outcomes before a
  retry. This grants no authority to change the source project, execute
  queries, switch consumers, publish or deploy.

## Who owns execution?

For a migration, write down what must still be true after the process
that compiled the query exits. Assign each guarantee to a named owner
before replacing the existing report.

| Example | What Pietto can check or generate | What still needs an execution owner |
| --- | --- | --- |
| Which orders can be reached in three links? | A [bounded walk](../language.md#recursive-relation-lets) using joins | The selected database evaluates it against its own snapshot. |
| Which orders can be reached at any distance in a live table? | A recursive CTE for `union distinct` over integer order IDs. | Check that the source columns match the declaration. Handle resource limits, including MySQL's recursion limit, as failures of the statement. |
| Which customers have no orders across two stores? | [Compare snapshots and reader evidence](../../tools/pietto-review/PLAN.md) | An existing integration job must establish a common snapshot, transport the data and enforce access. |
| Has a backfill already changed an order? | Show a [change](../spec/cli-json-v1.md#emit-change) with the predicate and target spelled out. | A migration system must resolve the object, own transactions and reconcile a lost acknowledgement before retrying. |
| Is a five-minute total final after a late order? | [Replay a finite event trace](../../tools/pietto-review/STREAM.md) | A stream processor owns offsets, watermarks, state retention, restarts and output delivery. |

Before proposing a new service, reproduce the missing guarantee on a
real workload. Test the existing owner's recovery when a process stops
between writing output and recording progress. If the owner can recover,
keep that responsibility there. Otherwise document the smallest missing
operation, the evidence for detecting success, who may retry it and how
to recover an ambiguous outcome.
