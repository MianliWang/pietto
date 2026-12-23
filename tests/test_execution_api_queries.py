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
from typing import Any

import pytest

import _pietto_execution_api as api
import _pietto_sql_emission as emission_cases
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
def test_a_date_literal_slot_takes_only_text_that_spells_a_date(tmp_path, target):
    """The slot stays `Text` and its SQL casts it, so a bound value is read as
    the literal is, in a live query and in its bundle."""
    where = 'd >= "2024-01-01" and ts < "2024-03-01 00:00:00"'
    query, contract = temporal_query(tmp_path, target, where, "bind-safe")
    loaded = load(execution.export_bundle(query))
    assert query.slots == loaded.slots == ("Text", "Text")
    assert facts(loaded) == facts(query)
    schema = contract["sources"][0]["relation"]["namespace"]
    inputs: dict[str, Any] = (
        dict(premise=execution.PostgresDeploymentPremise((schema, "pg_catalog")))
        if target == "postgres"
        else dict(
            route="mysql_rows",
            access=execution.MySQLAccess(
                "mysql.example.test", 3306, "app", "reader", PASSWORD, "/ca", "r"
            ),
            premise=execution.MySQLDeploymentPremise((schema,)),
        )
    )
    for compiled_query in (query, loaded):
        values = ("2024-02-29", "2024-02-29 23:59:59.999999")
        handle = run(compiled_query, values=values, **inputs)
        assert handle.outcome.end == "NOT_STARTED"
        handle.close()
        for wrong in ("2023-02-29", "2024-2-9", "0999-12-31", "today"):
            assert refused(
                run, compiled_query, values=(wrong, values[1]), **inputs
            ) == ("PIE-R1004", "slot_value_out_of_range")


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


# Owner decision 2026-10-15 (D70.05): both lets end in ORDER BY and LIMIT. On
# PostgreSQL each read wraps its let's inline chain, result body included, in
# its own derived table; MySQL refuses the read before any SQL or connection.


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
