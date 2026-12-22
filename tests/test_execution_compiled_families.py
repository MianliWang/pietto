"""Complete original named families are the source-side differential reference."""

import json

import pytest

import _pietto_sql_paired as paired_forms


def _kind(form):
    """The kind, query or table, of form ``form``'s selected definition."""
    return paired_forms.FORMS[form][1].split(" ", 1)[0]


def _paired_compile(directory, *, name="q16", policy="preserve", kind="query"):
    from pietto.compiler import compile_sql

    return compile_sql(
        str(directory),
        module="main.pietto",
        kind=kind,
        name=name,
        dialect="mysql",
        emission_contract="contract.json",
        literal_policy=policy,
    )


# S08's own keywords, which stay names in S16's and S10's forms.
_S08_WORDS = (
    "count min max partition preceding current row let group qualify inner join"
    " on Timestamp Date UUID"
).split()


@pytest.mark.parametrize(
    "form,key,word",
    (
        *((1, "previous", word) for word in ("sum", "all", "any", "unique")),
        *((1, key, word) for key in ("previous", "text") for word in _S08_WORDS),
        *((3, "n", word) for word in ("lag", "lead", "order", "count", "partition")),
        (3, "value", "lag"),
        *((6, "w", word) for word in ("sum", "all", "any", "count_distinct", "left")),
        *((17, "d", word) for word in ("sum", "any", "lag", "partition")),
        (17, "r", "order"),
        (25, "value", "lead"),
        *((1, "previous", word) for word in ("count_distinct", "join", "let")),
        *((3, "n", word) for word in ("left", "inner")),
        (3, "value", "on"),
        *((1, "previous", word) for word in ("count", "lower", "len", "where")),
        (17, "d", "trim"),
        *((28, "b", word) for word in ("lag", "any", "order", "partition")),
        (30, "n", "sum"),
        (30, "lhs", "lead"),
        (6, "w", "lower"),
        *((36, "added", word) for word in ("lag", "count_distinct", "where")),
        (32, "factor", "group"),
        (44, "ratio", "lower"),
    ),
)
def test_mysql_forms_take_another_slice_keywords_as_names(tmp_path, form, key, word):
    """One slice's keywords stay names in another's forms: a label or field so
    named still pairs."""
    names = dict(paired_forms.NAMES, **{key: word})
    directory = paired_forms.project(tmp_path / "p", form, names=names)
    result = _paired_compile(directory, kind=_kind(form))
    assert result.status == "VERIFIED", result.document


def _swap(text, old, new):
    assert text.count(old) >= 1
    return text.replace(old, new)


_S17_ITEMS = ("        plus = cash + k\n", "        minus = cash - k\n")


@pytest.mark.parametrize(
    "form,edit,other",
    (
        (17, lambda t: _swap(t, "left join", "inner join"), 19),
        (20, lambda t: _swap(t, "inner join", "left join"), 18),
        (24, lambda t: t[: t.index("        dist2 =")], 21),
        (42, lambda t: _swap(t, "= +cash", "= -cash"), 41),
        (38, lambda t: _swap(t, "cash * k", "k * cash"), 39),
        (36, lambda t: _swap(t, "".join(_S17_ITEMS), "        q16 = cash * k\n"), 38),
    ),
)
def test_mysql_variant_that_is_another_form_emits_it(tmp_path, form, edit, other):
    """A JOIN kind, a SELECT list, an operator or an operand order that makes
    one S11 or S17 form another emits as that form does."""
    directory = paired_forms.project(tmp_path / "p", form)
    main = directory / "main.pietto"
    main.write_text(
        edit(main.read_text(encoding="utf-8")), encoding="utf-8", newline="\n"
    )
    result = _paired_compile(directory, kind=_kind(form))
    assert result.status == "VERIFIED", result.document
    expected = _paired_compile(
        paired_forms.project(tmp_path / "other", other), kind=_kind(other)
    )
    assert json.loads(result.document)["sql"] == json.loads(expected.document)["sql"]


