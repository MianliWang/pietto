"""Query bundles, explicit values and repeated calls of the public execution
alpha, without a database.

export_bundle and load_bundle under the caller's own trust records, exact
value binding to a bind-safe query's slots, repeated calls that share only the
immutable template, and invalidation by a code change, through the real
public layer and private owners. The real-database and installed-consumer
witnesses are tests/_pietto_execution_api_probe.py.
"""

from __future__ import annotations

import hashlib
import json
import shutil
from decimal import Decimal
from typing import Any

import pytest

import _pietto_execution_api as api
import _pietto_sql_emission as emission_cases
import _pietto_sql_enums as enums
from pietto.compiler import ProjectSession
import pietto.execution as execution

PASSWORD = "pw-8c41d2-never-shown"
PREMISE = execution.PostgresDeploymentPremise(schemas=("fixture", "pg_catalog"))
CHANGED = "0" * 64  # the identity a patched code change reports


def compiled(project, policy="bind-safe", kind="table", dialect="postgres"):
    return execution.compile_query(
        project,
        module="main.pietto",
        kind=kind,
        name="active_items",
        dialect=dialect,
        emission_contract="contract.json",
        literal_policy=policy,
    )


def variant(directory, where, extra="", kind="table"):
    """The documented project with another condition, an appended clause or
    the other declaration kind."""
    project = api.write_example(directory)
    path = project / "main.pietto"
    text = path.read_text(encoding="utf-8")
    assert text.count("    where id > 1\n") == 1
    text = text.replace("    where id > 1\n", "    where " + where + "\n")
    path.write_text(
        text.replace("table active_items", kind + " active_items") + extra,
        encoding="utf-8",
    )
    return project


def records(bundle):
    return dict(
        expected_pin=bundle.pin,
        accepted_producer=bundle.producer,
        accepted_compatibility=bundle.compatibility,
    )


def load(bundle, payload=None, **changes):
    """load_bundle with `bundle`'s own records, `changes` replacing some."""
    return execution.load_bundle(
        bundle.payload if payload is None else payload, **(records(bundle) | changes)
    )


def own_records(bundle, payload):
    """load_bundle of changed bytes under the records that they give."""
    size = len(payload).to_bytes(8, "big")
    return load(
        bundle,
        payload,
        expected_pin=hashlib.sha256(
            b"pietto.compiled-execution.content.v1\0" + size + payload
        ).hexdigest(),
        accepted_producer=hashlib.sha256(
            b"pietto.compiled-build.v2\0" + payload
        ).hexdigest(),
    )


def project_with(directory, body):
    """The documented project with `body` after its shape and source; returns
    the project and its main.pietto text."""
    project = api.write_example(directory)
    path = project / "main.pietto"
    text = path.read_text(encoding="utf-8").split("table active_items:")[0] + body
    path.write_text(text, encoding="utf-8")
    return project, text


def test_public_compile_and_bundle_accept_a_computed_order_key(tmp_path):
    """A computed ORDER key retains its expression provenance without a use."""
    project, _ = project_with(
        tmp_path / "computed-order",
        "table active_items:\n    from items\n    select:\n        label\n        normalized = upper(label)\n"
        "    order by:\n        upper(label)\n",
    )

    query = compiled(project)
    exported = execution.export_bundle(query)
    loaded = load(exported)

    assert query.origin == "live"
    assert loaded.origin == "bundle"
    assert facts(loaded) == facts(query)


def test_public_compile_and_bundle_accept_a_joined_computed_key(tmp_path):
    """A key computed from both JOIN sides, MIN/MAX over a joined LET value and
    ordering by the key's output cross the public compile and bundle layer."""
    project, _ = project_with(
        tmp_path / "joined-computed-key",
        "table active_items:\n    from items\n    let r = items\n"
        "    inner join r on items.id == r.id\n"
        "    let later = items.id > r.id or r.id > 12\n"
        "    let level = r.id + items.id * 0\n    group by:\n        later\n"
        "    select:\n        later\n        total = count()\n"
        "        low = min(level)\n        top = max(level)\n"
        "    order by:\n        later\n",
    )

    query = compiled(project)
    loaded = load(execution.export_bundle(query))

    assert query.origin == "live" and loaded.origin == "bundle"
    assert query.slots == ("Int", "Int")
    assert facts(loaded) == facts(query)


def test_public_compile_and_bundle_accept_a_captured_computed_column(tmp_path):
    """A `let` reads and returns a captured computed column, of unknown nullability, that the
    INNER JOIN beside it proves non-null, and one that a LEFT JOIN extends with nulls."""
    for kind, key in (("inner", "base.v"), ("left", "bumped.v")):
        project, _ = project_with(
            tmp_path / kind,
            "table base:\n    from items\n    select id, v = id + 1\n"
            "table active_items:\n    let seen:\n"
            f"        capture {key[:-2]}\n        from items\n"
            f"        where items.id == {key}\n        select x = {key}\n"
            "    from base\n    let bumped = base\n"
            f"    {kind} join bumped on bumped.id == base.v\n"
            "    where base.id not in seen\n    select a = base.id, b = bumped.v\n",
        )
        query = compiled(project)
        loaded = load(execution.export_bundle(query))

        assert query.origin == "live" and loaded.origin == "bundle"
        assert facts(loaded) == facts(query)


KEYED = """table named:
    from items
    select key = id if label != "x" else None, label

table numbered:
    from items
    select:
        id
        label
        place = row_number() window(partition by label order by id)

table one:
    from items
    where Float(id) == 1.0
    select id, label

table active_items:
    from items
"""


@pytest.mark.parametrize(
    "rows",
    (
        "    inner join named on named.key == items.id\n    select total = sum(items.id)\n",
        "    left join numbered on numbered.label == items.label and numbered.place == 1\n"
        "    group by items.label\n"
        "    select total = sum(items.id), other = max(numbered.id)\n",
        "    cross join one\n    inner join named on named.key == items.id\n"
        "    select a = sum(items.id * one.id), n = count(named.label)\n",
    ),
    ids=("optional-key", "first-of-a-partition", "a-value-and-a-key"),
)
def test_a_total_proved_by_facts_of_other_rows_compiles_and_loads(tmp_path, rows):
    """Its records say only that each row is read once, which a load takes from them."""
    project, text = project_with(tmp_path / "keyed", KEYED + rows)
    keyed = text.replace(
        "    label: Text\n", "    label: Text\n    key = unique(id)\n", 1
    )
    (project / "main.pietto").write_text(keyed, encoding="utf-8")
    for policy in ("preserve", "bind-safe"):
        query = compiled(project, policy)
        bundle = execution.export_bundle(query)
        assert facts(load(bundle)) == facts(query)
    if "cross join one" in rows:
        # The count rests on the number: 2.0**53 is equal to two Ints, so `one` may have two rows.
        assert literals(query, keyed) == ['"x"', "1.0"]
        run(query, ("x", 2.0))
        assert refused(run, query, ("x", 2.0**53)) == (
            "PIE-R1004",
            "slot_value_out_of_range",
        )


@pytest.mark.parametrize(
    ("column", "slot", "kept"),
    (
        ("1 if items.id > 3 else 0", 2, True),
        ("0 if items.id is None else 1", 0, True),
        # A constant beside a value of the row counts the rows of the table, whatever it is.
        ("items.id if items.id > 3 else 0", 1, False),
    ),
)
@pytest.mark.parametrize(
    "between",
    (
        "    from flags\n    select shown = coalesce(flag, 0)\n",
        "    union all flags, flags\n",
        "    from flags\n    inner join one on one.w == flags.w\n    select shown = flags.flag\n",
    ),
    ids=("table", "union", "join"),
)
@pytest.mark.parametrize(
    "reader", ("sum({})", "sum(row.{} for row in group if row.{} > 3)")
)
def test_a_binding_keeps_the_zero_that_a_sum_takes_for_no_row(
    tmp_path, column, slot, kept, between, reader
):
    """`one` has rows without an item, whose 0 adds nothing; another number there would count."""
    added = "shown" if "shown" in between else "flag"
    rows = (
        "table one:\n    values(w: Int):\n        1\n        2\n\n"
        "table flags:\n    from one\n    left join items on items.id == one.w\n"
        f"    select w = one.w, flag = {column}\n\ntable again:\n{between}\n"
        f"table active_items:\n    from again\n    select total = {reader.format(added, added)}\n"
    )
    project, text = project_with(tmp_path, rows)
    path = project / "main.pietto"
    path.write_text(
        text.replace("    label: Text\n", "    label: Text\n    key = unique(id)\n", 1),
        encoding="utf-8",
    )
    query = compiled(project)
    written = {"0": 0, "1": 1, "3": 3}
    values = [written[text] for text in literals(query, path.read_text("utf-8"))]
    assert values[slot] == 0
    for held in (query, load(execution.export_bundle(query))):
        run(held, tuple(value or 0 for value in values))
        run(held, tuple(value and value + 4 for value in values))
        changed = tuple(5 if at == slot else value for at, value in enumerate(values))
        if kept:
            code = ("PIE-R1004", "slot_value_out_of_range")
            assert refused(run, held, changed) == code
        else:
            run(held, changed)


