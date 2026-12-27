"""What a query over models (docs/language.md, "Models, paths and measures") relies on, and what
follows from it for a run, a bundle and R2 recovery. A path reaches one row and a measure reads each
row of its relation once only while the keys that prove it hold, so the statement names each of
these keys with the role `measure`, as it names every other rule (docs/execution.md, "Premise
verification"), and a plan of several SELECTs has no recovery token. Such a plan finds the rows of a
measure again by a key, so the statement names the `not_null` rules of its fields too."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

import pytest

import _pietto_sql_measure_plans as plans
import _pietto_sql_measures as world

from pietto import execution
from pietto.cli import main
from pietto.compiler import compile_sql

NATION, CUSTOMER = "nation.nation_key", "customer.customer_key"
ORDER, LINE = "orders.order_key", "lineitem.line_key"


def _measure(*keys: str) -> dict[str, list[str]]:
    return dict.fromkeys(keys, ["measure"])


# A query over the models, and the keys that its statement relies on, each with its roles
RELIED: dict[str, tuple[str, dict[str, list[str]]]] = {
    "m09": (world.PAIRS["m09"][0], _measure(NATION, CUSTOMER, ORDER)),
    "m03_orders": (world.PAIRS["m03_orders"][0], _measure(NATION, CUSTOMER)),
    "dimension_key": (world.PAIRS["dimension_key"][0], {}),
    # A path relies on its key also where nothing but the group key or an output reads it.
    "existence": (world.PAIRS["existence"][0], _measure(CUSTOMER)),
    "rows": (world.PAIRS["rows"][0], _measure(NATION, CUSTOMER)),
    "largest": (
        """    from orders
    group by customer.c_mktsegment
    select:
        customer.c_mktsegment
        largest = max(o_totalprice)
""",
        _measure(CUSTOMER),
    ),
    "explicit_join": (world.PAIRS["explicit_join"][0], _measure(ORDER)),
    # The count of a measure counts each order once, a count of the query's own each joined row.
    "joined_count": (
        """    from orders
    let c = customer
    inner join c on OrderCustomer(orders, c)
    group by c.c_mktsegment
    select:
        c.c_mktsegment
        orders.order_count
""",
        _measure(CUSTOMER),
    ),
    # An aggregate that the query writes keeps its own role.
    "many_side_key": (world.PAIRS["many_side_key"][0], {ORDER: ["fan_out"]}),
    "both": (
        """    from lineitem
    group by order.o_orderpriority
    select:
        order.o_orderpriority
        line_quantity
        price = sum(l_extendedprice)
""",
        {ORDER: ["fan_out", "measure"]},
    ),
    "m03": (plans.PAIRS["m03"][0], _measure(NATION, CUSTOMER, ORDER)),
    "counts": (
        """    from orders
    group by customer.nation.n_name
    select:
        customer.nation.n_name
        order_count
        lines.line_count
""",
        _measure(NATION, CUSTOMER, ORDER),
    ),
    "by_ship_mode": (plans.PAIRS["by_ship_mode"][0], _measure(ORDER)),
    # Even a subtotal that omits the order key must identify each order once.
    "subtotal_by_ship_mode": (
        """    from orders
    let mode = lines.l_shipmode
    group by rollup(o_orderkey, mode)
    select:
        o_orderkey
        mode
        level = grouping_id(o_orderkey, mode)
        order_total
        lines.line_quantity
