from __future__ import annotations

import json
from pathlib import Path
from types import SimpleNamespace

import pytest

from _pietto_cli_public import emit_sql, run
from _pietto_semantic_check import check
from _pietto_sql_emission import _declared_source, fixture as emission_fixture
from pietto import cli
from pietto.parser_api import parse_source
from dataclasses import replace
from _pietto_project_join import _parsed
from pietto._project.model import build_empty_project_semantic_result
from pietto._project.project_row_keys import (
    ProjectExactRowOutputConstraintScope,
    ProjectRelationshipConstraintScopeKind,
)
from pietto._project.project_row_keys import (
    ProjectRowUniquenessEvidence,
    build_project_row_keys,
)

_INVALID_EQUALITY = "Invalid operands for operator ==: expected comparable operands"


def _write(root: Path, files: dict[str, str]) -> None:
    root.mkdir(parents=True, exist_ok=True)
    (root / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    for relative, source in files.items():
        (root / relative).write_text(source, encoding="utf-8")


def _location(item: SimpleNamespace) -> tuple[str, str, str, int, int, int, int]:
    where = item.location
    return (
        item.code,
        item.message,
        where.path,
        where.line,
        where.column,
        where.end_line,
        where.end_column,
    )


def _project(
    root: Path, files: dict[str, str]
) -> tuple[tuple[str, str, str, int, int, int, int], ...]:
    """The located diagnostics of `check --project` over `files`."""

    _write(root, files)
    result = run("check", "--project", str(root), "--format", "json")
    document = json.loads(result.out, object_hook=lambda item: SimpleNamespace(**item))
    assert result.err == b"" and result.code == int(bool(document.diagnostics))
    return tuple(_location(item) for item in document.diagnostics)


def _at(
    source: str, text: str, code: str, message: str, nth: int = 0
) -> tuple[str, str, str, int, int, int, int]:
    """An error at the `nth` occurrence of one-line `text` in main.pietto."""

    index = -1
    for _ in range(nth + 1):
        index = source.index(text, index + 1)
    line = source.count("\n", 0, index) + 1
    column = index - source.rfind("\n", 0, index)
    return (code, message, "main.pietto", line, column, line, column + len(text))


def _failed_call(source: str) -> tuple[str, str, str, int, int, int, int]:
    return _at(
        source,
        "customer_region(customers, region)",
        "PIE-S2604",
        "Relationship predicate customer_region has no unambiguous checked declaration",
    )


def _project_files() -> dict[str, str]:
    return {
        "a.pietto": """from "b.pietto" import shape CustomerRow as ImportedCustomerRow, source customers as ImportedCustomers
shape OrderRow:
    id: Int
    tenant_id: Int
    customer_id: Int | None
source orders: OrderRow = postgres.table("orders")
table order_view:
    from orders
    select id, tenant_id, customer_id
query order_counts:
    from orders
    group by tenant_id
    select tenant_id, total = count(id)
shape EmployeeRow:
    id: Int
source employees: EmployeeRow = postgres.table("employees")
relationship single(order: OrderRow, customer: ImportedCustomerRow):
    order.customer_id == customer.id
relationship composite(order: OrderRow, customer: ImportedCustomerRow):
    order.tenant_id == customer.tenant_id and order.customer_id == customer.id
relationship reversed_repeated(order: OrderRow, customer: ImportedCustomerRow):
    customer.id == order.customer_id and order.customer_id == customer.id
relationship self_link(employee: EmployeeRow, manager: EmployeeRow):
    employee.id == manager.id
query single_match:
    from orders
    let customer = ImportedCustomers
    inner join customer on single(orders, customer)
    select id = orders.id
query composite_match:
    from orders
    let customer = ImportedCustomers
    inner join customer on composite(orders, customer)
    select id = orders.id
query reversed_match:
    from orders
    let customer = ImportedCustomers
    inner join customer on reversed_repeated(orders, customer)
    select id = orders.id
query self_match:
    from employees
    let manager = employees
    inner join manager on self_link(employees, manager)
    select id = employees.id
query view_match:
    from order_view
    let customer = ImportedCustomers
    inner join customer on order_view.customer_id == customer.id
    select id = order_view.id
query aggregate_match:
    from order_counts
    let customer = ImportedCustomers
    inner join customer on order_counts.total == customer.id
    select total = order_counts.total
""",
        "b.pietto": """shape CustomerRow:
    id: Int
    tenant_id: Int
source customers: CustomerRow = postgres.table("customers")
export shape CustomerRow, source customers
""",
    }


def test_current_conditions_retain_order_fields_types_and_authority(
    tmp_path: Path,
) -> None:
    """Relationship calls over an imported source, a composite and a reversed
    repeated body, a self relationship, and hand-written equalities over a
    table and a grouped query all complete the project."""

    assert _project(tmp_path, _project_files()) == ()


def test_condition_construction_is_cwd_and_environment_independent(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    root = tmp_path / "project"
    _write(root, _project_files())
    first = run("check", "--project", str(root), "--format", "json")
    unrelated = tmp_path / "unrelated"
    unrelated.mkdir()
    monkeypatch.setenv("PIETTO_UNRELATED_RELATIONSHIP_CONDITION", "ignored")
    second = run("check", "--project", str(root), "--format", "json", cwd=unrelated)
    assert (first.code, first.codes) == (0, [])
    assert (first.code, first.out, first.err) == (second.code, second.out, second.err)


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_unused_typed_relationship_has_zero_query_ir_and_sql_delta(
    tmp_path: Path, dialect: str
) -> None:
    program = f"""shape Row:
    id: Int
source left_rows: Row = {dialect}.table("left_rows")
source right_rows: Row = {dialect}.table("right_rows")
table selected:
    from left_rows
    select id
"""
    declaration = """relationship link(left: Row, right: Row):
    left.id == right.id
"""
    emitted = []
    for name, source in (("base", program), ("extended", program + declaration)):
        assert check(source).diagnostics == ()
        (tmp_path / name).mkdir()
        result = emit_sql(tmp_path / name, source, dialect)
        assert (result.code, result.err) == (0, b"") and result.out
        emitted.append(result.out)
    assert emitted[0] == emitted[1]


@pytest.mark.parametrize(
    ("endpoint", "condition"),
    [
        ("orders", "order.customer_id == customer.id and order.amount == customer.id"),
        (
            "orders",
            "order.customer_id == customer.id and order.customer_id == customer.code",
        ),
        (
            "orders",
            "order.customer_id == customer.id and order.customer_id == customer.id",
        ),
        ("order_view", "order.a == customer.id and order.b == customer.code"),
    ],
    ids=["same_target", "same_source", "same_equality", "equal_source_outputs"],
)
@pytest.mark.parametrize(
    ("kind", "refinement"),
    [
        (None, False),
        *(
            (kind, refinement)
            for kind in ("inner", "left", "right", "full", "semi", "anti")
            for refinement in (False, True)
        ),
    ],
)
def test_repeated_condition_operands_check_in_every_join_kind(
    tmp_path: Path, endpoint: str, condition: str, kind: str | None, refinement: bool
) -> None:
    source = """shape Customer:
    id: Int
    code: Int
shape Order:
    id: Int
    customer_id: Int
    amount: Int
source customers: Customer = postgres.table("customers")
source orders: Order = postgres.table("orders")
query order_view:
    from orders
    select id, a = customer_id, b = customer_id
"""
    if endpoint == "orders":
        source += (
            "relationship order_customer(order: Order, customer: Customer):\n"
            + f"    {condition}\n"
        )
        match = "order_customer(orders, cust)"
    else:
        match = condition.replace("order.", "order_view.").replace("customer.", "cust.")
    source += f"query q:\n    from {endpoint}\n"
    refine = f" and {endpoint}.id == cust.id" if refinement else ""
    if kind in ("semi", "anti"):
        # A JOIN-prefix `[not] any` (a semi/anti JOIN before S6) is one hidden
        # SEMI/ANTI JOIN whose ON is the predicate; a later JOIN follows it.
        negation = "not " if kind == "anti" else ""
        source += (
            f"    let cust = customers\n"
            f"    where {negation}any({match}{refine} for cust in cust)\n"
            "    let later = customers\n    cross join later\n"
        )
    elif kind is not None:
        source += f"    let cust = customers\n    {kind} join cust on {match}{refine}\n"
    source += f"    select key = {endpoint}.id\n"
    assert _project(tmp_path, {"main.pietto": source}) == ()
    if kind is None or (kind in {"inner", "left"} and not refinement):
        assert check(source).diagnostics == ()


def test_language_grouped_join_example_retains_real_key_and_match_proofs(
    tmp_path: Path,
) -> None:
    """The call matches the declared key of customers, so neither route
    refuses the aggregates over the JOIN for fan-out."""

    source = """shape Customer:
    id: Int
    name: Text
    customer_key = unique(id)
shape Order:
    id: Int
    customer_id: Int
    amount: Int
source customers: Customer = postgres.table("customers")
source orders: Order = postgres.table("orders")
relationship order_customer(order: Order, customer: Customer):
    order.customer_id == customer.id
query orders_per_customer:
    from orders
    let customer = customers
    inner join customer on order_customer(orders, customer)
    group by customer.name
    select:
        customer_name = customer.name
        order_count = count(orders.id)
        largest = max(orders.amount)
"""
    assert _checked_both_ways(tmp_path, source) == ((), ())


def _checked_both_ways(
    root: Path, source: str
) -> tuple[tuple[tuple[str, str, str, int, int, int, int], ...], ...]:
    """The located diagnostics of `check --project` and of single-file `check`."""

    assert parse_source(source, path="main.pietto").diagnostics == ()
    return _project(root, {"main.pietto": source}), tuple(
        _location(item) for item in check(source).diagnostics
    )


_CONDITION_SOURCE = """shape Customer:
    id: Int
    name: Text
    customer_key = unique(id)
shape Region:
    id: Int
source customers: Customer = postgres.table("customers")
source regions: Region = postgres.table("regions")
relationship customer_region(customer: Customer, region: Region):
    {condition}
"""
_UNUSED_QUERY = "query q:\n    from customers\n    select id\n"
_JOIN_QUERY = """query q:
    from customers
    let region = regions
    inner join region on customer_region(customers, region)
    select customer_id = customers.id
"""


@pytest.mark.parametrize("used", [False, True])
def test_valid_relationship_conditions_check_clean_in_both_modes(
    tmp_path: Path, used: bool
) -> None:
    source = _CONDITION_SOURCE.format(condition="customer.id == region.id") + (
        _JOIN_QUERY if used else _UNUSED_QUERY
    )
    assert _checked_both_ways(tmp_path, source) == ((), ())


def test_alias_enum_decimal_same_row_and_ordered_comparisons_are_valid(
    tmp_path: Path,
) -> None:
    source = """type CustomerKey = Int
enum Status:
    active
    closed
shape Customer:
    id: Int
    status: Status
    balance: Decimal(10, 2)
shape Order:
    id: Int
    customer_id: CustomerKey
    status: Status
    balance: Decimal(10, 2)
source customers: Customer = postgres.table("customers")
source orders: Order = postgres.table("orders")
relationship accepted(order: Order, customer: Customer):
    order.customer_id == customer.id and order.status == customer.status and order.balance == customer.balance and order.id == order.customer_id and order.id > customer.id
query q:
    from orders
    select id
"""
    assert _checked_both_ways(tmp_path, source) == ((), ())


def test_invalid_templates_keep_every_error_and_the_later_valid_declaration(
    tmp_path: Path,
) -> None:
    source = """shape OrderRow:
    id: Int
    tenant_id: Int
    customer_id: Int | None
    label: Text
    payload: Json | None
    amount: Decimal(10, 2)
shape CustomerRow:
    id: Int
    tenant_id: Int
    payload: Json | None
    amount: Decimal(12, 2)
shape UnknownRow:
    mystery: MissingType | None
source orders: OrderRow = postgres.table("orders")
source customers: CustomerRow = postgres.table("customers")
source unknowns: UnknownRow = postgres.table("unknowns")
relationship unknown_field(order: OrderRow, customer: CustomerRow):
    order.missing == customer.id
relationship both_unknown_fields(order: OrderRow, customer: CustomerRow):
    order.missing == customer.missing
relationship incompatible(order: OrderRow, customer: CustomerRow):
    order.label == customer.id
relationship same_endpoint(order: OrderRow, customer: CustomerRow):
    order.id == order.customer_id
relationship unsupported_or(order: OrderRow, customer: CustomerRow):
    order.id == customer.id or order.tenant_id == customer.tenant_id
relationship residual(order: OrderRow, customer: CustomerRow):
    order.id == customer.id and len(order.label) == customer.id
relationship traversal_path(order: OrderRow, customer: CustomerRow):
    order.nested.id == customer.id
relationship literal_equality(order: OrderRow, customer: CustomerRow):
    order.id == 1
relationship greater_than(order: OrderRow, customer: CustomerRow):
    order.id > customer.id
relationship unknown_role(order: OrderRow, customer: CustomerRow):
    missing.id == customer.id
relationship deferred_builtin(order: OrderRow, customer: CustomerRow):
    order.payload == customer.payload
relationship deferred_decimal(order: OrderRow, customer: CustomerRow):
    order.amount == customer.amount
relationship unavailable_type(unknown: UnknownRow, customer: CustomerRow):
    unknown.mystery == customer.id
relationship final_valid(order: OrderRow, customer: CustomerRow):
    order.id == customer.id
query result:
    from orders
    let customer = customers
    inner join customer on final_valid(orders, customer)
    select id = orders.id
"""

    def unknown(text: str, nth: int = 0) -> tuple[str, str, str, int, int, int, int]:
        message = f"Unknown relationship parameter field: {text}"
        return _at(source, text, "PIE-S2604", message, nth)

    # The source whose shape has an unknown type reports only that, as in a
    # single file; before, a PIE-S2333 at the source followed.
    expected = (
        _at(source, "MissingType | None", "PIE-S2002", "Unknown type: MissingType"),
        unknown("order.missing"),
        unknown("order.missing", 1),
        unknown("customer.missing"),
        _at(source, "order.label == customer.id", "PIE-S2105", _INVALID_EQUALITY),
        unknown("order.nested.id"),
        unknown("missing.id"),
    )
    assert _checked_both_ways(tmp_path, source) == (expected, expected)


def test_condition_types_expand_aliases_of_renamed_outputs_in_both_modes(
    tmp_path: Path,
) -> None:
    source = """type CustomerKey = Int
type OrderKey = CustomerKey
shape Customer:
    id: Int
    name: Text
shape Order:
    customer_id: CustomerKey
    order_key: OrderKey
source customers: Customer = postgres.table("customers")
source orders: Order = postgres.table("orders")
table renamed:
    from orders
    select key = customer_id
query passed:
    from renamed
    select key, again = key
query renamed_customer:
    from renamed
    let c = customers
    inner join c on renamed.key == c.id and renamed.key == c.name
    select key = renamed.key
query passed_customer:
    from passed
    let c = customers
    inner join c on passed.key == c.name and passed.again == c.name
    select key = passed.key
query chained_customer:
    from orders
    let c = customers
    inner join c on orders.order_key == c.id and orders.order_key == c.name
    select key = orders.order_key
"""
    errors = tuple(
        _at(source, text, "PIE-S2105", _INVALID_EQUALITY)
        for text in (
            "renamed.key == c.name",
            "passed.key == c.name",
            "passed.again == c.name",
            "orders.order_key == c.name",
        )
    )
    assert _checked_both_ways(tmp_path, source) == (errors, errors)


def test_same_named_types_of_different_modules_retain_exact_origins(
    tmp_path: Path,
) -> None:
    files = {
        "left.pietto": """enum Status:
    open
    closed
shape Row:
    id: Int
    status: Status
source lefts: Row = postgres.table("lefts")
export source lefts
""",
        "main.pietto": """enum Status:
    open
    closed
shape Row:
    id: Int
    status: Status
source rights: Row = postgres.table("rights")
from "left.pietto" import source lefts
query pair:
    from lefts
    let r = rights
    inner join r on lefts.id == r.id and lefts.status == r.status
    select id = lefts.id
""",
    }
    # The two enums named Status are distinct types, so their fields do not compare.
    assert _project(tmp_path, files) == (
        _at(
            files["main.pietto"],
            "lefts.status == r.status",
            "PIE-S2105",
            _INVALID_EQUALITY,
        ),
    )


@pytest.mark.parametrize(
    ("condition", "code", "message", "offending"),
    [
        (
            "custx.id == region.id",
            "PIE-S2604",
            "Unknown relationship parameter field: custx.id",
            "custx.id",
        ),
        (
            "customer.region_id == region.id",
            "PIE-S2604",
            "Unknown relationship parameter field: customer.region_id",
            "customer.region_id",
        ),
        (
            "customer.id == region.id and customer.name == region.id",
            "PIE-S2105",
            _INVALID_EQUALITY,
            "customer.name == region.id",
        ),
    ],
    ids=["unknown_parameter", "unknown_field", "incompatible_tail"],
)
@pytest.mark.parametrize("used", [False, True])
def test_invalid_predicate_definitions_and_calls_retain_only_their_actual_errors(
    tmp_path: Path,
    condition: str,
    code: str,
    message: str,
    offending: str,
    used: bool,
) -> None:
    source = _CONDITION_SOURCE.format(condition=condition) + (
        _JOIN_QUERY if used else _UNUSED_QUERY
    )
    expected = (_at(source, offending, code, message),)
    if used:
        # The declaration's error first, in a project as in a single file.
        expected += (_failed_call(source),)
    assert _checked_both_ways(tmp_path, source) == (expected, expected)


@pytest.mark.parametrize("valid", [True, False])
@pytest.mark.parametrize("used", [False, True])
@pytest.mark.parametrize("command", ["check", "emit-sql"])
def test_long_predicate_keeps_every_authored_comparison_before_public_depth_refusal(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    valid: bool,
    used: bool,
    command: str,
) -> None:
    last = "customer.id" if valid else "customer.name"
    condition = " and ".join(
        ["customer.id == region.id"] * 2999 + [f"{last} == region.id"]
    )
    source = _CONDITION_SOURCE.format(condition=condition) + (
        _JOIN_QUERY if used else _UNUSED_QUERY
    )
    _write(tmp_path, {"main.pietto": source})
    assert parse_source(source, path="main.pietto").diagnostics == ()
    argv = [command, "--project", str(tmp_path), "--format", "json"]
    if command == "emit-sql":
        contract = json.loads(emission_fixture("postgres")["contract"])
        representations = {
            field["name"]: field["representation"]
            for field in contract["sources"][0]["fields"]
        }
        id_field = {
            "name": "id",
            "column": "id",
            "representation": representations["id"],
        }
        name_field = {
            "name": "name",
            "column": "name",
            "representation": representations["text"],
        }
        contract["sources"] = [
            _declared_source(
                "postgres", "customers", "customers", [id_field, name_field]
            ),
            _declared_source("postgres", "regions", "regions", [id_field]),
        ]
        contract["environment"].append(
            {"key": "identifier_case", "scope": "statement", "value": "quoted_exact"}
        )
        (tmp_path / "contract.json").write_text(json.dumps(contract), encoding="utf-8")
        argv.extend(
            [
                "--module",
                "main.pietto",
                "--kind",
                "query",
                "--name",
                "q",
                "--dialect",
                "postgres",
                "--emission-contract",
                "contract.json",
            ]
        )
    assert cli.main(argv) == 1
    captured = capsys.readouterr()
    assert captured.err == ""
    payload = json.loads(captured.out)
    expected = {
        "code": "PIE-S2006",
        "severity": "error",
        "message": "Semantic analysis recursion limit exceeded while processing source.",
        "location": {
            "path": "main.pietto",
            "line": 1,
            "column": 1,
            "end_line": len(source.splitlines()),
            "end_column": len(source.splitlines()[-1]) + 1,
        },
        "suggestion": None,
    }
    if command == "check":
        expected["related_locations"] = []
        assert payload["ok"] is False
    else:
        assert payload["status"] == "BLOCKED" and payload["artifact"] is None
        assert payload["blockers"] == []
    assert payload["cli_errors"] == []
    assert payload["diagnostics"] == [expected]


@pytest.mark.parametrize("valid", [True, False])
@pytest.mark.parametrize("used", [False, True])
def test_bounded_predicate_checks_the_final_comparison_and_every_match_occurrence(
    tmp_path: Path, valid: bool, used: bool
) -> None:
    # This supported-depth control is separate from the 3000-term refusal cases.
    last = "customer.id" if valid else "customer.name"
    condition = " and ".join(
        ["customer.id == region.id"] * 31 + [f"{last} == region.id"]
    )
    source = _CONDITION_SOURCE.format(condition=condition) + (
        _JOIN_QUERY if used else _UNUSED_QUERY
    )
    expected: tuple[tuple[str, str, str, int, int, int, int], ...] = ()
    if not valid:
        tail = _at(source, f"{last} == region.id", "PIE-S2105", _INVALID_EQUALITY)
        assert tail[4] == 5 + 31 * len("customer.id == region.id and ")
        # The declaration's error first, in a project as in a single file.
        expected = (tail, _failed_call(source)) if used else (tail,)
    assert _checked_both_ways(tmp_path, source) == (expected, expected)


def test_source_unique_scope_rejects_nonunconditional_kind(tmp_path: Path) -> None:
    parsed = _parsed(
        tmp_path,
        """shape Row:
    id: Int
    row_key = unique(id)
source rows: Row = postgres.table("rows")
""",
    )
    assert parsed.ok, parsed.diagnostics
    semantic = build_empty_project_semantic_result(parsed)
    keys = build_project_row_keys(semantic)
    (evidence,) = keys.subjects
    assert type(evidence) is ProjectRowUniquenessEvidence
    assert len(evidence.determinants) == 1
    scope = evidence.scope
    assert type(scope) is ProjectExactRowOutputConstraintScope
    assert scope.owner == evidence.identity.source
    assert scope.relation is evidence.source_semantic
    with pytest.raises(ValueError, match="only exact-row-output"):
        replace(scope, kind=ProjectRelationshipConstraintScopeKind.UNDER_PREDICATE)
