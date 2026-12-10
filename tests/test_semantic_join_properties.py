"""A project query's JOIN row, as `check --project` reads it: every field of
every binding stays a distinct occurrence, and each JOIN kind's nulling,
an inner JOIN's match proof and each input's field types reach the reads
after it."""

from __future__ import annotations

from collections import defaultdict
from dataclasses import dataclass, replace
from pathlib import Path

import pytest

from _pietto_cli_public import project, run
from _pietto_ir_join_differential import PRIMARY_MAIN_SOURCE, _build
from pietto._project import check as project_check
from pietto._project import project_joined_row_semantics as joined_semantics
from pietto._project import project_scalar_namespaces as scalar_namespaces
from pietto._project.model import (
    ProjectSemanticResult,
    build_empty_project_semantic_result,
)
from pietto._project.module_attribution import ProjectModuleAttributionFactSet
from pietto._project.project_completed_semantics import (
    ProjectConcreteCompletedSemanticResult,
    build_project_completed_semantic_result,
)


BRIDGE_SOURCE = """
query direct_renamed_orders:
    from orders
    select:
        customer_key = customer_id
        raw_amount = amount
query renamed_upstream_join:
    from customers
    let renamed = direct_renamed_orders
    inner join renamed on customers.id == renamed.customer_key
    select:
        id
query computed_orders:
    from orders
    select:
        customer_id
        adjusted = amount + 1
query computed_upstream_join:
    from customers
    let computed = computed_orders
    inner join computed on customers.id == computed.customer_id
    select:
        id
query let_orders:
    from orders
    let adjusted = amount + 1
    select:
        customer_id
        adjusted
query let_upstream_join:
    from customers
    let derived = let_orders
    inner join derived on customers.id == derived.customer_id
    select:
        id
query source_multihop_left:
    from customers
    let ordered = orders
    left join ordered on customer_orders_raw(customers, ordered)
    let returned = returns
    left join returned on composite_raw(ordered, returned)
    select:
        id
query source_multihop_full:
    from customers
    let ordered = orders
    left join ordered on customer_orders_raw(customers, ordered)
    let returned = returns
    full join returned on composite_raw(ordered, returned)
    select:
        id
query repeated_source_join:
    from customers
    let first_orders = orders
    inner join first_orders on customer_orders_raw(customers, first_orders)
    let second_orders = orders
    inner join second_orders on customer_orders_raw(customers, second_orders)
    select:
        id
query nullable_inner_join:
    from orders
    let returned = returns
    inner join returned on nullable_amounts(orders, returned)
    select:
        id
query let_attached_join:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    let maybe_customer = customer.id
    select:
        amount
query invalid_let_stage_join:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    let bad = bad + amount
    select:
        amount
"""


@dataclass(frozen=True, slots=True)
class _Built:
    semantic: ProjectSemanticResult
    completed: ProjectConcreteCompletedSemanticResult
    attribution: ProjectModuleAttributionFactSet
    results: dict[str, joined_semantics.ProjectJoinedRowSemanticsResult]
    namespaces: dict[str, scalar_namespaces.ProjectJoinedLetNamespaceResult]


@pytest.fixture(scope="module")
def built(tmp_path_factory: pytest.TempPathFactory) -> _Built:
    semantic, completed, _, _ = _build(
        tmp_path_factory.mktemp("joined-properties") / "project",
        PRIMARY_MAIN_SOURCE + BRIDGE_SOURCE,
        reverse_creation=False,
    )
    assert isinstance(completed, ProjectConcreteCompletedSemanticResult)
    attribution = semantic.module_attribution_facts
    assert attribution is not None
    results = {
        region.ledger.owner.definition.name: result
        for region, result in zip(
            completed.effective_outputs.current_regions,
            completed.effective_outputs.current_readiness,
            strict=True,
        )
    }
    return _Built(
        semantic=semantic,
        completed=completed,
        attribution=attribution,
        results=results,
        namespaces={name: result.namespaces for name, result in results.items()},
    )


def _result(
    built: _Built,
    name: str,
) -> joined_semantics.ProjectJoinedRowSemanticsResult:
    return built.results[name]