@pytest.mark.parametrize(
    ("source", "condition", "value", "kept"),
    (
        ("items.id", "n is None", "n", True),
        ("items.id", "n is None and w > 1", "n", True),
        ("items.id", "n is not None", "n", False),
        ("items.id", "w > 1", "n", False),
        ("items.id", "w > 1", "n + None", True),
        ("items.id + None", "w > 1", "n", True),
        ("1 + None", "w > 1", "n + 2", True),
    ),
)
def test_a_binding_keeps_zero_beside_a_field_fixed_to_none(
    tmp_path, source, condition, value, kept
):
    rows = (
        "table one:\n    values(w: Int):\n        1\n        4\n\n"
        "table sales:\n    from one\n    left join items on items.id == one.w\n"
        f"    select w = one.w, n = {source}\n\n"
        f"table flags:\n    from sales\n    where {condition}\n"
        f"    select flag = {value} if w > 3 else 0\n\n"
        "table active_items:\n    from flags\n    select total = sum(flag)\n"
    )
    project, text = project_with(tmp_path, rows)
    path = project / "main.pietto"
    text = text.replace(
        "    label: Text\n", "    label: Text\n    key = unique(id)\n", 1
    )
    path.write_text(text, encoding="utf-8")
    query = compiled(project)
    values = tuple(int(value) for value in literals(query, text))
    assert values[-1] == 0
    for held in (query, load(execution.export_bundle(query))):
        run(held, values)
        changed = (*values[:-1], 5)
        if kept:
            assert refused(run, held, changed) == (
                "PIE-R1004",
                "slot_value_out_of_range",
            )
        else:
            run(held, changed)


@pytest.mark.parametrize(
    "reader", ("sum(flag)", "sum(r.flag for r in group if r.w > 2)")
)
@pytest.mark.parametrize(
    ("value", "kept"),
    (
        ("1 if items.id > 3 else 2", True),
        ("items.id if items.id > 3 else 2", False),
    ),
)
def test_a_binding_follows_a_let_beside_zero(tmp_path, reader, value, kept):
    rows = (
        "table one:\n    values(w: Int):\n        1\n        4\n\n"
        "table flags:\n    from one\n    left join items on items.id == one.w\n"
        f"    let choice = {value}\n    let shown = choice\n"
        "    select w = one.w, flag = shown if items.id is not None else 0\n\n"
        f"table active_items:\n    from flags\n    select total = {reader}\n"
    )
    project, text = project_with(tmp_path, rows)
    text = text.replace(
        "    label: Text\n", "    label: Text\n    key = unique(id)\n", 1
    )
    (project / "main.pietto").write_text(text, encoding="utf-8")
    query = compiled(project)
    values = tuple(int(value) for value in literals(query, text))
    slot = values.index(0)
    changed = tuple(5 if i == slot else v for i, v in enumerate(values))
    for held in (query, load(execution.export_bundle(query))):
        run(held, values)
        if kept:
            assert refused(run, held, changed) == (
                "PIE-R1004",
                "slot_value_out_of_range",
            )
        else:
            run(held, changed)


def test_a_binding_can_change_a_zero_projected_alone(tmp_path):
    project, text = project_with(
        tmp_path,
        "table flags:\n    from items\n    select flag = 0\n\n"
        "table active_items:\n    from flags\n    select total = sum(flag)\n",
    )
    query = compiled(project)
    assert literals(query, text) == ["0"]
    for held in (query, load(execution.export_bundle(query))):
        run(held, (5,))


def test_a_binding_keeps_a_constant_zero_even_without_a_join(tmp_path):
    project, text = project_with(
        tmp_path,
        "table flags:\n    from items\n"
        "    select flag = 1 if id > 3 else 0, keep = 1 if id > 4 else 0\n\n"
        "table active_items:\n    from flags\n"
        "    select total = sum(row.flag for row in group if row.keep > 1)\n",
    )
    query = compiled(project)
    values = tuple(int(value) for value in literals(query, text))
    value, test = (i for i, number in enumerate(values) if number == 0)
    for held in (query, load(execution.export_bundle(query))):
        # Only the value is added. Its filter may change.
        run(held, tuple(5 if i == test else v for i, v in enumerate(values)))
        changed = tuple(5 if i == value else v for i, v in enumerate(values))
        assert refused(run, held, changed) == ("PIE-R1004", "slot_value_out_of_range")


def test_a_total_whose_proof_needs_the_value_of_a_literal_does_not_compile(tmp_path):
    """No number is above 5 and below 3, but one is above 0 and below 100, which a caller of the
    saved query may bind: then the JOIN shows a row of `one` for each item."""
    rows = (
        "table one:\n    values(w: Int):\n        1\n        2\n\n"
        "table active_items:\n    from one\n    left join items on items.id == one.w\n"
        "    where {test}items.id is None\n    select total = sum(one.w)\n"
    )
    project, _ = project_with(tmp_path / "none", rows.format(test=""))
    compiled(project)
    test = "(items.id > 5 and items.id < 3) or "
    project, _ = project_with(tmp_path / "bound", rows.format(test=test))
    for policy in ("preserve", "bind-safe"):
        with pytest.raises(execution.CompileRejected):
            compiled(project, policy)


@pytest.mark.parametrize(
    ("test", "slots", "taken", "refusals"),
    (
        (
            "(more.id > 5 and more.id < 3) or more.id is None",
            2,
            ((5, 3), (9, 9)),
            ((0, 100), (3, 5)),
        ),
        ("more.id == 5", 1, ((7,), (0,)), ()),
        ("(1 == 2 and more.id > 0) or more.id is None", 3, ((3, 4, 0),), ((2, 2, 0),)),
    ),
    ids=("no-number", "a-key", "two-constants"),
)
def test_a_binding_takes_no_value_that_makes_a_total_add_a_row_twice(
    tmp_path, test, slots, taken, refusals
):
    """The rows of the JOIN are one for each of `items` by the values of the literals, so a binding
    is held against what these prove with the bound ones."""
    rows = (
        "table active_items:\n    from items\n    let more = items\n"
        f"    left join more on more.label == items.label\n    where {test}\n"
        "    select total = sum(items.id)\n"
    )
    project, text = project_with(tmp_path / "bound", rows)
    keyed = "    label: Text\n    key = unique(id)\n"
    (project / "main.pietto").write_text(
        text.replace("    label: Text\n", keyed, 1), encoding="utf-8"
    )
    query = compiled(project)
    loaded = load(execution.export_bundle(query))
    for each in (query, loaded):
        assert each.slots == ("Int",) * slots
        for values in (None, *taken):
            run(each, values)
        for values in refusals:
            found = refused(run, each, values)
            assert found == ("PIE-R1004", "slot_value_out_of_range"), values


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_total_that_rests_on_keys_of_other_modules_compiles_and_loads(
    tmp_path, target
):
    """One JOIN by a part of a key that `on` completes, and one that a table hides."""
    import _pietto_sql_check_project as checked

    root = checked.relied(tmp_path, target)
    for name in ("priced", "facts_mean"):
        query = execution.compile_query(
            root,
            module="main.pietto",
            kind="query",
            name=name,
            dialect=target,
            emission_contract="contract.json",
        )
        assert facts(load(execution.export_bundle(query))) == facts(query)