@pytest.mark.parametrize("form", range(len(paired_forms.FORMS)))
def test_mysql_expressions_ignore_unrelated_source_text(tmp_path, form):
    """Changing comments and unrelated definitions leaves the selected SQL intact."""
    directory = paired_forms.project(tmp_path / "p", form)
    policy = "bind-safe" if form in paired_forms.BIND_SAFE else "preserve"
    base = _paired_compile(directory, kind=_kind(form), policy=policy)
    assert base.status == "VERIFIED", base.document
    main = directory / "main.pietto"
    source = main.read_text(encoding="utf-8")
    main.write_text(
        "# review\n" + source + "\nshape Unused:\n    value: Int\n", encoding="utf-8"
    )
    (directory / "extra.pietto").write_text(
        "shape More:\n    ok: Bool\n", encoding="utf-8"
    )
    changed = _paired_compile(directory, kind=_kind(form), policy=policy)
    assert changed.status == "VERIFIED", changed.document
    assert json.loads(changed.document)["sql"] == json.loads(base.document)["sql"]
    _assert_replays(directory, _kind(form), "q16", policy)


@pytest.mark.parametrize("policy", ("preserve", "bind-safe"))
def test_mysql_round_replays_signed_literal_operands(tmp_path, policy):
    import _pietto_sql_emission as probe

    source, contract = probe.mysql_rounding(
        "bind_safe_literals" if policy == "bind-safe" else "preserve_literals"
    )
    probe.write_case(tmp_path, source)
    (tmp_path / "contract.json").write_bytes(probe.encoded(contract))
    _assert_replays(tmp_path, "query", "result", policy)


@pytest.mark.parametrize(
    "variant",
    ["full_bound", "frame_bound", "computed_bound", "wide_limits", "spread_grouped"],
)
@pytest.mark.parametrize("policy", ["preserve", "bind-safe"])
def test_mysql_join_frame_and_statistics_replay(tmp_path, variant, policy):
    import _pietto_sql_emission as probe

    source, contract = probe.mysql_analytics(variant)
    probe.write_case(tmp_path, source)
    (tmp_path / "contract.json").write_bytes(probe.encoded(contract))
    _assert_replays(tmp_path, "query", "result", policy)


def test_mysql_statistics_recheck_the_input_type_on_bundle_load(tmp_path):
    import _pietto_sql_emission as probe

    # Both aggregates would expose a nullable Float. Only AVG accepts this
    # integer input, even with an otherwise consistent description and pin.
    source = (
        probe.AGGREGATE_HEADER.format(target="mysql")
        + """query result:
    from agg
    group by key
    select key, d = avg(value)
"""
    )
    contract = probe.aggregate_fixture("mysql", "X_aggregate_grouped", "hidden")
    probe.write_case(tmp_path, source)
    (tmp_path / "contract.json").write_text(contract["contract"], encoding="utf-8")
    _, bundle = _assert_replays(tmp_path, "query", "result", "preserve")
    _reject_change(bundle, b'"avg"', b'"stddev"', "COMPILED_AGGREGATE_ARGUMENT")


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("policy", ("preserve", "bind-safe"))
@pytest.mark.parametrize(
    "projection,key,change",
    [
        ("id", "-id", (b'"negate"', b'"abs"')),
        ("id", "id + 1", (b'"+",1]', b'"+",-1]')),
        ("id", "id * 0", (b'"*",0]', b'"/",0]')),
        ("fee = id", "fee", None),
        ("fee = id + 1", "fee", None),
    ],
)
def test_integer_order_survives_bundle_replay(
    tmp_path, target, policy, projection, key, change
):
    import _pietto_sql_emission as probe

    body = (
        f"query result:\n    from rows\n    select {projection}\n    order by {key}\n"
    )
    item = probe.parameterized_fixture(target, body)
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    query, bundle = _assert_replays(tmp_path, "query", "result", policy, target)
    slots = ("Int",) if projection == "fee = id + 1" and policy == "bind-safe" else ()
    assert query.slots == slots
    assert query.emission is not None
    assert len(json.loads(query.emission)["fixed_values"]) == len(slots)
    if change:
        # Dropping the operation would turn the key back into a bare read.
        # The loader must also reject an invalid operation under a matching pin.
        old, new = change
        _reject_change(bundle, old, new, "COMPILED_RESULT_ORDER")
    elif projection == "fee = id + 1":
        # A selected calculation is a valid alias, never a direct field
        # on which a second arithmetic order key can be replayed.
        _reject_change(
            bundle, b',"asc"]]', b',"asc","negate"]]', "COMPILED_RESULT_ORDER"
        )
    if target == "mysql" or change:
        source = json.loads(item["contract"])["sources"][0]
        _assert_order_unqualified(tmp_path, query, bundle, source)