""",
        _measure(ORDER),
    ),
    # The plan finds each row of the measure again by the key of its relation.
    "one_path_measure": (plans.PAIRS["one_path_measure"][0], _measure(CUSTOMER)),
    "basket": (plans.PAIRS["basket"][0], _measure(LINE)),
    "peers": (plans.PAIRS["peers"][0], _measure(ORDER)),
}


REFUSED = ("PIE-R1004", "measure_plan_not_admitted")


def _text(target: str, query: str) -> str:
    return f"{world.schema(target)}{plans.MODELS}query q:\n{query}"


def _project(root: Path, target: str, query: str) -> Path:
    files = {"main.pietto": _text(target, query)}
    return world.write_project(root / target, target, files)


def _compiled(
    root: Path, target: str, module: str = "main.pietto"
) -> execution.CompiledQuery:
    return execution.compile_query(
        root,
        module=module,
        kind="query",
        name="q",
        dialect=target,
        emission_contract="contract.json",
    )


def _reloaded(bundle: execution.QueryBundle) -> execution.CompiledQuery:
    return execution.load_bundle(
        bundle.payload,
        expected_pin=bundle.pin,
        accepted_producer=bundle.producer,
        accepted_compatibility=bundle.compatibility,
    )


def _checks(root: Path, target: str) -> dict[str, Any]:
    emission = compile_sql(
        root,
        module="main.pietto",
        kind="check",
        name="q",
        dialect=target,
        emission_contract="contract.json",
    )
    document: dict[str, Any] = json.loads(emission.document)
    return document


def _rules(document: dict[str, Any], *kinds: str) -> dict[str, list[str]]:
    # A file's document has no status; one without its statements has errors instead.
    checks = document.get("checks")
    assert checks is not None, document
    return {c["name"]: c["roles"] for c in checks if c["kind"] in kinds}


@pytest.mark.parametrize("name", RELIED)
def test_a_project_query_names_the_keys_of_its_paths_and_measures(
    tmp_path: Path, name: str
) -> None:
    query, relied = RELIED[name]
    for target in world.TARGETS:
        document = _checks(_project(tmp_path, target, query), target)
        assert _rules(document, "unique") == relied, target


def _named(
    root: Path, capsys: pytest.CaptureFixture[str], text: str, *, alone: bool = True
) -> list[tuple[str, list[str]]]:
    """The rules that `q` of `text` relies on: a project, its lineage and, where it can stand
    `alone`, a file with its own name the same."""

    def told(*arguments: str) -> dict[str, Any]:
        capsys.readouterr()
        assert main([*arguments, "--format", "json"]) == 0
        document: dict[str, Any] = json.loads(capsys.readouterr().out)
        return document

    project = world.write_project(root / "shop", "postgres", {"main.pietto": text})
    file = str(project / "main.pietto")
    kinds = ("not_null", "unique")
    found = [_rules(_checks(project, "postgres"), *kinds)]
    if alone:
        selected = ("--dialect", "postgres", "--kind", "check", "--name", "q")
        found.append(_rules(told("emit-sql", file, *selected), *kinds))
    for read in [("--project", str(project)), (file,)][: len(found)]:
        relations = told("explain", "--lineage", *read)["relations"]
        (query,) = (relation for relation in relations if relation["name"] == "q")
        found.append({rule["rule"]: rule["proofs"] for rule in query["premises"]})
    first, *others = (list(rules.items()) for rules in found)
    assert others == [first] * len(others)
    return first


@pytest.mark.parametrize("name", RELIED)
def test_a_file_query_names_the_rules_that_a_project_and_the_lineage_name(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    query, relied = RELIED[name]
    named = _named(tmp_path, capsys, _text("postgres", query))
    keys = {rule: roles for rule, roles in named if not rule.endswith(".not_null")}
    assert keys == relied


@pytest.mark.parametrize("reverse", [False, True])
@pytest.mark.parametrize("merged", [False, True])
def test_each_set_contributes_its_own_proof_of_a_measure(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], reverse: bool, merged: bool
) -> None:
    """A line number determines a line in one set and a ship mode in the other."""
    number, mode = "(l.l_linenumber)", "(l.l_shipmode)"
    sets = (mode, number) if reverse else (number, mode)
    query = f"""    from orders
    let l = lineitem
    inner join l on l.l_orderkey == orders.o_orderkey
    group by grouping sets({", ".join(sets)})
    select:
        l.l_linenumber
        l.l_shipmode
        level = grouping_id(l.l_linenumber, l.l_shipmode)
        orders.order_total
"""
    if merged:
        query += "        orders.lines.line_quantity\n"
    text = _text("postgres", query).replace(
        "    line_key = unique(l_orderkey, l_linenumber)",
        "    line_key = unique(l_orderkey, l_linenumber)\n"
        "    by_mode = unique(l_orderkey, l_shipmode)",
    )
    named = _named(tmp_path, capsys, text)
    for key in (LINE, "lineitem.by_mode"):
        assert "measure" in dict(named)[key]


# The orders of each customer beside each order of the same customer
PEERS = """    from kept
    let peer = kept
    inner join peer on peer.buyer == kept.buyer
"""
GROUPED = "    group by peer.priority\n    select peer.priority"

# Reads of a measure whose rows a JOIN repeats: no text reads the key of its relation.
AGAIN = {
    "output": f"query q:\n{PEERS}{GROUPED}, kept.many\n",
    "having": f"query q:\n{PEERS}{GROUPED}\n    having kept.many > 1\n",
    "def": "def after(n: Int) -> Int: return n + 1\n\n"
    f"query q:\n{PEERS}{GROUPED}, more = after(kept.many)\n",
    "table": f"table found:\n{PEERS}{GROUPED}, kept.many\n\n"
    "query q:\n    from found\n    select priority, many\n",
    "block": "query q:\n    let found:\n"
    + "".join(f"    {line}\n" for line in f"{PEERS}{GROUPED}, kept.many".splitlines())
    + "    from found\n    select priority, many\n",
}


@pytest.mark.parametrize("name", AGAIN)
def test_a_query_names_the_fields_of_the_key_by_which_it_finds_rows_again(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    kept = """table kept:
    from orders
    where o_totalprice > 0
    select number = o_orderkey, buyer = o_custkey, priority = o_orderpriority

model kept:
    many = count()