def test_a_mysql_bundle_loads_the_spaced_text_it_was_compiled_with(tmp_path):
    """The spaces that keep MySQL from binding one value for another are part
    of the compiled text: loading the bundle renders and checks it again."""
    from _pietto_sql_query_parameters import COPIED_VALUES, typed_case

    typed_case(tmp_path, "mysql", COPIED_VALUES)
    query = execution.compile_query(
        tmp_path / "mysql",
        module="main.pietto",
        kind="query",
        name="result",
        dialect="mysql",
        emission_contract="contract.json",
        literal_policy="bind-safe",
    )
    assert json.loads(query.emission)["sql"].count("CAST( ? AS SIGNED)") == 1  # pyright: ignore[reportArgumentType]
    loaded = load(execution.export_bundle(query))
    assert loaded.origin == "bundle" and facts(loaded) == facts(query)
    assert loaded.parameters == query.parameters


def test_compile_query_takes_duckdb_as_a_dialect_argument(tmp_path):
    """AD78.03: duckdb is a project dialect, so the documented project's
    postgres contract refuses the compile; it is not an argument error
    (PIE-R1002)."""
    with pytest.raises(execution.CompileRejected):
        execution.compile_query(
            api.write_example(tmp_path / "example"),
            module="main.pietto",
            kind="table",
            name="active_items",
            dialect="duckdb",
            emission_contract="contract.json",
        )


def literals(query, text):
    """The source text of each slot's literal, in slot order, found as the
    documentation says: slot i is fixed_values[i] of the bind-safe emission,
    and the `parameter` range of its literal site locates it."""
    document = json.loads(query.emission or b"")
    places = {
        r["subject"]["position"]: r["origins"][0]["sources"][0]["location"]
        for r in document["ranges"]
        if r["kind"] == "parameter"
    }
    lines = text.splitlines()
    found = []
    for slot, value in enumerate(document["fixed_values"]):
        assert value["slot"] == slot
        at = places[value["site"]["position"]]
        found.append(lines[at["line"] - 1][at["column"] - 1 : at["end_column"] - 1])
    return found


def access(user="reader", password=PASSWORD, port=5432):
    return execution.PostgresAccess("127.0.0.1", port, "app", user, password, "disable")


def run(query, values=None, **changes):
    arguments: dict[str, Any] = dict(
        route="postgres_rows", access=access(), premise=PREMISE, values=values
    )
    arguments.update(changes)
    return execution.execute(query, **arguments)


def refused(call, *arguments, **keywords):
    """(code, detail) of the RequestRejected that `call` raises; it carries no
    attempt and is chained to nothing."""
    with pytest.raises(execution.RequestRejected) as error:
        call(*arguments, **keywords)
    assert error.value.__cause__ is None and error.value.__context__ is None
    assert error.value.attempt is None and error.value.outcome is None
    return error.value.code, error.value.detail


def bound(handle):
    """The SQL text and native arguments an unopened attempt prepared."""
    request = handle._owner.request
    return request.artifact.rendered.sql, request.binding.arguments


def facts(query):
    return (
        query.module,
        query.kind,
        query.name,
        query.dialect,
        query.release,
        query.literal_policy,
        query.slots,
    )


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_only_postgresql_refuses_a_text_value_with_nul(tmp_path, target):
    """PostgreSQL `text` cannot hold NUL; MySQL receives and returns it whole."""
    import _pietto_sql_emission as probe

    item = probe.parameterized_fixture(
        target,
        "query result(label: Text):\n    from rows\n"
        '    where text == label or text == "x"\n    select id\n',
    )
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    query = execution.compile_query(
        tmp_path,
        module="main.pietto",
        kind="query",
        name="result",
        dialect=target,
        emission_contract="contract.json",
        literal_policy="bind-safe",
    )
    schema = json.loads(item["contract"])["sources"][0]["relation"]["namespace"]
    if target == "mysql":
        for text in ("\0", "a\0b"):
            handle = run(
                query,
                route="mysql_rows",
                access=execution.MySQLAccess(
                    "mysql.example.test", 3306, "app", "reader", PASSWORD, "/ca", "r"
                ),
                premise=execution.MySQLDeploymentPremise((schema,)),
                values=(text,),
                parameters={"label": text},
            )
            assert handle.outcome.end == "NOT_STARTED"
            handle.close()
        return
    inputs = dict(premise=execution.PostgresDeploymentPremise((schema, "pg_catalog")))
    for values, label, detail in (
        (("a\0b",), "a", "slot_value_mismatch:0:Text"),
        (("a",), "a\0b", "parameter_value_mismatch:0:Text"),
    ):
        assert refused(
            run, query, values=values, parameters={"label": label}, **inputs
        ) == ("PIE-R1006", detail)


def attempt_inputs(target, contract) -> dict[str, Any]:
    """What `run` needs for a query of `contract`'s relation, on no server."""
    schema = contract["sources"][0]["relation"]["namespace"]
    if target == "postgres":
        premise = execution.PostgresDeploymentPremise((schema, "pg_catalog"))
        return dict(premise=premise)
    return dict(
        route="mysql_rows",
        access=execution.MySQLAccess(
            "mysql.example.test", 3306, "app", "reader", PASSWORD, "/ca", "r"
        ),
        premise=execution.MySQLDeploymentPremise((schema,)),
    )


def slot_query(directory, target, source, policy="bind-safe"):
    """The query `result` of `source` over `probe`'s rows and its attempt's inputs."""
    import _pietto_sql_emission as probe

    item = probe.parameterized_fixture(target, source, "bind_safe_literals")
    probe.write_case(directory, item["source"])
    (directory / "contract.json").write_text(item["contract"], encoding="utf-8")
    query = execution.compile_query(
        directory,
        module="main.pietto",
        kind="query",
        name="result",
        dialect=target,
        emission_contract="contract.json",
        literal_policy=policy,
    )
    return query, attempt_inputs(target, json.loads(item["contract"]))


RATES = """query result:
    from rows
    where money * 0.0001 > 1.50 and id > 3
    select id
"""
FIRST = """table ranked:
    from rows
    select:
        id
        place = row_number() window(order by id)
        word = "ab"

query result:
    from ranked
    where place == 1 or lower(word) == word
    select id, raised = upper(word)
"""
# MySQL reads the groups from an index where the type of a column holds the constant beside it.
COUNTED = """query result:
    from rows
    where not (money <= 5)
    group by flag
    select flag, k = count_distinct(id)
"""
WORDS = COUNTED.replace("money <= 5", 'text <= "a"')


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    ("source", "tags", "bindings"),
    (
        (
            RATES,
            ("Decimal", "Decimal", "Int"),
            (
                (Decimal("-0.9999"), Decimal("1E+34"), 7),
                (0, 10**34, 7),
                (Decimal("0.10000000"), Decimal("-0." + "0" * 29 + "1"), 7),
                (Decimal("-0.0"), Decimal("0E+99"), 7),
            ),
        ),
        # `place == 1` and the letters of "ab" have shorter MySQL texts than others.
        (FIRST, ("Text", "Int"), (("ab", 2), ("\u0250\u023a", 1))),
        (COUNTED, ("Int",), ((6,), (2**40,), (-(2**63),))),
        # The product can reach the least signed Int for a later binding.
        (
            "query result:\n    from rows\n    select id, product = id * 3\n",
            ("Int",),
            ((0,), (2,), (-(2**62),)),
        ),
        (WORDS, ("Text",), (("b",), ("x" * 300,), (" ",))),
    ),
    ids=("decimal", "shorter_text", "counted", "product", "words"),
)
def test_every_binding_sends_the_same_statement(
    tmp_path, target, source, tags, bindings
):
    """An attempt whose values write another SQL text is refused before it connects."""
    query, inputs = slot_query(tmp_path, target, source)
    loaded = load(execution.export_bundle(query))
    assert query.slots == loaded.slots == tags
    for compiled_query in (query, loaded):
        for values in (None, *bindings):
            run(compiled_query, values=values, **inputs).close()