def _concrete(
    built: _Built,
    name: str,
) -> joined_semantics.ProjectConcreteJoinedRowSemantics:
    result = _result(built, name)
    assert type(result) is joined_semantics.ProjectConcreteJoinedRowSemantics
    return result


# Reads after the BRIDGE_SOURCE joins; `inc` takes a non-null Int, so
# PIE-S2395 names each read the JOIN leaves nullable.
READ_SOURCE = """def inc(x: Int) -> Int | None: return x + 1
query nn_inner:
    from orders
    let returned = returns
    inner join returned on nullable_amounts(orders, returned)
    select:
        a = inc(orders.amount)
        b = inc(returned.amount)
query nn_let_attached:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    let maybe_customer = customer.id
    select:
        a = inc(amount)
        b = inc(customer.id)
        c = inc(maybe_customer)
        d = inc(orders.id)
query nn_multihop_left:
    from customers
    let ordered = orders
    left join ordered on customer_orders_raw(customers, ordered)
    let returned = returns
    left join returned on composite_raw(ordered, returned)
    select:
        a = inc(customers.id)
        b = inc(ordered.id)
        c = inc(returned.id)
query nn_multihop_full:
    from customers
    let ordered = orders
    left join ordered on customer_orders_raw(customers, ordered)
    let returned = returns
    full join returned on composite_raw(ordered, returned)
    select:
        a = inc(customers.id)
        b = inc(ordered.id)
        c = inc(returned.id)
query nn_unique_inner:
    from orders
    let customer = customers
    inner join customer on orders_customer_unique_target(orders, customer)
    select:
        a = inc(orders.id)
        b = inc(customer.id)
query occurrences_left:
    from orders
    let customer = customers
    left join customer on orders_customer_unique_target(orders, customer)
    select:
        id
        first = orders.id
        second = customer.id
        rest = orders.customer_id + orders.product_id
query renamed_reads:
    from customers
    let renamed = direct_renamed_orders
    inner join renamed on customers.id == renamed.customer_key
    select:
        a = inc(renamed.customer_key)
        b = inc(renamed.raw_amount)
        c = renamed.amount
query computed_reads:
    from customers
    let computed = computed_orders
    inner join computed on customers.id == computed.customer_id
    let derived = let_orders
    inner join derived on customers.id == derived.customer_id
    select:
        a = inc(computed.customer_id)
        b = inc(computed.adjusted)
        c = inc(derived.adjusted)
"""
NULLABLE = (
    "PIE-S2395",
    "Invalid argument for def inc at position 1 (x): expected Int, got Int | None",
)


@pytest.fixture(scope="module")
def reported(
    tmp_path_factory: pytest.TempPathFactory,
) -> dict[str, list[tuple[str, str, str]]]:
    """`check --project` on PRIMARY_MAIN_SOURCE + BRIDGE_SOURCE + READ_SOURCE:
    each declaration's diagnostics as (code, message, the line's text)."""
    text = PRIMARY_MAIN_SOURCE + BRIDGE_SOURCE + READ_SOURCE
    root = project(tmp_path_factory.mktemp("joined-reads"), {"main.pietto": text})
    result = run("check", "--project", root, "--format", "json")
    assert result.code == 1 and result.err == b"", result
    lines = text.splitlines()
    owners = []
    name = ""
    for line in lines:
        if line and not line.startswith(" "):
            name = line.split()[1].split("(")[0].removesuffix(":")
        owners.append(name)
    found: dict[str, list[tuple[str, str, str]]] = defaultdict(list)
    for item in result.json["diagnostics"]:
        line = item["location"]["line"]
        found[owners[line - 1]].append(
            (item["code"], item["message"], lines[line - 1].strip())
        )
    return found


def test_every_final_occurrence_is_covered_once_without_duplicate_collapse(
    reported: dict[str, list[tuple[str, str, str]]],
) -> None:
    # Both `id` fields stay in the joined row: a bare read names both, a
    # qualified read finds each, and the other fields resolve.
    assert reported["occurrences_left"] == [
        ("PIE-S2335", "Ambiguous field: id; write orders.id or customer.id", "id")
    ]


