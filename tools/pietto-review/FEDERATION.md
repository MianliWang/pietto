# Review a cross-database plan offline

Use the standalone Linux `pietto-import` tool to propose an evaluation
at one provider using rows from one or more providers. It reads local
evidence and writes JSON to standard output. The following two commands
never open a database, transport rows, issue a grant or run the query.
There is a separate [synthetic join experiment](#run-a-synthetic-join).

```text
pietto-import plan-federation FILE DIALECT REVIEW CUT
pietto-import verify-federation FILE DIALECT REVIEW CUT PLAN
```

- `FILE` is a SQL report and `DIALECT` is the proposed executor's
  dialect. `REVIEW` is the completed questionnaire from
  [`review-plan`](PLAN.md). Keep its original `inputs`, including
  repeated occurrences, and fill in both sets of observations.
- `CUT` records independent observations of the providers at one
  coordinated point in time. Obtain it from the people responsible
  for the data and reader policies. The same local timestamp at two
  sites is insufficient evidence. Compare the snapshot identifiers
  with records from a trusted coordinator.
- `PLAN` is the first command's saved output. Protect all five inputs.
  Names, roles, masks, tenant identifiers and policy details may be
  sensitive. Keep credentials and connection strings out of these files.

## Try the two commands

[Build the tool](README.md#build-and-test) and run this synthetic example
from the checkout root. The report reads a local ledger and quantities
from another provider. The same fixture describes both observations
below so the example is reproducible. For a real review, collect the
snapshot evidence independently.

```sh
tool=tools/pietto-review/target/debug/pietto-import
work=$(mktemp -d)
printf '%s\n' 'SELECT a.id,b.units FROM app.ledger a LEFT JOIN app.lines b ON a.id=b.id' > "$work/report.sql"
"$tool" review-plan "$work/report.sql" postgres > "$work/questionnaire.json"
python3 - "$work" <<'PY'
import json, pathlib, sys

root = pathlib.Path(sys.argv[1])
review = json.loads((root / "questionnaire.json").read_text())
review.update(common_snapshot="cut42", executor="west")

def observation(provider, table):
    columns = ["id"] if table == "ledger" else ["units", "id"]
    return dict(
        provider=provider, catalog="shop", binding=table + "_v2",
        epoch="42", snapshot="cut42", role="reader", tenant="east",
        view_authority="caller", policy_version="v3", row_filter="own_tenant",
        grant="allow", equality="binary", order="binary", precision="exact",
        time_zone="UTC", columns=[
            dict(name=c, type="bigint", nullable=False, mask="none", grant="allow")
            for c in columns
        ],
    )

local, remote = review["inputs"]
local.update(source=observation("west", "ledger"), proposed=observation("west", "ledger"))
remote.update(source=observation("east", "lines"), proposed=observation("west", "lines"),
              transfer="allow")

def provider(name, dialect, snapshot_id, tables):
    return dict(provider=name, dialect=dialect, snapshot_id=snapshot_id, relations=[
        dict(name=["app", table], observation=observation(name, table)) for table in tables
    ])

cut = dict(format="pietto-federation-cut-v1", common_snapshot="cut42", epoch="42",
           providers=[provider("west", "postgres", "west-923", ["ledger", "lines"]),
                      provider("east", "mysql", "east-78", ["lines"])])
for kind, doc in [("review", review), ("cut", cut)]:
    (root / (kind + ".json")).write_text(json.dumps(doc))
PY
"$tool" plan-federation "$work/report.sql" postgres "$work/review.json" "$work/cut.json" > "$work/plan.json"
"$tool" verify-federation "$work/report.sql" postgres "$work/review.json" "$work/cut.json" "$work/plan.json"
```

The planned steps read the ledger at `west`, read lines at `east`,
transfer the referenced fields to `west`, then evaluate the report at
`west`. For `b`, `references` is `[1, 0]`. The join uses `id` at
physical position 1 before the projection uses `units` at position 0.
Set the remote `snapshot_id` to `east-79` and recheck the saved plan.
The result is `federation_mismatch`.

## Supply the snapshot evidence

Every object has exactly the fields shown above. `common_snapshot` and
`epoch` must match both observations on every input. Record each provider
once with its engine and its own nonblank `snapshot_id`. Use the same
identifier rules as the [questionnaire](PLAN.md#collect-evidence).
Each provider supplies one `relations` entry per distinct two-part name
seen there. `observation` must match the corresponding complete `source`
or `proposed` record, including the physical binding, reader, policy,
column order, types, nullability, masks and grants. A local input uses
one observation for both sides. A self-join uses one observation per
provider and retains separate input ordinals and aliases.

The comparison requires a single role, tenant, equality, order, precision
and time zone for this evaluation. A different provider requires an
explicit transfer allowance for each occurrence. Two names for one
catalog and binding at the same provider, or column names that collide
under ASCII case folding, require separate review. The tool refuses
ambiguous, missing, conflicting and extra observations.

## Read and verify the proposal

The plan preserves SQL occurrence order. Each `read` identifies a
provider and input. A `transfer` depends on its read, and the final
`evaluate` depends on the local reads and transfer results in input
order. Step and column positions start at zero. Repeated references
remain in join, filter, grouping, projection and ordering traversal
order. Ordering by an output slot adds no source read. `columns` lists
each referenced physical field once in storage order. Preserve row
multiplicity, even if a relation contributes no projected fields.
Source filters and masks still apply. The plan contains no remote SQL.

The plan binds the exact SQL, questionnaire and snapshot file bytes
by SHA-256. It also records a digest of each side's compact JSON
observation with sorted object keys. Verification rebuilds the whole
plan from those three files and compares every field and ordered array
with the saved JSON. Whitespace in the saved plan is immaterial. The
verification result includes the digest of the plan bytes it read.
An edit to any of the three inputs requires a fresh review.

Exit 0 still means `manual_review`, including when `matches` is true.
The tool can compare supplied evidence. It cannot establish the actual
snapshot, discover an omitted policy, authenticate an observation or
prove distributed isolation, SQL equivalence or server support. Check
the original report and transfer authority separately before use.

## Limits and refusals

Use `postgres`, `mysql`, `duckdb` or `sqlite` as the executor. A source
provider may also use `snowflake`, `bigquery`, `trino` or `redshift`.
The name binds evidence about that provider. Only the executor dialect
parses the SQL, under the [single SELECT restrictions](PLAN.md#interpret-the-result).
The parser profile makes no server version claim. The normal
[SQL input limits](EFFECTS.md#when-review-stops) apply, including
64 KiB per SQL file. Each JSON file is limited to 1 MiB with unique
object keys and up to 256 columns per observation. A plan too large
to recheck is refused. All paths come from the command line.

Exit 2 writes a JSON error on stderr and leaves stdout empty. For
`federation_hold`, run `review-plan FILE DIALECT REVIEW` for the original
holds and issues. Recheck provider membership, scope, field bindings
and policy observations on other evidence errors. Treat a
`federation_mismatch` as a stale or altered plan.

## Run a synthetic join

Use this Linux experiment only with disposable synthetic fixtures.
It evaluates integer joins across two to four local SQLite images.
The result contains the projected values. Keep the files and standard
output private. Supply a separate approval from a trusted source for
the exact saved plan and image bytes, in SQL input order.

```text
pietto-import run-federation FILE sqlite REVIEW CUT PLAN --allow-synthetic APPROVAL FIRST.db SECOND.db [THIRD.db [FOURTH.db]]
```

The command first rebuilds and compares the entire plan. It checks
all approvals and policies before reading any image, then checks every
SHA-256 digest before decoding the approved bytes. Only paths given
on the command line are opened. Each image is copied into a read-only
in-memory SQLite database. The tool uses fixed queries to check the
schema and read the evidence and records. It evaluates the report in Rust.
It never submits the report SQL, opens the original databases through
SQLite, contacts a server or acquires credentials.

### Try the synthetic example

Run from the checkout root after building the tool. Python needs a
SQLite build with `STRICT` tables. This example creates and approves
its own test data. Never use it to approve files from another source.

```sh
tool=tools/pietto-review/target/debug/pietto-import
work=$(mktemp -d)
printf '%s\n' 'SELECT a.id,b.units FROM app.ledger a LEFT JOIN app.lines b ON a.id=b.id' > "$work/report.sql"
"$tool" review-plan "$work/report.sql" sqlite > "$work/review.json"
python3 - "$work" "$tool" <<'PY'
import hashlib, json, pathlib, sqlite3, subprocess, sys

root, tool = pathlib.Path(sys.argv[1]), sys.argv[2]
sql, review, cut, plan = (root / name for name in
                         ("report.sql", "review.json", "cut.json", "plan.json"))
doc = json.loads(review.read_bytes())
doc.update(common_snapshot="cut42", executor="west")
west, east = [
    dict(provider=p, dialect="sqlite", snapshot_id=s, relations=[])
    for p, s in [("west", "west-923"), ("east", "east-78")]
]
for item, site, table, fields in zip(doc["inputs"], [west, east],
                                     ["ledger", "lines"], [["id"], ["units", "id"]]):
    facts = dict(provider=site["provider"], catalog="shop", binding=table,
                 epoch="42", snapshot="cut42", role="reader", tenant="test",
                 view_authority="base", policy_version="v1", row_filter="none",
                 grant="allow", equality="binary", order="binary", precision="exact",
                 time_zone="UTC", columns=[
                     dict(name=f, type="bigint", nullable=f == "id", grant="allow", mask="none")
                     for f in fields])
    item.update(source=facts, proposed=dict(facts, provider="west"))
    name = ["app", table]
    site["relations"].append(dict(name=name, observation=facts))
    if site is east:
        item["transfer"] = "allow"
        west["relations"].append(dict(name=name, observation=item["proposed"]))
review.write_text(json.dumps(doc))
cut.write_text(json.dumps(dict(format="pietto-federation-cut-v1", common_snapshot="cut42",
                              epoch="42", providers=[east, west])))
plan.write_bytes(subprocess.check_output([tool, "plan-federation", sql, "sqlite", review, cut]))

def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

snapshots = []
for item, site, columns, rows in zip(json.loads(plan.read_bytes())["inputs"], [west, east],
        ["c0 INTEGER", "c0 INTEGER NOT NULL, c1 INTEGER"],
        ["(1),(2),(NULL)", "(5,1),(5,1),(7,NULL)"]):
    name = site["relations"][0]["name"]
    path = root / (name[1] + ".db")
    identity = dict(provider=site["provider"], snapshot_id=site["snapshot_id"])
    evidence = dict(identity, format="pietto-synthetic-snapshot-v1", name=name,
                    epoch="42", common_snapshot="cut42",
                    source_observation_sha256=item["source_observation_sha256"])
    db = sqlite3.connect(path)
    db.execute("CREATE TABLE evidence(document TEXT NOT NULL) STRICT")
    db.execute(f"CREATE TABLE records({columns}) STRICT")
    db.execute("INSERT INTO evidence VALUES (?)", [json.dumps(evidence)])
    db.execute(f"INSERT INTO records VALUES {rows}")
    db.commit()
    db.close()
    snapshots.append(dict(identity, sha256=digest(path)))
approval = dict(format="pietto-federation-synthetic-v1", plan_sha256=digest(plan),
                snapshots=snapshots)
(root / "approval.json").write_text(json.dumps(approval))
PY
"$tool" run-federation "$work/report.sql" sqlite "$work/review.json" "$work/cut.json" \
  "$work/plan.json" --allow-synthetic "$work/approval.json" "$work/ledger.db" "$work/lines.db"
```

The result contains `[1,5]` twice, `[2,null]` and `[null,null]` in
`rows`. Two null keys do not match. Compare rows with multiplicity,
without assuming order. Each entry in `columns` records the output name,
zero-based plan input and physical position, type and nullability. A
right column of a left join is nullable even if its source disallows nulls.
The result binds the plan and approval bytes by digest and reports
`execution: "local_synthetic"` and `snapshot_evidence: "caller_attested"`.
The tool cannot authenticate the approver, establish the origin of the
data or prove that a coordinator took a consistent snapshot.

### Filter, group and sort

Replace the SQL in the example above with this query and rerun the
whole example to rebuild the review, plan, images and approval.

```sql
SELECT a.id, COUNT(*) AS n, COUNT(b.units) AS matched, SUM(b.units) AS total
FROM app.ledger a LEFT JOIN app.lines b ON a.id=b.id
WHERE a.id IS NOT NULL
GROUP BY a.id
ORDER BY total DESC NULLS LAST, a.id
```

Expect `[1,2,2,10]` and `[2,1,0,null]` in that order. The second
ledger row survives the left join even without a line. Its padded null
counts toward `COUNT(*)` but contributes no units. Aggregate columns
record the argument's input and position, both null for `COUNT(*)`.
Counts are never nullable. Other aggregates can return null.

To test a third input, for example `JOIN app.rates c ON c.id=b.units`,
include the new relation in the source provider's cut and at the executor,
and add the new provider if needed. Append its approval entry and image
path in the same order as the report. For a second occurrence of the same
relation, repeat the approval entry and path. The cut still lists the
relation once per provider and both reads must have identical bytes.

### Execution limits

- Use at least two SQLite providers, including the executor, each
  supplying at least one input. All table and column grants must allow
  access. Give every remote input explicit transfer permission. Leave
  each local input's transfer null. Use the exact comparison settings shown,
  base tables, no filters or masks, and matching reader and policy
  evidence. Every physical column must be referenced.
- Use one to three inner or left joins. Each `ON` must equate a qualified
  column from an earlier input to one from the new input. Project up to
  16 qualified columns or aggregates.
  Use simple, unquoted, lowercase identifiers and aliases. Choose names
  that work in every position, avoiding SQLite reserved words, join
  modifiers and operators such as `isnull`. Repeated projections are
  allowed.
- In `WHERE`, compare qualified columns and signed decimal 64-bit
  integers with `=`, `<>`, `<`, `<=`, `>` or `>=`, or test a qualified column
  with `IS NULL` or `IS NOT NULL`. Combine up to 16 tests with `AND`, `OR`
  and parentheses. Filtering follows all joins.
- Group by up to 16 qualified columns. Give each `COUNT(*)`, `COUNT`,
  `MIN`, `MAX` or `SUM` an alias. Except for `COUNT(*)`, each takes one
  qualified column. A nonaggregate output must be a group key in a
  grouped or aggregate query. Without keys an aggregate returns one
  row even on empty input. `federation_overflow` means a group’s positive
  or negative subtotal could overflow a signed 64-bit sum in some order.
- Sort on up to 16 projected qualified columns, unique explicit output
  aliases or one-based output positions. Use `ASC` or `DESC` with optional
  `NULLS FIRST` or `NULLS LAST`. By default nulls sort low. Order among
  ties is unspecified. There is no `LIMIT`, `DISTINCT`, `HAVING` or window.
- Supply one closed, self-contained, single-link regular file per occurrence with
  no WAL or pending changes. The tool refuses adjacent `-wal`, `-shm`
  and `-journal` entries. Each image may contain only the two
  `STRICT` tables shown. Use the exact schema spelling in the example,
  one JSON evidence row and 1–8 `INTEGER` columns named `c0`, `c1`
  and so on in physical order. Use `NOT NULL` exactly where the
  corresponding `bigint` observation requires it. Digests use lowercase
  hexadecimal. Even a whitespace edit to the plan requires fresh approval.
- Each image and JSON file is limited to 1 MiB and each value read from
  an image to 16 KiB, including the evidence document. The command refuses
  more than 256 rows per input, 4,096 rows after any join (even before
  filtering or grouping), or 1 MiB of JSON
  output including the newline. An error exits 2 with no rows.
  Check `federation_approval` and `federation_digest` against trusted
  bytes. Recheck the attestation for `federation_evidence`, the image,
  its number of rows and its schema for `federation_image` or
  `federation_schema`, and the subset above for `federation_policy` or
  `federation_operation`.