def test_integer_order_replay_checks_upstream_distinct(tmp_path):
    import _pietto_sql_emission as probe

    body = """table deduped:
    from rows
    select distinct id
query result:
    from deduped
    select id
    order by id
"""
    item = probe.parameterized_fixture("postgres", body)
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    _, bundle = _assert_replays(tmp_path, "query", "result", "preserve", "postgres")
    _reject_change(bundle, b',"asc"]]', b',"asc","negate"]]', "COMPILED_RESULT_ORDER")


def test_postgres_rechecks_an_excluded_frame_on_bundle_load(tmp_path):
    """The compiler refuses first_value over a frame with EXCLUDE TIES that PostgreSQL
    misreads, so a bundle that holds one otherwise consistently does not load."""
    import _pietto_sql_emission as probe

    body = """query result:
    from rows
    select:
        id
        w = first_value(id) window(order by id rows between 1 following and 2 following exclude group)
"""
    item = probe.parameterized_fixture("postgres", body)
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    _, bundle = _assert_replays(tmp_path, "query", "result", "preserve", "postgres")
    _reject_change(bundle, b'"group"', b'"ties"', "COMPILED_WINDOW_FRAME_POLICY")


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_repeated_order_expression_shares_the_selected_slot(tmp_path, target):
    """A replacement such as -3 must affect both the output and its order."""
    import _pietto_sql_emission as probe

    body = """query result:
    from rows
    select id, fee = id * 0
    order by id * 0, id desc
"""
    item = probe.parameterized_fixture(target, body, "bind_safe_literals")
    _, emitted = probe.compile_case(
        tmp_path, item["source"], item["contract"], item["policy"]
    )
    query, _ = _assert_replays(tmp_path, "query", "result", "bind-safe", target)
    assert query.emission == emitted and query.slots == ("Int",)
    sql = json.loads(emitted)["sql"]
    projection, order = sql.split(" ORDER BY ")
    key = order.split(" ASC, ")[0]
    label = '"fee"' if target == "postgres" else "`fee`"
    assert f"{key} AS {label}" in projection
    assert sql.count(" * ") == 1
    assert sql.count("$1" if target == "postgres" else "?") == 1


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "clauses, slots",
    (
        ("where not (id > 1)\n    select id", ("Int",)),
        ("where not (not (id == 1 or id + 2 == 3))\n    select id", ("Int",) * 3),
        (
            "let low = not (1 <= id <= 3)\n    where not (id in (4, 5)) or low\n"
            "    select id, low, mark = 7 if not (-id > -2) else 8",
            ("Int",) * 7,
        ),
        (
            "where not any(r.id == rows.id and not (r.id > 5) for r in rows)\n"
            "    select id",
            ("Int",),
        ),
    ),
)
def test_a_slot_below_not_replays(tmp_path, target, clauses, slots):
    """A slot's site records `not` as the unary expression of the source,
    while the compiled operation has a kind of its own."""
    import _pietto_sql_emission as probe

    item = probe.parameterized_fixture(
        target, f"query result:\n    from rows\n    {clauses}\n"
    )
    probe.write_case(tmp_path, item["source"])
    (tmp_path / "contract.json").write_text(item["contract"], encoding="utf-8")
    query, bundle = _assert_replays(tmp_path, "query", "result", "bind-safe", target)
    assert query.slots == slots
    if len(slots) == 1 and "any" not in clauses:
        _reject_change(
            bundle,
            b'["unary",0],["comparison",1]',
            b'["null_test",0],["comparison",1]',
            "COMPILED_SLOT_ANCESTRY",
        )