"""
    text = world.schema("postgres") + plans.MODELS + kept + AGAIN[name]
    # A file takes no relation `let` here.
    named = _named(tmp_path, capsys, text, alone=name != "block")
    # UNIQUE lets rows without a number in, and no JOIN would find them again.
    assert ("orders.o_orderkey.not_null", ["read"]) in named
    assert (ORDER, ["measure"]) in named


def test_the_text_of_the_lineage_names_the_proof_of_a_path(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = tmp_path / "shop.pietto"
    source.write_text(_text("postgres", RELIED["both"][0]), encoding="utf-8")
    main(["explain", "--lineage", str(source)])
    assert "orders.order_key (fan_out, measure)" in capsys.readouterr().out


@pytest.mark.parametrize("name", ("m03", "m09"))
@pytest.mark.parametrize("target", world.TARGETS)
def test_a_bundle_carries_the_modules_of_the_models_that_its_query_reads(
    tmp_path: Path, target: str, name: str
) -> None:
    relation = {"m03": "orders", "m09": "lineitem"}[name]
    models = world.schema(target) + plans.MODELS + f"\nexport model {relation}\n"
    main_text = f'from "models.pietto" import model {relation}\n\nquery q:\n'
    files = {"main.pietto": main_text + RELIED[name][0], "models.pietto": models}
    contract = "models.pietto"
    root = world.write_project(tmp_path / "one", target, files, contract)
    query = _compiled(root, target)
    bundle = execution.export_bundle(query)
    modules = [item["path"] for item in json.loads(bundle.payload)["modules"]]
    assert modules == ["main.pietto", "models.pietto"]
    loaded = _reloaded(bundle)
    assert execution.export_bundle(loaded).payload == bundle.payload
    # A model that no import reaches is no part of the bundle or of the SQL.
    other = "shape Other:\n    id: Int\n    k = unique(id)\n\n"
    other += f"source others: Other = {world._LOCATORS[target].format('others')}\n\n"
    other += "model others:\n    other_count = count()\n"
    more = world.write_project(
        tmp_path / "two", target, files | {"another.pietto": other}, contract
    )
    again = _compiled(more, target)
    assert query.emission is not None and again.emission is not None
    assert json.loads(again.emission)["sql"] == json.loads(query.emission)["sql"]
    assert execution.export_bundle(again).payload == bundle.payload


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_recovery_refuses_a_plan_of_several_selects_before_the_workspace(
    tmp_path: Path, target: str
) -> None:
    # No workspace is there, and nothing listens on port 1.
    workspace = execution.WorkspaceRef(str(tmp_path / "absent"), "ws-" + "0" * 32)
    access: Any
    premise: Any
    if target == "postgres":
        access = execution.PostgresAccess("127.0.0.1", 1, "app", "reader", "unused")
        premise = execution.PostgresDeploymentPremise(schemas=("public", "pg_catalog"))
        route, space, role = "postgres_rows", "public", "reader"
    else:
        certificate = str(tmp_path / "ca.pem")
        reader = "reader@%"
        access = execution.MySQLAccess(
            "127.0.0.1", 1, "q", "reader", "unused", certificate, reader
        )
        premise = execution.MySQLDeploymentPremise(schemas=("q",))
        route, space, role = "mysql_rows", "q", reader

    def refusals(name: str, body: str) -> list[tuple[str, str | None]]:
        query = _compiled(_project(tmp_path / name, target, body), target)
        assert query.emission is not None
        sources = json.loads(query.emission)["request"]["contract"]["sources"]
        relations = [source["relation"]["name"] for source in sources]
        bundle = execution.export_bundle(query)
        given: Any = {
            "source_requirements": tuple(
                execution.R2SourceInput(
                    *(space, relation, "p", "1", "r1", space, "registry", "d"),
                    *((world.FIELDS[relation][0][0],), role, "immutable"),
                )
                for relation in relations
            ),
            "operation": execution.new_operation(),
            "route": route,
            "access": access,
            "premise": premise,
            "limits": execution.ExecutionLimits(),
        }
        found = []
        for call in (
            lambda: execution.save_recoverable(workspace, query, **given),
            lambda: execution.recover(
                workspace,
                job="job-" + "5" * 32,
                generation="gen-" + "6" * 32,
                checkpoint=None,
                query=query,
                expected_pin=bundle.pin,
                accepted_producer=bundle.producer,
                accepted_compatibility=bundle.compatibility,
                purpose="audit",
                seconds=1,
                **given,
            ),
        ):
            with pytest.raises(execution.RequestRejected) as refused:
                call()
            found.append((refused.value.failure.code, refused.value.failure.detail))
        return found

    for name in ("m03", "one_path_measure", "basket"):
        assert refusals(name, plans.PAIRS[name][0]) == [REFUSED] * 2, name
    # A plan of one SELECT is judged as the query with JOINs is.
    assert REFUSED not in refusals("dimension_key", RELIED["dimension_key"][0])