def test_nullability_coheres_for_original_inner_left_and_transitive_cases(
    reported: dict[str, list[tuple[str, str, str]]],
) -> None:
    # An inner JOIN on nullable amounts proves both non-null.
    assert reported["nn_inner"] == []
    assert reported["nn_unique_inner"] == []
    # A LEFT JOIN nulls its target, and a let over it; the base keeps its own.
    assert reported["nn_let_attached"] == [
        (*NULLABLE, "a = inc(amount)"),
        (*NULLABLE, "b = inc(customer.id)"),
        (*NULLABLE, "c = inc(maybe_customer)"),
    ]
    # Each later JOIN nulls what it nulls, transitively through the middle.
    assert reported["nn_multihop_left"] == [
        (*NULLABLE, "b = inc(ordered.id)"),
        (*NULLABLE, "c = inc(returned.id)"),
    ]
    assert reported["nn_multihop_full"] == [
        (*NULLABLE, "a = inc(customers.id)"),
        (*NULLABLE, "b = inc(ordered.id)"),
        (*NULLABLE, "c = inc(returned.id)"),
    ]


def test_source_and_renamed_relation_lineage_reuse_exact_attribution(
    reported: dict[str, list[tuple[str, str, str]]],
) -> None:
    # A renamed relation output joins and reads by its output names only.
    assert "renamed_upstream_join" not in reported
    assert reported["renamed_reads"] == [
        (*NULLABLE, "b = inc(renamed.raw_amount)"),
        ("PIE-S2102", "Unknown field: renamed.amount", "c = renamed.amount"),
    ]
    assert reported["source_multihop_left"] == [
        (
            "PIE-S2335",
            "Ambiguous field: id; write customers.id, ordered.id or returned.id",
            "id",
        )
    ]


def test_computed_and_let_inputs_retain_completed_field_authority(
    reported: dict[str, list[tuple[str, str, str]]],
) -> None:
    # A computed output and a selected let join as inputs and keep their
    # completed types.
    assert "computed_upstream_join" not in reported
    assert "let_upstream_join" not in reported
    unknown = (
        "PIE-S2395",
        "Invalid argument for def inc at position 1 (x): "
        "expected Int, got Int of unknown nullability",
    )
    assert reported["computed_reads"] == [
        (*unknown, "b = inc(computed.adjusted)"),
        (*unknown, "c = inc(derived.adjusted)"),
    ]


def test_repeated_and_unselected_occurrences_keep_distinct_rows_and_shared_roots(
    reported: dict[str, list[tuple[str, str, str]]],
) -> None:
    # Two bindings of one source stay two occurrences, and an unselected
    # middle binding's fields stay in the row.
    assert reported["repeated_source_join"] == [
        (
            "PIE-S2335",
            "Ambiguous field: id; write customers.id, first_orders.id "
            "or second_orders.id",
            "id",
        )
    ]
    assert reported["source_multihop_full"] == [
        (
            "PIE-S2335",
            "Ambiguous field: id; write customers.id, ordered.id or returned.id",
            "id",
        )
    ]


def test_let_success_absence_and_failure_attach_without_partial_stage(
    reported: dict[str, list[tuple[str, str, str]]],
) -> None:
    assert "let_attached_join" not in reported
    assert reported["unique_target_left"] == [
        ("PIE-S2335", "Ambiguous field: id; write orders.id or customer.id", "id")
    ]
    assert reported["invalid_let_stage_join"] == [
        (
            "PIE-S2330",
            "Let binding cannot reference itself: bad",
            "let bad = bad + amount",
        )
    ]


ENUM_JOIN_SOURCE = """enum Status:
    active
    suspended
shape Order:
    id: Int
    customer_id: Int
    status: Status{modifier}
source orders: Order = postgres.table("orders")
shape Customer:
    id: Int
    status: Status{modifier}
source customers: Customer = postgres.table("customers")
relationship order_customer(order: Order, customer: Customer):
    order.customer_id == customer.id
{inputs}query q:
    from {left}
    let c = {right}
    {kind} join c{condition}    select:
        id = {left}.id
"""


ENUM_JOIN_ON = " on orders.customer_id == c.id\n"