@pytest.mark.parametrize("policy", ("preserve", "bind-safe"))
@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_medians_and_float_conversions_of_totals_compile_and_load(
    tmp_path, target, policy
):
    query, inputs = slot_query(
        tmp_path,
        target,
        """query result:
    from rows
    let rate = Float(money)
    group by flag
    select:
        flag
        exact = quantile(money, 0.33333)
        above = round(median(money), 2) - 0.5
        middle = median(rate)
        doubled = sum(Float(money) * 2.0)
        counted = count(Float(money) * 2.0)
        some = avg(Float(money) if id > 3 else None)
        spread = stddev(Float(id))
        share = Float(sum(money)) / Float(count())
    having share > 0.25
""",
        policy,
    )
    loaded = load(execution.export_bundle(query))
    assert query.slots == loaded.slots
    for compiled_query in (query, loaded):
        run(compiled_query, **inputs).close()


HELD = "    from rows\n    select id, text, money, held = {held}\n"
STAGES = {
    "table": "table stage:\n" + HELD + "\nquery result:\n    from stage\n",
    "let": "query result:\n    let stage:\n"
    + HELD.replace("    ", "        ")
    + "    from stage\n",
    "limit": "table stage:\n"
    + HELD
    + "    order by id\n    limit 5\n\nquery result:\n    from stage\n",
}


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("stage", STAGES)
@pytest.mark.parametrize(
    ("held", "reads", "values"),
    (
        # The digits of a `Decimal` column are those of its slot, whatever number stands there.
        (
            "1.50",
            "a = money * held, b = held - money, c = round(money * held, 1)",
            (Decimal("1.5"), Decimal("9.99"), Decimal("0.1"), 0, 3),
        ),
        ("0.0", "a = money / held, b = money % held", (Decimal("0.5"), 0)),
        ("2.25", "a = money / held", (0, Decimal("-0.01"))),
        ("3", "a = money * held, b = money / held, c = id * held", (12, 0, -(2**31))),
        # A width guards what LPAD() cannot give, and the cast around CONCAT() and REPLACE()
        # has the widest text.
        ("3", 'a = lpad(text, held, "0")', (0, 300, 2**31 - 1, -5)),
        (
            '"ab"',
            'a = concat(text, held), b = concat(upper(held), "x")',
            ("", "x", "abcdefgh", "x" * 300),
        ),
        ('"a"', 'a = replace(text, "b", held)', ("", "xyz", "a" * 40)),
        ('""', 'a = replace(held, "b", "xyz")', ("b", "xyz")),
        ('"ab" if id > 3 else text', "a = concat(held, text)", (("x" * 300, 3),)),
    ),
)
def test_a_later_stage_reads_any_value_of_a_slot(
    tmp_path, target, stage, held, reads, values
):
    """A table, a relation `let` or a page holds a slot, and no value of it changes the SQL of the
    stage that reads its column."""
    source = STAGES[stage].format(held=held) + f"    select id, {reads}\n"
    query, inputs = slot_query(tmp_path, target, source)
    loaded = load(execution.export_bundle(query))
    assert query.slots
    for compiled_query in (query, loaded):
        for value in (None, *values):
            bound = value if value is None or isinstance(value, tuple) else (value,)
            run(compiled_query, values=bound, **inputs).close()


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_value_that_its_decimal_slot_cannot_hold_is_refused(tmp_path, target):
    query, inputs = slot_query(tmp_path, target, RATES.replace(" and id > 3", ""))
    good = (Decimal("0.0001"), Decimal("1.5"))
    for slot, value, needs in (
        (0, Decimal("0.00015"), "5 decimal places"),
        (0, Decimal("1.0"), "1 digit before the decimal point"),
        (0, 12, "2 digits before the decimal point"),
        (0, Decimal("1E-999999"), "999999 decimal places"),
        (1, Decimal("0." + "1" * 31), "31 decimal places"),
        (1, 10**35, "36 digits before the decimal point"),
        (1, Decimal("1E+999999"), "1000000 digits before the decimal point"),
    ):
        values = tuple(value if i == slot else good[i] for i in range(2))
        with pytest.raises(execution.RequestRejected) as error:
            run(query, values=values, **inputs)
        failure = error.value.failure
        kind = "Decimal(4, 4)" if slot == 0 else "Decimal(65, 30)"
        assert (failure.code, failure.detail) == (
            "PIE-R1004",
            "slot_value_out_of_range",
        )
        explanation = f"slot {slot} holds {kind}; the value needs {needs}"
        assert failure.explanation == explanation
        assert explanation in str(error.value)
        assert str(value) not in str(error.value)
    for value in (
        0.5,
        True,
        "0.5",
        None,
        Decimal("NaN"),
        Decimal("sNaN"),
        Decimal("Infinity"),
    ):
        assert refused(run, query, values=(good[0], value), **inputs) == (
            "PIE-R1006",
            "slot_value_mismatch:1:Decimal",
        )


# No reader reads `place`, and the statement keeps it only where the key of the last ORDER BY can
# leave the range of an Int for a row that the JOIN drops.
UNREAD = """table paired:
    from rows
    let other = rows
    inner join other on other.id == rows.id
    select id = rows.id, text = rows.text

table numbered:
    from paired
    select:
        id
        text
        place = row_number() window(order by id)

query result{header}:
    from numbered
    let key = {key}
    select id, shown = key
    order by key
"""
# PostgreSQL SQL tests such a row before it computes a value that can fail.
FILTERED = """table paired:
    from rows
    select id

query result{header}:
    from rows
    where any(z.id == rows.id for z in paired)
    select id, shown = {key}
    order by shown, id
"""
# The rows of a collected list have the range of a slot that their column reads.
LISTED = """table numbered:
    from rows
    select id, next = id + 1

table listed:
    let found:
        capture rows
        from numbered
        where numbered.id == rows.id
        select next
        order by next
    from rows
    select:
        id
        found = collect found

query result:
    from listed
    let item = unnest(listed.found)
    cross join item
    select id = listed.id, next = item.next
"""
LEAST, MOST = -(2**63), 2**63 - 1


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    ("key", "names", "bindings"),
    (
        ("id + a", "a: Int | None", tuple({"a": n} for n in (0, 1, -7, 10**9, None))),
        ("-(id * a)", "a: Int", tuple({"a": n} for n in (0, 1, -1, 3))),
        ("abs(id - a) - b", "a: Int, b: Int", tuple({"a": n, "b": 0} for n in (0, 5))),
        ("len(concat(text, a)) + 1", "a: Text", tuple({"a": n} for n in ("", "ab"))),
        # None beside any number is None, and no range of an Int.
        (
            "a - b",
            "a: Int | None, b: Int | None",
            (
                {"a": None, "b": LEAST},
                {"a": LEAST, "b": None},
                {"a": None, "b": None},
                {"a": MOST, "b": 1},
            ),
        ),
        (
            "a + b + c",
            "a: Int | None, b: Int, c: Int",
            ({"a": None, "b": MOST, "c": MOST}, {"a": 1, "b": 2, "c": MOST - 3}),
        ),
    ),
    ids=("sum", "sign", "abs", "len", "none", "none_first"),
)
@pytest.mark.parametrize("policy", ("preserve", "bind-safe"))
@pytest.mark.parametrize("form", (UNREAD, FILTERED), ids=("unread", "filtered"))
def test_a_parameter_takes_each_value_whose_result_is_an_int(
    tmp_path, target, key, names, bindings, form, policy
):
    """The statement follows no range of a value: that of each binding is the template's."""
    source = form.format(header=f"({names})", key=key)
    query, inputs = slot_query(tmp_path, target, source, policy)
    loaded = load(execution.export_bundle(query))
    for parameters in bindings:
        for compiled_query in (query, loaded):
            run(compiled_query, parameters=parameters, **inputs).close()


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    ("source", "bindings"),
    (
        (UNREAD.format(header="", key="id + 1"), ((0,), (7,), (10**9,))),
        (UNREAD.format(header="", key="id + 0"), ((1,), (7,))),
        (LISTED, ((0,), (10**6,), (MOST,))),
        # MySQL reads the rows of a DISTINCT another way behind an equality with a text that a
        # column holds, as both of these are.
        (
            """query result:
    from rows
    where text not in ("ab", "ab")
    select distinct text, money
""",
            (("a" * 300, "é"), ("ab ", "b" * 65)),
        ),
    ),
    ids=("range", "no_range", "listed", "distinct"),
)
def test_a_slot_takes_each_value_of_its_type(tmp_path, target, source, bindings):
    if source is LISTED and target == "mysql":
        pytest.skip("MySQL collects no list")
    query, inputs = slot_query(tmp_path, target, source)
    loaded = load(execution.export_bundle(query))
    for values in (None, *bindings):
        for compiled_query in (query, loaded):
            run(compiled_query, values=values, **inputs).close()


