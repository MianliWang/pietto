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
    _assert_mysql_replays(directory, _kind(form), "q16", policy)


@pytest.mark.parametrize("policy", ("preserve", "bind-safe"))
def test_mysql_round_replays_signed_literal_operands(tmp_path, policy):
    import _pietto_sql_emission as probe

    source, contract = probe.mysql_rounding(
        "bind_safe_literals" if policy == "bind-safe" else "preserve_literals"
    )
    probe.write_case(tmp_path, source)
    (tmp_path / "contract.json").write_bytes(probe.encoded(contract))
    _assert_mysql_replays(tmp_path, "query", "result", policy)


@pytest.mark.parametrize(
    "variant", ["full_bound", "frame_bound", "wide_limits", "spread_grouped"]
)
@pytest.mark.parametrize("policy", ["preserve", "bind-safe"])
def test_mysql_join_frame_and_statistics_replay(tmp_path, variant, policy):
    import _pietto_sql_emission as probe

    source, contract = probe.mysql_analytics(variant)
    probe.write_case(tmp_path, source)
    (tmp_path / "contract.json").write_bytes(probe.encoded(contract))
    _assert_mysql_replays(tmp_path, "query", "result", policy)


def test_mysql_statistics_recheck_the_input_type_on_bundle_load(tmp_path):
    import hashlib

    from pietto import execution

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
    bundle = _assert_mysql_replays(tmp_path, "query", "result", "preserve")
    assert bundle.payload.count(b'"avg"') == 1
    payload = bundle.payload.replace(b'"avg"', b'"stddev"')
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
    assert error.value.detail == "COMPILED_AGGREGATE_ARGUMENT"


def _assert_mysql_replays(directory, kind, name, policy):
    from pietto import execution

    query = execution.compile_query(
        str(directory),
        module="main.pietto",
        kind=kind,
        name=name,
        dialect="mysql",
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
    assert execution.export_bundle(loaded).payload == bundle.payload
    return bundle