ENUM_JOIN_FORMS = {
    **{
        f"{kind}_on": (kind, ENUM_JOIN_ON)
        for kind in ("inner", "left", "right", "full", "semi", "anti")
    },
    "cross": ("cross", "\n"),
    **{
        f"{kind}_predicate": (kind, " on order_customer(orders, c)\n")
        for kind in ("inner", "left", "right", "full", "semi", "anti")
    },
}


def _completed_diagnostics(root: Path, source: str) -> list[tuple[str, str, int, int]]:
    """`check --project` on a project of `source` as (code, message, line, column)."""
    result = run(
        "check",
        "--project",
        project(root, {"main.pietto": source}),
        "--format",
        "json",
    )
    assert result.err == b"", result
    return [
        (
            item["code"],
            item["message"],
            item["location"]["line"],
            item["location"]["column"],
        )
        for item in result.json["diagnostics"]
    ]


@pytest.mark.parametrize("form", ENUM_JOIN_FORMS)
def test_an_enum_field_joins_whatever_its_declared_nullability(
    tmp_path: Path, form: str
) -> None:
    # Scalar typing reads an enum field as its enum, as a single file does,
    # whatever the JOIN makes of the field: the JOIN completes, and so does a
    # read of the field after it, for every modifier. `semi` and `anti` are
    # the tail `any` and `not any` tests over the same relation and predicate.
    kind, condition = ENUM_JOIN_FORMS[form]
    reads = ("orders.status",) + (() if kind in {"semi", "anti"} else ("c.status",))
    for position, modifier in enumerate(("", " | None")):
        source = ENUM_JOIN_SOURCE.format(
            modifier=modifier,
            inputs="",
            left="orders",
            kind=kind,
            right="customers",
            condition=condition,
        )
        if kind in {"semi", "anti"}:
            negation = "not " if kind == "anti" else ""
            predicate = condition.removeprefix(" on ").removesuffix("\n")
            source = source.replace(
                f"    {kind} join c{condition}",
                f"    where {negation}any({predicate} for c in c)\n",
            )
        assert _completed_diagnostics(tmp_path / f"{position}", source) == []
        for ordinal, read in enumerate(reads):
            assert (
                _completed_diagnostics(
                    tmp_path / f"{position}-{ordinal}", f"{source}        s = {read}\n"
                )
                == []
            )


@pytest.mark.parametrize("kind", ("inner", "left", "full", "cross"))
@pytest.mark.parametrize(
    "relation",
    [
        "table b:\n    from orders\n    select:\n        id\n        status\n",
        "table b:\n    from orders\n    group by:\n        id\n        status\n"
        "    select:\n        id\n        status\n        n = count()\n",
    ],
    ids=("selected", "grouped"),
)
def test_a_relation_output_with_an_enum_field_joins_whatever_its_nullability(
    tmp_path: Path, kind: str, relation: str
) -> None:
    condition = "\n" if kind == "cross" else " on b.id == c.id\n"
    for position, modifier in enumerate(("", " | None")):
        source = ENUM_JOIN_SOURCE.format(
            modifier=modifier,
            inputs=relation,
            left="b",
            kind=kind,
            right="b",
            condition=condition,
        )
        assert _completed_diagnostics(tmp_path / f"{position}", source) == []
        assert (
            _completed_diagnostics(
                tmp_path / f"{position}-read", f"{source}        s = c.status\n"
            )
            == []
        )


ENUM_GROUPED = "    group by:\n        orders.id\n        c.status\n"


ENUM_WINDOW = "        rn = row_number() window(partition by {} order by {})\n"


ENUM_LET = (
    "query q:\n    let x:\n        from orders\n        select:\n"
    "            id\n            customer_id\n            status\n"
)