HELD = """table stage:
    from rows
    select id, text, held = {held}

query result{header}:
    from stage
    select id, shown = {shown}
"""
VARCHAR, LONG = "y" * 16383, "y" * 20000


@pytest.mark.parametrize(
    ("held", "shown", "taken", "past"),
    (
        ('"ab"', "concat(held, text)", ("", "a" * 16000), VARCHAR),
        ('"ab"', 'replace(held, "b", "xyz")', ("", "b" * 5461), "b" * 5462),
        ('"ab"', 'replace(text, "b", held)', ("", "b" * 60), "b" * 3000),
        ("5", 'concat(lpad(text, held, "0"), text)', (0, 16000), 16383),
        # What the query itself needs is the cast of each binding.
        (f'"{LONG}"', "concat(held, text)", ("", "a", LONG + "yy"), "y" * 16777216),
        ("20000", 'concat(lpad(text, held, "0"), text)', (0, 5, 2**24 - 999), 2**24),
    ),
    ids=("concat", "replaced", "replacement", "width", "long", "long_width"),
)
def test_a_text_slot_takes_what_the_cast_of_its_query_holds(
    tmp_path, held, shown, taken, past
):
    """MySQL writes the width of a `concat` and a `replace`, one for every binding."""
    source = HELD.format(held=held, header="", shown=shown)
    query, inputs = slot_query(tmp_path, "mysql", source)
    loaded = load(execution.export_bundle(query))
    for compiled_query in (query, loaded):
        for value in taken:
            run(compiled_query, values=(value,), **inputs).close()
        assert refused(run, compiled_query, values=(past,), **inputs) == (
            "PIE-R1004",
            "slot_value_out_of_range",
        )


@pytest.mark.parametrize("policy", ("preserve", "bind-safe"))
@pytest.mark.parametrize(
    ("shown", "taken"),
    (
        ("concat({wide}, a)", ("", "a", VARCHAR, LONG)),
        ('replace({wide}, a, "b")', ("", "a", LONG)),
        ('replace({wide}, "a", a)', ("", "a")),
        ('replace(a, "a", {wide})', ("", "a")),
        ('concat(lpad(a, 20000, "0"), text)', ("", LONG)),
        ("lower(concat(coalesce({wide}, a), a))", ("", "a", LONG)),
        ("concat({wide} if id > 1 else a, a)", ("", "a", LONG)),
        ("len(concat({wide}, a))", ("", LONG)),
        ('concat(lpad(text, 16383, "0"), a)', ("", "a", LONG)),
        ('concat(lpad(text, coalesce(n, 20000), "0"), a)', ("", LONG)),
        ('concat(lpad(text, n if id > 1 else 20000, "0"), a)', ("", LONG)),
    ),
    ids=(
        "concat",
        "searched",
        "replacement",
        "replaced",
        "padded",
        "coalesce",
        "conditional",
        "len",
        "one_more",
        "width_by_default",
        "width_by_condition",
    ),
)
def test_a_parameter_binds_beside_a_text_past_a_varchar(tmp_path, shown, taken, policy):
    """The other operands alone need the wider cast, so the template of the query has it."""
    shown = shown.format(wide='lpad(text, 20000, "0")')
    source = f"query result(a: Text | None, n: Int):\n    from rows\n    select id, shown = {shown}\n"
    query, inputs = slot_query(tmp_path, "mysql", source, policy)
    assert query.emission is not None
    sql = json.loads(query.emission)["sql"]
    assert "AS CHAR(16777216)" in sql and "AS CHAR(16383)" not in sql
    loaded = load(execution.export_bundle(query))
    for value in (*taken, None):
        for compiled_query in (query, loaded):
            given = {"a": value, "n": 5}
            run(compiled_query, parameters=given, **inputs).close()


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "where",
    (
        "9007199254740993 <= id <= Float(id)",
        "not (-9007199254740993 <= id + 7 <= Float(id))",
        "Float(id) <= id <= 9007199254740993",
    ),
)
def test_a_slot_of_a_chain_beside_a_float_takes_each_int(tmp_path, target, where):
    """How the statement compares the slot follows its type, and no number of digits."""
    source = f"query result:\n    from rows\n    where {where}\n    select id\n"
    query, inputs = slot_query(tmp_path, target, source)
    loaded = load(execution.export_bundle(query))
    assert query.slots == ("Int",)
    for value in (0, 1, -1, 2**53, 2**53 + 1, MOST):
        for compiled_query in (query, loaded):
            run(compiled_query, values=(value,), **inputs).close()


def temporal_query(directory, target, where, policy):
    """The compiled query over `temporal_project`'s Date and Timestamp fields with
    the filter `where`, and its contract."""
    import _pietto_sql_emission as probe

    files, contract = probe.temporal_project(
        directory,
        target,
        f"    from rows\n    where {where}\n    select:\n        id\n",
        entry="query result:",
        environment=[
            {
                "key": "parameter_protocol",
                "scope": "statement",
                "value": "postgres_extended"
                if target == "postgres"
                else "mysql_prepared",
            }
        ]
        if policy == "bind-safe"
        else (),
    )
    probe.write_case(directory, files)
    text = contract if isinstance(contract, str) else contract.decode()
    (directory / "contract.json").write_text(text, encoding="utf-8")
    query = execution.compile_query(
        directory,
        module="main.pietto",
        kind="query",
        name="result",
        dialect=target,
        emission_contract="contract.json",
        literal_policy=policy,
    )
    return query, json.loads(text)


