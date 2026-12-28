# Review a cross-database plan offline

Use the standalone Linux `pietto-import` tool to propose an evaluation
at one provider using rows from one or more providers. It reads local
evidence and writes JSON to standard output. It never connects to a
database, transports rows, issues a grant or runs the query.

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
remain in join, filter and projection traversal order. `columns` lists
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