# (before SELECT, after its first output, expected diagnostics) per read of
# c.status after a LEFT JOIN, as docs/language.md states them: each is checked
# as a single file checks a read of an enum field.
ENUM_JOINED_READS = {
    "where_is_null": ("    where c.status is None\n", "", []),
    "where_comparisons": (
        '    where c.status == "active" or c.id > 0\n',
        "",
        [],
    ),
    "where_coalesce": (
        '    where coalesce(c.status, "x") == "active"\n',
        "",
        [
            (
                "PIE-S2104",
                "Invalid argument types for function coalesce: expected same "
                "canonical type",
                'coalesce(c.status, "x")',
            )
        ],
    ),
    "select_comparison": ("", '        v = c.status != "active"\n', []),
    "let_test": ("    let v = c.status is not None\n", "", []),
    "order_comparison": ("", '    order by:\n        c.status >= "active"\n', []),
    # Before: a literal that is not a label of the enum was not checked.
    "order_comparison_not_a_label": (
        "",
        '    order by:\n        c.status >= "b"\n',
        [
            (
                "PIE-S2105",
                "Invalid operands for operator >=: expected comparable operands",
                'c.status >= "b"',
            )
        ],
    ),
    "group_key": (ENUM_GROUPED, "        n = count()\n", []),
    # Before: a list of labels was refused, as if each label were Text.
    "where_in": ('    where c.status in ("active", "suspended")\n', "", []),
    "where_in_not_a_label": (
        '    where c.status in ("active", "gone")\n',
        "",
        [
            (
                "PIE-S2105",
                "Invalid operands for operator in: expected same canonical "
                "membership operands",
                'c.status in ("active", "gone")',
            )
        ],
    ),
    "where_between": (
        '    where "active" <= c.status <= "suspended"\n',
        "",
        [],
    ),
    "where_between_not_labels": (
        '    where "a" <= c.status <= "z"\n',
        "",
        [
            (
                "PIE-S2105",
                "Invalid operands for operator between: expected comparable operands",
                '"a" <= c.status <= "z"',
            )
        ],
    ),
    "where_not_like": (
        '    where c.status not like "a%"\n',
        "",
        [
            (
                "PIE-S2105",
                "Invalid operands for operator not like: expected Text operands",
                'c.status not like "a%"',
            )
        ],
    ),
    "select_call": (
        "",
        "        v = lower(c.status)\n",
        [
            (
                "PIE-S2104",
                "Invalid argument type for function lower at position 1: "
                "expected Text, got Status",
                "lower(c.status)",
            )
        ],
    ),
    "order_field": ("", "    order by:\n        c.status\n", []),
    # The joined row has two `Status` fields; their equal type symbols are no
    # conflict, so an output of that enum is typed as with one.
    "group_key_selected": (
        ENUM_GROUPED,
        "        v = c.status\n        n = count()\n",
        [],
    ),
    "let_selected": ("    let e = c.status\n", "        v = e\n", []),
    "computed_selected": (
        "",
        "        v = coalesce(c.status, orders.status)\n",
        [],
    ),
    "aggregate": (
        "    group by:\n        orders.id\n",
        "        n = count(c.status)\n",
        [
            (
                "PIE-S2314",
                "Aggregate function count expects concrete non-Any field "
                "argument, got Status",
                "count(c.status)",
            )
        ],
    ),
    "window_partition": ("", ENUM_WINDOW.format("c.status", "orders.id"), []),
    "window_order": ("", ENUM_WINDOW.format("orders.id", "c.status"), []),
}


@pytest.mark.parametrize("read", ENUM_JOINED_READS)
def test_after_a_join_an_enum_field_reads_as_its_enum(
    tmp_path: Path, read: str
) -> None:
    before, after, expected = ENUM_JOINED_READS[read]
    for position, modifier in enumerate(("", " | None")):
        source = ENUM_JOIN_SOURCE.format(
            modifier=modifier,
            inputs="",
            left="orders",
            kind="left",
            right="customers",
            condition=ENUM_JOIN_ON + before,
        )
        source += after
        located = []
        for code, message, expression in expected:
            assert source.count(expression) == 1
            offset = source.index(expression)
            line = source[:offset].count("\n") + 1
            column = offset - source.rfind("\n", 0, offset)
            located.append((code, message, line, column))
        assert _completed_diagnostics(tmp_path / f"{position}", source) == located