@pytest.mark.parametrize("policy", ("preserve", "bind-safe"))
@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_list_of_a_date_literal_and_none_compiles_and_loads(tmp_path, target, policy):
    """The NULL takes the type that the literal beside it is read as."""
    for number, where in enumerate(
        (
            'd in ("2024-01-31", None)',
            '"2024-01-31" not in (None, d, None)',
            'ts not in (None, "2024-01-31 00:00:00", ts2)',
        )
    ):
        query, _ = temporal_query(tmp_path / str(number), target, where, policy)
        assert facts(load(execution.export_bundle(query))) == facts(query)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "where",
    (
        'd >= "2024-01-01" and ts < "2024-03-01 00:00:00"',
        # The NULL of the list has the type that the text beside it spells.
        'd in ("2024-01-01", None) or ts not in (None, "2024-03-01 00:00:00")',
        'd <= "2024-01-01" <= None or None <= "2024-03-01 00:00:00" <= ts',
    ),
    ids=("compared", "listed_beside_none", "range_beside_none"),
)
def test_a_date_literal_slot_takes_only_text_that_spells_a_date(
    tmp_path, target, where
):
    """The slot stays `Text` and its SQL casts it, so a bound value is read as
    the literal is, in a live query and in its bundle."""
    query, contract = temporal_query(tmp_path, target, where, "bind-safe")
    loaded = load(execution.export_bundle(query))
    assert query.slots == loaded.slots == ("Text", "Text")
    assert facts(loaded) == facts(query)
    inputs = attempt_inputs(target, contract)
    for compiled_query in (query, loaded):
        values = ("2024-02-29", "2024-02-29 23:59:59.999999")
        handle = run(compiled_query, values=values, **inputs)
        assert handle.outcome.end == "NOT_STARTED"
        handle.close()
        for wrong in ("2023-02-29", "2024-2-9", "0999-12-31", "today"):
            assert refused(
                run, compiled_query, values=(wrong, values[1]), **inputs
            ) == ("PIE-R1004", "slot_value_out_of_range")


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "where", ('u == "{}"', 'None <= "{}" <= u', 'u <= "{}" <= None')
)
def test_a_uuid_literal_slot_takes_only_text_that_spells_a_uuid(
    tmp_path, target, where
):
    """As the slot beside a Date does: a live query and its bundle read the bound text."""
    key = "0b7a4f0e-8c7e-4c1a-9f0e-2f1f5f8f7c11"
    query, contract = temporal_query(tmp_path, target, where.format(key), "bind-safe")
    loaded = load(execution.export_bundle(query))
    assert query.slots == loaded.slots == ("Text",)
    assert facts(loaded) == facts(query)
    inputs = attempt_inputs(target, contract)
    for compiled_query in (query, loaded):
        handle = run(compiled_query, values=(key.upper(),), **inputs)
        assert handle.outcome.end == "NOT_STARTED"
        handle.close()
        for wrong in ("today", "", key.replace("-", ""), "{" + key + "}", key[:-1]):
            assert refused(run, compiled_query, values=(wrong,), **inputs) == (
                "PIE-R1004",
                "slot_value_out_of_range",
            )


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_an_enum_literal_slot_takes_only_a_declared_label(tmp_path, target):
    """Each comparison reads the bound label in the enum of its own operands."""
    labels = (*enums.LABELS, "OK")
    contract = enums.contract(target, labels)
    project = enums.write(
        tmp_path,
        target,
        """query result:
    from people
    select:
        earlier = mood < "ok"
        alike = "ok" == was
        within = None <= "ok" <= mood
        listed = was in ("ok", "sad")
        absent = "ok" not in (None, mood)
        word = "ok"
""",
        labels=labels,
        document=contract,
    )
    query = execution.compile_query(
        project,
        module="main.pietto",
        kind="query",
        name="result",
        dialect=target,
        emission_contract="contract.json",
        literal_policy="bind-safe",
    )
    loaded = load(execution.export_bundle(query))
    inputs = attempt_inputs(target, contract)
    # Only the last slot is plain Text. The enum distinguishes ok and OK.
    valid = ("OK", "happy", "sad", "OK", "ok", "happy", "outside")
    assert query.slots == loaded.slots == ("Text",) * len(valid)
    for held in (query, loaded):
        for values in (None, valid):
            run(held, values=values, **inputs).close()
        for slot, wrong in enumerate(("Ok", "outside", "ok ", "", "Sad", "outside")):
            changed = (*valid[:slot], wrong, *valid[slot + 1 :])
            assert refused(run, held, changed, **inputs) == (
                "PIE-R1004",
                "slot_value_out_of_range",
            ), slot
        assert refused(run, held, (9, *valid[1:]), **inputs) == (
            "PIE-R1006",
            "slot_value_mismatch:0:Text",
        )


def test_change_cannot_be_compiled_as_an_executable_query(tmp_path):
    project = api.write_example(tmp_path)
    main = project / "main.pietto"
    before = compiled(project)
    with main.open("a", encoding="utf-8") as stream:
        stream.write("\nchange retire:\n    drop table obsolete\n")
    after = compiled(project)
    assert facts(after) == facts(before)
    assert before.emission is not None and after.emission is not None
    assert json.loads(after.emission)["sql"] == json.loads(before.emission)["sql"]
    assert refused(compiled, project, kind="change") == (
        "PIE-R1002",
        "compile_argument_mismatch",
    )
    with pytest.raises(execution.CompileRejected):
        execution.compile_query(
            project,
            module="main.pietto",
            kind="query",
            name="retire",
            dialect="postgres",
            emission_contract="contract.json",
        )


@pytest.fixture(scope="module")
def example(tmp_path_factory):
    return api.write_example(tmp_path_factory.mktemp("execution-queries"))


@pytest.fixture(scope="module")
def live(example):
    return compiled(example)


@pytest.fixture(scope="module")
def bundle(live):
    return execution.export_bundle(live)


def test_compiling_the_same_project_gives_the_same_bundle_anywhere(
    example, bundle, tmp_path
):
    again = execution.export_bundle(compiled(example))
    moved = tmp_path / "elsewhere" / "copied-project"
    shutil.copytree(example, moved)
    there = execution.export_bundle(compiled(moved))
    assert again == bundle == there and again is not bundle


def imported_example(directory):
    """The documented project with its shape in a module of its own, and a module
    that no import reaches."""
    project = api.write_example(directory)
    main = project / "main.pietto"
    shape, rest = main.read_text(encoding="utf-8").split("\nsource items", 1)
    main.write_text(
        'from "types.pietto" import shape Item\n\nsource items' + rest,
        encoding="utf-8",
    )
    (project / "types.pietto").write_text(
        "export shape Item\n\n" + shape, encoding="utf-8"
    )
    (project / "apart.pietto").write_text(
        "shape Unread:\n    id: Int\n", encoding="utf-8"
    )
    return project


def test_a_bundle_holds_the_modules_that_its_query_imports_and_no_other(tmp_path):
    project = imported_example(tmp_path)
    main = project / "main.pietto"
    main.write_text(
        "# written for a reader\n" + main.read_text(encoding="utf-8"), encoding="utf-8"
    )
    query = compiled(project)
    exported = execution.export_bundle(query)

    document = json.loads(exported.payload)
    assert sorted(document) == [
        "compatibility",
        "contract",
        "dialect",
        "format",
        "literal_policy",
        "modules",
        "query",
    ]
    assert [module["path"] for module in document["modules"]] == [
        "main.pietto",
        "types.pietto",
    ]
    assert document["query"] == {
        "kind": "table",
        "module": "main.pietto",
        "name": "active_items",
    }
    text = exported.payload.decode()
    assert "label: Text" in text
    assert "Unread" not in text and "written for a reader" not in text
    assert facts(load(exported)) == facts(query)


def test_what_a_bundle_does_not_hold_leaves_its_records(tmp_path):
    """Comments, formatting, the contract's layout and a module that no import
    reaches change neither the bytes nor the records. Text that the bundle holds
    does, also where the query does not read it."""
    project = imported_example(tmp_path)
    before = execution.export_bundle(compiled(project))
    main, types = project / "main.pietto", project / "types.pietto"
    source = main.read_text(encoding="utf-8")

    main.write_text(
        "# one\n\n" + source.replace("id > 1", "id  >  1  # two"), encoding="utf-8"
    )
    types.write_text("# three\n" + types.read_text(encoding="utf-8"), encoding="utf-8")
    contract = project / "contract.json"
    contract.write_text(
        json.dumps(json.loads(contract.read_text(encoding="utf-8")), indent=7),
        encoding="utf-8",
    )
    (project / "apart.pietto").write_text(
        "shape Unread:\n    id: Text\n", encoding="utf-8"
    )
    (project / "also.pietto").write_text(
        "shape Later:\n    id: Int\n", encoding="utf-8"
    )
    assert execution.export_bundle(compiled(project)) == before

    main.write_text(source + "\nshape Beside:\n    id: Int\n", encoding="utf-8")
    query = compiled(project)
    after = execution.export_bundle(query)
    assert after.payload != before.payload
    assert after.pin != before.pin and after.producer != before.producer
    assert facts(load(after)) == facts(query) == facts(load(before))


def test_a_load_takes_only_what_an_export_writes(tmp_path):
    """One query has one bundle. Bytes that say the same in another way are not a
    bundle, also under the records that they give: a module's text in another
    layout, a module that no import reaches, a source that the query does not read."""
    project = imported_example(tmp_path)
    with (project / "main.pietto").open("a", encoding="utf-8") as main:
        main.write('\nsource others: Item = postgres.table("fixture.others")\n')
    path = project / "contract.json"
    contract = json.loads(path.read_text(encoding="utf-8"))
    others = json.loads(json.dumps(contract["sources"][0]))
    others["selector"]["name"] = others["relation"]["name"] = "others"
    contract["sources"].append(others)
    path.write_text(json.dumps(contract), encoding="utf-8")
    exported = execution.export_bundle(compiled(project))
    document = json.loads(exported.payload)
    assert [s["selector"]["name"] for s in document["contract"]["sources"]] == ["items"]

    def own(change):
        """load_bundle of the changed document under its own records."""
        changed = json.loads(exported.payload)
        change(changed)
        payload = json.dumps(
            changed, ensure_ascii=False, separators=(",", ":"), sort_keys=True
        ).encode()
        return own_records(exported, payload)

    def text(edit):
        def change(document):
            main = document["modules"][0]
            assert edit(main["source"]) != main["source"]
            main["source"] = edit(main["source"])

        return change

    unread = {"path": "apart.pietto", "source": "shape Unread:\n    id: Int\n"}
    for change in (
        text(lambda source: "# a comment\n" + source),
        text(lambda source: "\n" + source),
        text(lambda source: source.replace("\n", "\r\n")),
        text(lambda source: "\ufeff" + source),
        text(lambda source: source.replace("    ", "  ")),
        text(lambda source: source.rstrip("\n")),
        lambda document: document["modules"].insert(0, unread),
        lambda document: document["contract"]["sources"].append(others),
    ):
        assert refused(own, change) == ("PIE-R1008", "bundle_format_mismatch")
    # The text of another query is a bundle: the one that its producer names.
    assert own(text(lambda source: source.replace("id > 1", "id > 7"))).slots == (
        "Int",
    )
    assert facts(own(lambda document: None)) == facts(load(exported))