def _assert_order_unqualified(tmp_path, query, bundle, source):
    """Both R2 entry points must reject the form before opening the workspace."""
    from pietto import execution

    namespace = source["relation"]["namespace"]
    if query.dialect == "mysql":
        access = execution.MySQLAccess(
            "mysql.example.test", 3306, namespace, "reader", "pw", "/ca.pem", "reader"
        )
        premise = execution.MySQLDeploymentPremise((namespace,))
    else:
        access = execution.PostgresAccess(
            "postgres.example.test", 5432, "db", "reader", "pw"
        )
        premise = execution.PostgresDeploymentPremise((namespace, "pg_catalog"))
    requirement = execution.R2SourceInput(
        namespace,
        source["relation"]["name"],
        "provider",
        "v1",
        "r1",
        namespace,
        "registry",
        "SELECT 1",
        (source["fields"][0]["column"],),
        "reader",
        "retained",
    )
    workspace = execution.WorkspaceRef(str(tmp_path / "absent"), "ws-" + "0" * 32)
    operation = execution.new_operation()
    route = query.dialect + "_rows"
    limits = execution.ExecutionLimits()
    with pytest.raises(execution.RequestRejected) as save:
        execution.save_recoverable(
            workspace,
            query,
            source_requirements=(requirement,),
            operation=operation,
            route=route,
            access=access,
            premise=premise,
            limits=limits,
        )
    with pytest.raises(execution.RequestRejected) as restore:
        execution.recover(
            workspace,
            job="job-" + "1" * 32,
            generation="gen-" + "2" * 32,
            checkpoint=None,
            query=query,
            expected_pin=bundle.pin,
            accepted_producer=bundle.producer,
            accepted_compatibility=bundle.compatibility,
            purpose="replay",
            seconds=60,
            source_requirements=(requirement,),
            operation=operation,
            route=route,
            access=access,
            premise=premise,
            limits=limits,
        )
    for refusal in (save, restore):
        assert (refusal.value.code, refusal.value.detail) == (
            "PIE-R1004",
            "PUBLIC_R2_UNQUALIFIED_FORM",
        )


def _reject_change(bundle, old, new, detail):
    import hashlib

    from pietto import execution

    assert bundle.payload.count(old) == 1
    payload = bundle.payload.replace(old, new)
    pin = hashlib.sha256(
        b"pietto.compiled-execution.content.v1\0"
        + len(payload).to_bytes(8, "big")
        + payload
    ).hexdigest()
    with pytest.raises(execution.RequestRejected) as error:
        execution.load_bundle(
            payload,
            expected_pin=pin,
            accepted_producer=bundle.producer,
            accepted_compatibility=bundle.compatibility,
        )
    assert error.value.detail == detail


def _assert_replays(directory, kind, name, policy, target="mysql"):
    from pietto import execution

    query = execution.compile_query(
        str(directory),
        module="main.pietto",
        kind=kind,
        name=name,
        dialect=target,
        emission_contract="contract.json",
        literal_policy=policy,
    )
    bundle = execution.export_bundle(query)
    loaded = execution.load_bundle(
        bundle.payload,
        expected_pin=bundle.pin,
        accepted_producer=bundle.producer,
        accepted_compatibility=bundle.compatibility,
    )
    assert loaded.slots == query.slots
    assert execution.export_bundle(loaded).payload == bundle.payload
    return query, bundle