@pytest.mark.parametrize(
    ("left", "right", "condition"),
    [
        ("x", "customers", " on x.customer_id == c.id\n"),
        ("customers", "x", " on customers.id == c.customer_id\n"),
    ],
    ids=("from", "target"),
)
def test_a_relation_let_with_an_enum_field_is_a_join_input(
    tmp_path: Path, left: str, right: str, condition: str
) -> None:
    # Its enum field is typed, so its rows complete as a JOIN input, with the
    # field or without it.
    for position, modifier in enumerate(("", " | None")):
        source = ENUM_JOIN_SOURCE.format(
            modifier=modifier,
            inputs="",
            left=left,
            kind="inner",
            right=right,
            condition=condition,
        ).replace("query q:\n", ENUM_LET)
        assert _completed_diagnostics(tmp_path / f"{position}", source) == []
        without_field = source.replace("            status\n", "")
        assert _completed_diagnostics(tmp_path / f"{position}-", without_field) == []


def test_current_properties_reject_foreign_roots_and_field_grafts(
    built: _Built, tmp_path: Path
) -> None:
    _, foreign, _, _ = _build(
        tmp_path / "foreign",
        PRIMARY_MAIN_SOURCE + BRIDGE_SOURCE,
        reverse_creation=False,
    )
    (other,) = tuple(
        result
        for result in foreign.effective_outputs.current_readiness
        if result.namespaces.binding_environment.ledger.owner.definition.name
        == "let_attached_join"
    )
    assert type(other) is joined_semantics.ProjectConcreteJoinedRowSemantics
    local = _concrete(built, "let_attached_join")
    with pytest.raises(ValueError, match="exact"):
        replace(local.property_bridge, multifact_region=other.multifact_region)
    with pytest.raises(ValueError, match="exact"):
        replace(local.fields[0], input_field=other.fields[0].input_field)
    with pytest.raises(ValueError, match="exact"):
        replace(local.fields[0], property_field=local.fields[-1].property_field)
    with pytest.raises(ValueError, match="same project semantic root"):
        joined_semantics.build_project_joined_row_semantics(
            namespaces=local.namespaces, attribution=other.attribution
        )


def test_a_layered_join_dag_matches_grain_factors_without_a_quadratic_scan(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    # Each layer joins the layer below with the one below that. Each JOIN
    # once matched every input factor against every result factor; it now
    # indexes the result factors once by value, base and retained source, so
    # the factor tests it makes grow with the grain's factors and their
    # source chains, not with their square. The grain itself still grows
    # exponentially with the layers, a known limitation deferred in the
    # roadmap, so this pins only the matching, not linear analysis.
    from pietto._project import project_ir_joins

    depth = 12
    source = (
        "shape Item:\n    id: Int\n    price: Int\n\n"
        'source items: Item = postgres.table("items")\n\n'
        "table q0:\n    from items\n    select:\n        id\n        price\n"
    ) + "".join(
        f"\ntable q{i}:\n    from q{i - 1}\n    let z = q{max(i - 2, 0)}\n"
        f"    inner join z on z.id == q{i - 1}.id\n    select:\n"
        f"        id = q{i - 1}.id\n        price = q{i - 1}.price\n"
        for i in range(1, depth + 1)
    )
    root = tmp_path / "dag"
    root.mkdir()
    (root / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n'
    )
    (root / "main.pietto").write_text(source)
    tests = 0
    is_join_factor = project_ir_joins._is_join_factor

    def counted(factor: object) -> bool:
        nonlocal tests
        tests += 1
        return is_join_factor(factor)

    monkeypatch.setattr(project_ir_joins, "_is_join_factor", counted)
    parsed = project_check.check_project_parse_only(root)
    completed = build_project_completed_semantic_result(
        build_empty_project_semantic_result(parsed)
    )
    assert isinstance(completed, ProjectConcreteCompletedSemanticResult)
    assert completed.ok and completed.diagnostics == ()
    results = {
        region.ledger.owner.definition.name: result
        for region, result in zip(
            completed.effective_outputs.current_regions,
            completed.effective_outputs.current_readiness,
            strict=True,
        )
    }
    sizes = []
    for layer in range(1, depth + 1):
        result = results[f"q{layer}"]
        assert type(result) is joined_semantics.ProjectConcreteJoinedRowSemantics
        sizes.append(len(result.property_bridge.grain.active))
    # Matching every factor against every factor made 2,630,440 tests here.
    assert tests <= 4 * depth * sum(sizes)