def constants_example(directory):
    """The documented project, whose `where` reads constants of two modules."""
    project = variant(directory, "id > least and id < most and id != 7", kind="query")
    main = project / "main.pietto"
    main.write_text(
        'from "limits.pietto" import constant least\n'
        + main.read_text(encoding="utf-8")
        + '\nsince: Date = "2024-01-31"\nmost: Int = 90\n',
        encoding="utf-8",
    )
    (project / "limits.pietto").write_text(
        "export constant least\n\nleast: Int = 1\nunread: Float = 1.5\n",
        encoding="utf-8",
    )
    (project / "apart.pietto").write_text("elsewhere: Int = 1\n", encoding="utf-8")
    return project


def test_a_bundle_names_the_constants_that_were_set(tmp_path):
    project = constants_example(tmp_path)

    def build(**constants):
        return execution.compile_query(
            project,
            module="main.pietto",
            kind="query",
            name="active_items",
            dialect="postgres",
            emission_contract="contract.json",
            constants=constants,
        )

    plain = execution.export_bundle(build())
    assert b'"constants"' not in plain.payload
    query = build(most="1_000", least="-5", since="2024-02-29", elsewhere="2")
    exported = execution.export_bundle(query)
    main, limits = json.loads(exported.payload)["modules"]
    if main["path"] != "main.pietto":
        main, limits = limits, main
    # The text of each value in its one spelling, and no module that the query does not import.
    assert main.pop("constants") == [
        {"name": "most", "value": "1000"},
        {"name": "since", "value": "2024-02-29"},
    ]
    assert limits.pop("constants") == [{"name": "least", "value": "-5"}]
    assert sorted(json.loads(plain.payload)["modules"], key=str) == sorted(
        [main, limits], key=str
    )
    assert exported.producer != plain.producer and exported.pin != plain.pin

    assert facts(load(exported)) == facts(query)
    assert query.emission != build().emission
    with pytest.raises(execution.CompileRejected, match="no top-level constant nope"):
        build(nope="1")


def test_a_project_session_tracks_the_live_inputs_of_a_bundle(tmp_path):
    root = constants_example(tmp_path)
    session = ProjectSession(root)
    limits = root / "limits.pietto"
    original = limits.read_bytes()

    def build(project):
        return execution.export_bundle(compiled(project, kind="query"))

    first = build(session)
    assert first == build(session) == build(root)
    limits.write_bytes(original.replace(b"Int = 1", b"Int = 9"))
    updated = build(session)
    assert updated == build(root)
    assert updated.producer != first.producer and updated.pin != first.pin
    assert execution.export_bundle(load(first)) == first

    limits.unlink()
    with pytest.raises(execution.CompileRejected) as cached:
        build(session)
    with pytest.raises(execution.CompileRejected) as fresh:
        build(root)
    assert cached.value.emission == fresh.value.emission
    limits.write_bytes(original)
    assert build(session) == first


def test_a_load_refuses_constants_that_an_export_does_not_write(tmp_path):
    project = constants_example(tmp_path)
    exported = execution.export_bundle(
        execution.compile_query(
            project,
            module="main.pietto",
            kind="query",
            name="active_items",
            dialect="postgres",
            emission_contract="contract.json",
            constants={"most": "1000"},
        )
    )
    written = b'"constants":[{"name":"most","value":"1000"}]'
    assert exported.payload.count(written) == 1
    for other, detail in (
        (b"[]", "bundle_format_mismatch"),
        (b'[{"name":"most","value":"1_000"}]', "bundle_format_mismatch"),
        (
            b'[{"name":"most","value":"1"},{"name":"most","value":"2"}]',
            "bundle_format_mismatch",
        ),
        (b'{"most":"1000"}', "bundle_format_mismatch"),
        (b'[{"name":"most","value":"ten"}]', "bundle_inputs_failed"),
        (b'[{"name":"nope","value":"1000"}]', "bundle_inputs_failed"),
        # `least` is imported here and belongs to limits.pietto.
        (b'[{"name":"least","value":"1000"}]', "bundle_inputs_failed"),
    ):
        payload = exported.payload.replace(written, b'"constants":' + other)
        assert refused(own_records, exported, payload) == ("PIE-R1008", detail), other
    # Another value is another query, which its own producer record names.
    changed = exported.payload.replace(b'"value":"1000"', b'"value":"1001"')
    assert refused(load, exported, changed)[0] == "PIE-R1007"
    assert facts(own_records(exported, changed)) == facts(load(exported))


@pytest.mark.parametrize(
    "dialect,shape",
    (("postgres", "list"), ("mysql", "float_arithmetic"), ("mysql", "join_nullsafe")),
)
def test_an_export_over_the_document_limit_is_not_called_a_defect(
    tmp_path, dialect, shape
):
    """The emission document holds source positions, so its size follows the
    layout: a query can fit artifact_bytes as written and not as a bundle writes it.
    The older MySQL form of the Float sum and of the JOIN is refused, but the limit
    is what the author must hear of."""
    kind, name, least = "table", "active_items", 10000
    if shape == "list":
        numbers = ",\n        ".join(str(100000 + n) for n in range(40))
        project = variant(tmp_path, f"id in (\n        {numbers}\n    )")
        least = 100000
    elif shape == "float_arithmetic":
        case = emission_cases.fixture("mysql", "V_row_blocked", "float_arithmetic")
        source = case["source"].replace("table result:", "table active_items:")
        folded = "(\n        ratio\n        + ratio\n    )"
        project = tmp_path / "mysql"
        emission_cases.write_case(project, source.replace("ratio + ratio", folded))
        (project / "contract.json").write_text(case["contract"], encoding="utf-8")
    else:
        case = emission_cases.fixture("mysql", "V_join_nullsafe", "inner_nulls")
        project = api.write_example(tmp_path)
        kind, name = "query", "result"
        (project / "main.pietto").write_text(case["source"], encoding="utf-8")
        (project / "contract.json").write_text(case["contract"], encoding="utf-8")
    path = project / "contract.json"
    contract = json.loads(path.read_text(encoding="utf-8"))
    environment = contract["environment"]

    def limited(size, key="artifact_bytes"):
        limit = {key: size}
        premise = {"key": "resource_limits", "scope": "statement", "value": limit}
        contract["environment"] = [*environment, premise]
        path.write_text(json.dumps(contract), encoding="utf-8")
        return execution.compile_query(
            project,
            module="main.pietto",
            kind=kind,
            name=name,
            dialect=dialect,
            emission_contract="contract.json",
            literal_policy="preserve",
        )

    # The document names the limit, so another of as many digits leaves its size.
    most = 10 * least - 1
    emission = limited(most).emission
    assert emission is not None and least <= len(emission) <= most
    assert refused(execution.export_bundle, limited(len(emission))) == (
        "PIE-R1004",
        "bundle_inputs_unrepresentable",
    )
    with pytest.raises(execution.CompileRejected, match="PIE-B1007"):
        limited(len(emission) - 1)
    with pytest.raises(execution.CompileRejected, match="PIE-B1007"):
        limited(20, "sql_bytes")
    fits = limited(most)
    assert facts(load(execution.export_bundle(fits))) == facts(fits)


def test_a_module_with_a_check_block_travels(tmp_path):
    project = variant(
        tmp_path,
        "id > 1",
        '\ncheck labels_are_written:\n    from items\n    ensure label != ""\n',
    )
    query = compiled(project)
    exported = execution.export_bundle(query)
    assert "check labels_are_written" in exported.payload.decode()
    loaded = load(exported)
    assert facts(loaded) == facts(query)
    assert execution.export_bundle(loaded) == exported


def test_compile_query_blocks_a_condition_nested_past_the_recursion_limit(tmp_path):
    """The command's PIE-S2006 failure document, as for every refused project
    input; it used to be the unclassified PIE-R1999."""
    project = variant(tmp_path, " and ".join(["id > 1"] * 3000))
    with pytest.raises(execution.CompileRejected) as error:
        compiled(project)
    document = json.loads(error.value.emission)
    assert error.value.status == document["status"] == "BLOCKED"
    assert document["diagnostics"] == [
        {
            "code": "PIE-S2006",
            "severity": "error",
            "message": "Semantic analysis recursion limit exceeded while "
            "processing source.",
            "location": {
                "path": "main.pietto",
                "line": 1,
                "column": 1,
                "end_line": 12,
                "end_column": 14,
            },
            "suggestion": None,
        }
    ]
    assert str(error.value) == (
        "pietto.sql-emission.v1 BLOCKED\nmain.pietto:1:1 PIE-S2006 error: "
        "Semantic analysis recursion limit exceeded while processing source."
    )


LET_TAGS = """
source tags: Item = postgres.table("fixture.tags")

table tagged_items:
    let tagged:
        from tags
        where id > 2
        select:
            tag_id = id
    from items
    let t = tagged
    inner join t on items.id == t.tag_id
    select:
        id = items.id
        label = items.label
"""


def let_example(directory, text=LET_TAGS):
    """The documented project plus a table whose let alone reads `tags`."""
    project = api.write_example(directory)
    main = project / "main.pietto"
    main.write_text(main.read_text(encoding="utf-8") + text, encoding="utf-8")
    contract = json.loads((project / "contract.json").read_text(encoding="utf-8"))
    tags = json.loads(json.dumps(contract["sources"][0]))
    tags["selector"]["name"] = "tags"
    tags["relation"]["name"] = "tags"
    contract["sources"].append(tags)
    (project / "contract.json").write_text(json.dumps(contract), encoding="utf-8")
    return project


VALUES_SEED = """
query seeded:
    values(id: Int, label: Text | None):
        1, "a"
        2, None
"""


def values_example(directory, seed=VALUES_SEED):
    """The documented project plus a pure VALUES query and a source-free contract."""
    project = api.write_example(directory)
    main = project / "main.pietto"
    main.write_text(main.read_text(encoding="utf-8") + seed, encoding="utf-8")
    contract = json.loads((project / "contract.json").read_text(encoding="utf-8"))
    contract["sources"] = []
    (project / "contract.json").write_text(json.dumps(contract), encoding="utf-8")
    return project


# The header alone: every column's domain is its whole carrier.


# No FROM, JOIN, set or let reads `tags`: only scalar reads in WHERE and SELECT.


MEMBERSHIP_TAGS = """
source tags: Item = postgres.table("fixture.tags")

table tag_ids:
    from tags
    select:
        id

table flagged_items:
    let tagged:
        from tags
        where id > 2
        select:
            tag_id = id
    from items
    where id not in tagged
    select:
        id = items.id
        label = items.label
        flag = 3 in tag_ids
"""


def _members(project, policy="preserve"):
    return execution.compile_query(
        project,
        module="main.pietto",
        kind="table",
        name="flagged_items",
        dialect="postgres",
        emission_contract="contract.json",
        literal_policy=policy,
    )


def test_compile_query_refuses_a_two_column_membership_read(tmp_path):
    text = MEMBERSHIP_TAGS.replace(
        "        id\n\ntable flagged_items:",
        "        id\n        label\n\ntable flagged_items:",
    )
    assert text != MEMBERSHIP_TAGS
    with pytest.raises(execution.CompileRejected) as error:
        _members(let_example(tmp_path, text))
    document = json.loads(error.value.emission)
    assert error.value.status == document["status"] == "BLOCKED"
    # The width of a module table is known before completion: the semantic
    # check refuses the read at the test.
    assert [
        (d["code"], d["message"], d["location"]["line"], d["location"]["column"])
        for d in document["diagnostics"]
    ] == [
        (
            "PIE-S2105",
            "Invalid operands for operator in: expected a relation with one "
            "output column",
            33,
            16,
        )
    ]


# The read kinds of the stacked slices together: (body, block use operators
# with their column, in record order).


# Phase70 S10: a let with capture lines reads the current row of its reader's
# FROM input; it is compiled inline at the existence read that renders it.


# Phase70 S14 x S12: a JOIN reader's ordered `scalar` and `in` reads.


# An entry query with header parameters may read a table whose let has capture
# lines (the parameters themselves stay unavailable beside lets): its inline
# literal binds first, then the one parameter PostgreSQL reads twice as $2.


# Lets are reused and read forward (Phase70 S05): the capturing let reads a let
# written after it, which reads a third let the body also reads.


# Phase70 S12: a JOIN reads a let with capture lines LATERAL; the let compiles
# inline at that JOIN's right input, correlated to the JOIN's own left input.


# An entry query with header parameters may read a table that joins a let with
# capture lines LATERAL and reads another by exists: the lateral let's literal
# binds first, then the exists let's, then the one parameter read twice as $3.


# Lets are reused and read forward (Phase70 S05): the LATERAL right input reads
# a let written after it, which reads a third let the body also reads.


# Phase70 S14: a NOT IN read in WHERE and a scalar read in SELECT of two lets
# with capture lines; each let compiles inline at its own read, and each
# capture_use record names that read's expression block use.


# Phase70 S11 x S10/S12/S14: an entry query's lets with capture lines read its
# header, one joined LEFT LATERAL with its ORDER BY and LIMIT, one read by a
# correlated scalar; the bundle carries the unbound template.


# Phase70 S11 x S10/S14: a header read inside a let with capture lines may
# carry a binding obligation; the let renders inside its read, and the bound
# statement images the obligation there like anywhere else.


SERIES_SEED = """
query seeded:
    from generate_series(10, 1, -3) as n
    select:
        n
"""


def series_example(directory):
    """The documented project plus a query whose only input is a series."""
    project = api.write_example(directory)
    main = project / "main.pietto"
    main.write_text(main.read_text(encoding="utf-8") + SERIES_SEED, encoding="utf-8")
    contract = json.loads((project / "contract.json").read_text(encoding="utf-8"))
    contract["sources"] = []
    (project / "contract.json").write_text(json.dumps(contract), encoding="utf-8")
    return project


def compiled_series(directory):
    return execution.compile_query(
        series_example(directory),
        module="main.pietto",
        kind="query",
        name="seeded",
        dialect="postgres",
        emission_contract="contract.json",
    )


def test_composed_relationship_keeps_sources_and_round_trips_its_bundle(tmp_path):
    body = """relationship same(x: Item, y: Item): x.id == y.id
relationship pair(a: Item, b: Item): same(b, a) and a.id > 1
table active_items:
    from items
    let other = items
    inner join other on pair(items, other)
    select id = items.id, label = other.label
"""
    flat, _ = project_with(
        tmp_path / "flat", body.replace("same(b, a)", "b.id == a.id")
    )
    nested, text = project_with(tmp_path / "nested", body)
    reference = compiled(flat)
    query = compiled(nested)
    assert reference.emission is not None and query.emission is not None
    expected = json.loads(reference.emission)
    actual = json.loads(query.emission)
    assert actual["sql"] == expected["sql"]
    # Both the inner field read and the call that bound it are authored
    # locations, even when the caller reverses the roles.
    lines = text.splitlines()
    sources = {
        lines[location["line"] - 1][location["column"] - 1 : location["end_column"] - 1]
        for part in actual["ranges"]
        for origin in part["origins"]
        for source in origin["sources"]
        if source["kind"] == "relationship_predicate_body"
        for location in [source["location"]]
    }
    assert {"x.id", "y.id", "same(b, a)"} <= sources
    bundle = execution.export_bundle(query)
    assert execution.export_bundle(load(bundle)) == bundle
