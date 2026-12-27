"""The public emission document: shapes, contract and premise shapes, provenance and scans."""

from __future__ import annotations

from collections import Counter
import json
import re
from typing import Any, cast

from _pietto_sql_emission import _need, encoded
from _pietto_sql_mysql_plans import (
    joins_many,
    joins_no_tests,
    keeps_doubles,
    looks_none_up,
    plans_again,
    stores_tests,
)


def _keys(value, keys):
    _need(type(value) is dict and set(value) == set(keys))


def _measures(value):
    """The member `measures` (docs/spec/project-cli-json-v2.md) of a direct plan."""

    def names(value):
        return type(value) is list and all(type(name) is str and name for name in value)

    def relation(value):
        _keys(value, ("module", "kind", "name"))
        _need(value["kind"] in {"source", "table", "query"})

    _keys(value, ("plan", "group_keys", "branches", "outputs", "totals"))
    _need(value["plan"] == "direct" and value["totals"] == [])
    _need(names(value["group_keys"]))
    [branch] = value["branches"]
    _keys(
        branch,
        ("branch", "strategy", "anchor", "grain_key", "joins", "reverse")
        + ("covers_groups",),
    )
    _need((branch["branch"], branch["strategy"]) == (0, "direct"))
    _need(branch["grain_key"] is None and branch["reverse"] == [])
    _keys(branch["anchor"], ("binding", "path", "relation"))
    relation(branch["anchor"]["relation"])
    for join in branch["joins"]:
        _keys(join, ("from", "path", "cardinality", "key"))
        _need(names(join["path"]) and join["cardinality"] in {"one", "many"})
        if join["key"] is not None:
            _keys(join["key"], ("name", "fields"))
            _need(join["cardinality"] == "one" and names(join["key"]["fields"]))
    _need(type(value["outputs"]) is list and bool(value["outputs"]))
    for output in value["outputs"]:
        _keys(
            output,
            ("output", "member", "read", "branch", "aggregate", "empty", "additive")
            + ("overlap_keys",),
        )
        _keys(output["member"], ("module", "model", "name"))
        _need(output["branch"] == 0 and output["empty"] in {None, "0", "false", "true"})
        _need(names(output["overlap_keys"]))
        _need(set(output["overlap_keys"]) <= set(value["group_keys"]))
        _need(output["additive"] is (output["overlap_keys"] == []))


def _ordinal(value):
    return type(value) is int and value >= 0


def _pairs(items):
    value = {}
    for key, item in items:
        _need(key not in value, "duplicate public field")
        value[key] = item
    return value


def _location(value):
    if value is None:
        return
    _keys(value, ("path", "line", "column", "end_line", "end_column"))
    _need(value["path"] is None or type(value["path"]) is str)
    for key in ("line", "column", "end_line", "end_column"):
        _need(value[key] is None or (type(value[key]) is int and value[key] >= 1))


def _reference(value):
    _keys(value, ("kind", "position"))
    _need(type(value["kind"]) is str and _ordinal(value["position"]))


def _records(value) -> list[dict[str, Any]]:
    _need(type(value) is list and all(type(item) is dict for item in value))
    return cast(list[dict[str, Any]], value)


def _premise_shape(premise, enclosing=None):
    _keys(premise, ("key", "scope", "value"))
    local = {
        "row_domain_matches",
        "read_only_object",
        "row_security",
        "value_domain",
        "encoding",
        "collation",
        "padding",
        "comparison_prefix_bytes",
    }
    statement = {
        "session_sql_mode",
        "session_time_zone",
        "client_encoding",
        "identifier_case",
        "parameter_protocol",
        "operator_environment",
        "resource_limits",
    }
    key, scope, value = premise["key"], premise["scope"], premise["value"]
    _need(type(key) is str and key in local | statement)
    if scope == "source":
        _need(enclosing is not None)
        scope = {"kind": "source", "selector": enclosing}
    if scope != "statement":
        _need(type(scope) is dict and scope.get("kind") in {"source", "expression"})
        _keys(
            scope,
            ("kind", "selector")
            if scope["kind"] == "source"
            else ("kind", "source", "site", "context"),
        )
        selector = cast(
            dict[str, Any],
            scope["selector"] if scope["kind"] == "source" else scope["source"],
        )
        _keys(selector, ("module", "kind", "name"))
        _need(
            selector["kind"] == "source"
            and all(
                type(selector[k]) is str and selector[k] for k in ("module", "name")
            )
        )
        if scope["kind"] == "expression":
            _reference(scope["site"])
            _reference(scope["context"])
            _need(key not in {"row_domain_matches", "read_only_object"})
    _need((key in statement) == (scope == "statement"))
    if key in {"row_domain_matches", "read_only_object"}:
        _need(type(value) is bool)
    elif key == "comparison_prefix_bytes":
        _need(_ordinal(value) and value > 0)
    elif key == "resource_limits":
        _need(
            type(value) is dict
            and bool(value)
            and not set(value)
            - {"sql_bytes", "artifact_bytes", "nodes", "parameters", "columns"}
            and all(_ordinal(v) for v in value.values())
        )
    elif key == "value_domain":
        _need(type(value) is dict and type(value.get("kind")) is str)
        value = cast(dict[str, Any], value)
        keys = {
            "int_range": {"kind", "min", "max"},
            "bool01": {"kind"},
            "text": {"kind", "max_characters", "encoding", "collation", "padding"},
            "decimal": {"kind", "precision", "scale"},
            "timestamp": {"kind"},
            "uuid": {"kind", "encoding"},
            "finite_float": {"kind", "format"},
            "date": {"kind"},
        }
        _need(value["kind"] in keys)
        _keys(value, keys[value["kind"]])
        _need(
            all(
                _ordinal(v)
                if k in {"precision", "scale", "max_characters"}
                else type(v) is str
                for k, v in value.items()
            )
        )
    else:
        _need(type(value) is str and bool(value))
    return key, json.dumps(scope, sort_keys=True), json.dumps(value, sort_keys=True)


def _contract_shape(contract):
    """Independent input-document schema checks, without selector resolution."""
    _keys(contract, ("format", "target", "sources", "environment"))
    selectors = set()
    premises = []
    storage_keys = {
        kind: {"kind"}
        for kind in (
            "pg_int2",
            "pg_int4",
            "pg_int8",
            "pg_bool",
            "pg_text",
            "pg_uuid",
            "pg_bytea",
            "pg_json",
            "pg_jsonb",
            "pg_float8",
            "my_smallint",
            "my_int",
            "my_bigint",
            "my_bool01",
            "my_uuid_bytes",
            "my_blob",
            "my_json",
            "my_double",
            "pg_date",
            "my_date",
        )
    }
    storage_keys.update(
        {
            "pg_numeric": {"kind", "precision", "scale"},
            "my_decimal": {"kind", "precision", "scale"},
            "my_varchar": {"kind", "length"},
            "my_varbinary": {"kind", "length"},
            "pg_timestamp": {"kind", "fractional_seconds"},
            "my_datetime": {"kind", "fractional_seconds"},
        }
    )
    domain_keys = {
        "int_range": {"kind", "min", "max"},
        "bool01": {"kind"},
        "text": {"kind", "max_characters", "encoding", "collation", "padding"},
        "decimal": {"kind", "precision", "scale"},
        "timestamp": {"kind"},
        "uuid": {"kind", "encoding"},
        "finite_float": {"kind", "format"},
        "date": {"kind"},
        "bytes": {"kind"},
        "json": {"kind"},
    }
    for source in _records(contract["sources"]):
        _keys(source, ("selector", "relation", "scan", "fields", "premises"))
        _keys(source["selector"], ("module", "kind", "name"))
        _need(
            source["selector"]["kind"] == "source"
            and all(
                type(source["selector"][k]) is str and source["selector"][k]
                for k in ("module", "name")
            )
        )
        selector = json.dumps(source["selector"], sort_keys=True)
        _need(selector not in selectors)
        selectors.add(selector)
        _keys(source["relation"], ("namespace", "name"))
        _need(
            source["scan"] == "relation_rows"
            and all(type(v) is str and v for v in source["relation"].values())
        )
        ordinals, columns = set(), set()
        for field in _records(source["fields"]):
            _keys(field, ("ordinal", "name", "column", "representation"))
            _need(
                _ordinal(field["ordinal"])
                and field["ordinal"] not in ordinals
                and type(field["name"]) is str
                and field["name"]
                and type(field["column"]) is str
                and field["column"]
                and field["column"] not in columns
            )
            ordinals.add(field["ordinal"])
            columns.add(field["column"])
            representation = field["representation"]
            _keys(representation, ("storage", "nullable", "domain"))
            _need(
                type(representation["nullable"]) is bool
                or representation["nullable"] == "unknown"
            )
            for part, kinds in (("storage", storage_keys), ("domain", domain_keys)):
                value = representation[part]
                _need(
                    type(value) is dict
                    and type(value.get("kind")) is str
                    and value["kind"] in kinds
                )
                _keys(value, kinds[value["kind"]])
                for key, scalar in value.items():
                    _need(
                        (
                            _ordinal(scalar)
                            if key
                            in {
                                "precision",
                                "scale",
                                "length",
                                "max_characters",
                                "fractional_seconds",
                            }
                            else type(scalar) is str
                        )
                    )
        for premise in _records(source["premises"]):
            premises.append(_premise_shape(premise, source["selector"]))
    for premise in _records(contract["environment"]):
        premises.append(_premise_shape(premise))
    declared = {}
    for key, scope, value in premises:
        _need((key, scope) not in declared or declared[key, scope] == value)
        declared[key, scope] = value


def _field_compatibility(representation, family):
    """One source-field logical/storage/domain/NULL law shared by both decode routes."""
    _keys(representation, ("storage", "nullable", "domain"))
    _need(
        type(representation["nullable"]) is bool
        or representation["nullable"] == "unknown",
        "unsupported NULL posture",
    )
    storage, domain = representation["storage"], representation["domain"]
    widths = {
        "pg_int2": 16,
        "pg_int4": 32,
        "pg_int8": 64,
        "my_smallint": 16,
        "my_int": 32,
        "my_bigint": 64,
    }
    tags = {
        **dict.fromkeys(widths, "Int"),
        "pg_bool": "Bool",
        "my_bool01": "Bool",
        "pg_text": "Text",
        "my_varchar": "Text",
        "pg_numeric": "Decimal",
        "my_decimal": "Decimal",
        "pg_float8": "Float",
        "my_double": "Float",
        "pg_timestamp": "Timestamp",
        "my_datetime": "Timestamp",
        "pg_uuid": "UUID",
        "my_uuid_bytes": "UUID",
        "pg_bytea": "Bytes",
        "pg_json": "Json",
        "pg_jsonb": "Json",
        "my_blob": "Bytes",
        "my_varbinary": "Bytes",
        "my_json": "Json",
        "pg_date": "Date",
        "my_date": "Date",
    }
    kind = storage["kind"]
    _need(
        kind in tags and kind.startswith("pg_" if family == "postgres" else "my_"),
        "unsupported physical source storage",
    )
    tag = tags[kind]
    _need(
        domain["kind"]
        == {
            "Int": "int_range",
            "Bool": "bool01",
            "Text": "text",
            "Decimal": "decimal",
            "Float": "finite_float",
            "Timestamp": "timestamp",
            "UUID": "uuid",
            "Bytes": "bytes",
            "Json": "json",
            "Date": "date",
        }[tag],
        "physical storage and value domain disagree",
    )
    parameters = None
    if tag == "Int":
        limit = 1 << (widths[kind] - 1)
        bounds = []
        for key in ("min", "max"):
            spelling = domain[key]
            _need(
                type(spelling) is str
                and re.fullmatch(r"-?(0|[1-9][0-9]*)", spelling) is not None,
                "noncanonical declared range",
            )
            bound = int(spelling)
            _need(-limit <= bound < limit, "declared range outside signed storage")
            bounds.append(bound)
        _need(bounds[0] <= bounds[1], "empty declared range")
    elif tag == "Text":
        _need(
            domain["encoding"] == ("UTF8" if family == "postgres" else "utf8mb4")
            and domain["collation"]
            == ("C" if family == "postgres" else "utf8mb4_0900_bin")
            and domain["padding"] == "NO PAD",
            "unsupported text domain",
        )
        _need(
            _ordinal(domain["max_characters"]) and domain["max_characters"] > 0,
            "empty declared text length",
        )
        _need(
            kind != "my_varchar"
            or (
                _ordinal(storage["length"])
                and domain["max_characters"] <= storage["length"]
            ),
            "declared text length outside storage",
        )
    elif tag == "Decimal":
        parameters = {k: domain[k] for k in ("precision", "scale")}
        _need(
            all(_ordinal(v) for v in parameters.values())
            and 1 <= parameters["precision"] <= 65
            and 0 <= parameters["scale"] <= parameters["precision"]
            and (family == "postgres" or parameters["scale"] <= 30),
            "unsupported decimal precision or scale",
        )
        _need(
            all(storage[k] == parameters[k] for k in parameters),
            "decimal storage and value domain disagree",
        )
    elif tag == "Float":
        _need(domain["format"] == "binary64", "unsupported float format")
    elif tag == "Timestamp":
        _need(
            storage
            == {
                "kind": "pg_timestamp" if family == "postgres" else "my_datetime",
                "fractional_seconds": 6,
            },
            "unsupported timestamp storage",
        )
    elif kind == "my_varbinary":
        _need(
            type(storage["length"]) is int and 1 <= storage["length"] <= 65535,
            "unsupported varbinary width",
        )
    elif tag == "UUID":
        _need(
            storage == {"kind": "pg_uuid" if family == "postgres" else "my_uuid_bytes"}
            and domain["encoding"] == "standard_bytes",
            "unsupported uuid storage",
        )
    return {"kind": "builtin", "name": tag, "parameters": parameters}


def _temporal_carrier(realization, family):
    """One exactly ordered Timestamp or Date carrier of its reviewed storage."""
    if realization["tag"] == "Timestamp":
        return realization["domain"] == {"kind": "timestamp"} and realization[
            "storage"
        ] == {
            "kind": "pg_timestamp" if family == "postgres" else "my_datetime",
            "fractional_seconds": 6,
        }
    return (
        realization["tag"] == "Date"
        and realization["domain"] == {"kind": "date"}
        and realization["storage"]
        == {"kind": "pg_date" if family == "postgres" else "my_date"}
    )


def _public_premises(contract):
    return [
        *contract["environment"],
        *[p for source in contract["sources"] for p in source["premises"]],
    ]


def _identifier_token(text, family, role):
    quote = '"' if family == "postgres" else "`"
    _need(
        re.fullmatch(
            re.escape(quote)
            + "(?:"
            + re.escape(quote * 2)
            + "|[^"
            + re.escape(quote)
            + "])*"
            + re.escape(quote),
            text,
        )
        is not None
    )
    value = text[1:-1].replace(quote * 2, quote)
    _need(bool(value) and "\0" not in value, "unrepresentable identifier")
    if family == "postgres":
        _need(len(value.encode("utf-8")) <= 63, "identifier byte limit")
    else:
        _need(
            len(value) <= (256 if role == "label" else 64), "identifier character limit"
        )
        _need(all(ord(char) <= 0xFFFF for char in value))
        _need(role == "label" or not value.endswith(" "))
        if role in {"namespace", "relation"}:
            _need(not any(char in value for char in (".", "/", "\\")))
    return value


def _text_token(token, family):
    """The value of one Text literal: between quotes as it is where every character is an
    ASCII letter, a digit, a space or one of `_-.,/+()&#=`, and else escaped as a whole.
    MySQL compares two literals of a statement under the connection's collation, so one that
    another can equal there, in the case of a letter or by a space at its end, is binary."""
    plain = "[A-Za-z0-9 _.,/+()&#=-]*"
    quoted = re.fullmatch(f"(_binary)?'({plain})'", token)
    if quoted is not None:
        twins = family == "mysql" and re.search("[A-Za-z]| $", quoted[2]) is not None
        _need((quoted[1] is not None) == twins, "a plain Text literal")
        return quoted[2]
    if family == "postgres":
        _need(re.fullmatch(r"E'(?:\\[0-3][0-7]{2})*'", token) is not None)
        value = bytes(
            int(token[i + 1 : i + 4], 8) for i in range(2, len(token) - 1, 4)
        ).decode()
    else:
        _need(re.fullmatch(r"X'(?:[0-9a-f]{2})*'", token) is not None)
        value = bytes.fromhex(token[2:-1]).decode()
    _need(re.fullmatch(plain, value) is None, "an escaped Text literal needs it")
    return value


def _without_value_spaces(document):
    """The document as it were if MySQL never confused two bound values.

    MySQL parses a CTE again for each read of it but the first, and a `?` of such a
    copy has its offset from the `(` of the CTE's body. In a condition that it pushes
    into a derived table, it takes each `?` for the first value that has the offset of
    that `?`, or a copy with it. So a `value_space` token moves a `?` on from where an
    earlier value would be found, by no more than it takes.
    """
    sql = document["sql"].encode()
    ranges = _records(document["ranges"])
    tokens = [item for item in ranges if item["kind"] != "expression_range"]
    words = [sql[item["start"] : item["end"]] for item in tokens]
    body: bytes | None = None
    bodies, opened, reads = [], {}, []
    for at, (token, word) in enumerate(zip(tokens, words, strict=True)):
        if token["role"] == "cte_name":
            body = word
        elif token["role"] == "cte_body_open":
            opened[body] = token["end"] - 1
        elif token["role"] == "with_body":
            body = None
        elif word in opened and (
            words[at - 1].endswith((b"FROM ", b"JOIN "))
            or words[at - 1].endswith(b"(")
            and words[at + 1] == b" AS "
        ):
            reads.append((body, word))
        bodies.append(body)
    parsed: Counter[bytes | None] = Counter({None: 1})
    for reader, name in reversed(reads):
        if reader != name:
            parsed[name] += parsed[reader]
    taken: set[int] = set()
    spaces = []
    for before, token, word, body in zip([None, *tokens], tokens, words, bodies):
        if token["role"] == "value_space":
            _need(token["kind"] == "syntax" and not word.strip(b" "))
            spaces.append((token["start"], len(word)))
        _need(before is None or before["role"] != "value_space" or word == b"?")
        if token["kind"] != "parameter":
            continue
        width = 0
        if before is not None and before["role"] == "value_space":
            _need(before["subject"] == token["subject"])
            width = spaces[-1][1]
        if parsed[body] > 1:
            place = token["start"] - opened[body]
            _need(place not in taken, "one bound value read for another")
            _need(taken.issuperset(range(place - width, place)), "a needless space")
            taken.add(place)
        else:
            _need(not width, "a needless space")
        taken.add(token["start"])
    if not spaces:
        return document

    return _cut(document, spaces)


def mysql_hint(
    *,
    windows=False,
    sets=False,
    again=False,
    stored=False,
    doubled=False,
    unjoined=False,
    many=0,
    batched=False,
):
    """The text that every MySQL statement holds once.

    It pins two optimizer switches that Pietto needs on for its rows to be correct,
    whatever the session set. A statement with an INTERSECT or EXCEPT (`sets`) also
    turns the hashed set operations off, with which it can fail by chance, one for
    which MySQL may plan a table again for each row (`again`) the intersections of
    indexes, with which it then loses rows, one of which MySQL may read one stored test
    for another (`stored`) the storing of subqueries, with which it can take the second
    for true, one with tests of several tables (`doubled`) the removal of
    duplicates by places, with which it can return rows twice, where it also sets the
    default search depth, below which MySQL does that all the same, one for which that
    would make it plan too many tables at once (`unjoined`) the joins that answer tests,
    one that may look a None up (`batched`) the batches in which it finds one, and one
    with a window that adds DOUBLE values (`windows`) sets the variable under which their
    sum or average is not kept by subtraction. One that joins many stored relations has
    MySQL try fewer of their orders, to the depth `many`, to save planning time. It also
    turns semijoins off: at such a depth a view with an EXISTS or an IN would return rows
    twice. It turns hash joins off too, as one run of the test could keep the last
    row of the previous run.
    """
    hashed = ",hash_set_operations=off" if sets else ""
    alone = ",index_merge_intersection=off" if again else ""
    apart = ",materialization=off" if stored else ""
    exact = " SET_VAR(windowing_use_high_precision=ON)" if windows else ""
    single = ",duplicateweedout=off" if doubled else ""
    none = ",batched_key_access=off" if batched else ""
    joins = ",semijoin=off" if unjoined or many and not doubled else ""
    hashes = ",block_nested_loop=off" if many and not doubled else ""
    tests = f"{apart}{single}{none}{joins}{hashes}"
    switches = f"derived_merge=on,firstmatch=on{hashed}{alone}{tests}"
    depth = 62 if doubled else many
    order = f" SET_VAR(optimizer_search_depth={depth})" if depth else ""
    return f"/*+ SET_VAR(optimizer_switch='{switches}'){exact}{order} */"


MYSQL_HINT = mysql_hint()


def without_alias_digest(sql: str) -> str:
    """The SQL with each `__pietto_input<n>` of MySQL without the digest that makes it one
    which no view of another statement has."""
    return re.sub(r"(__pietto_input\d+)_[0-9a-f]{8}", r"\1", sql)


def _without_hint(document):
    """The document without the hint of its statement's own `SELECT`.

    MySQL reads the switches of a statement only from the hint after that `SELECT`,
    not from one in a CTE's body.
    """
    sql = document["sql"].encode()
    tokens = [
        item
        for item in _records(document["ranges"])
        if item["kind"] != "expression_range"
    ]
    words = [sql[item["start"] : item["end"]].decode() for item in tokens]
    start = 0
    for at, item in enumerate(tokens):
        if item["role"] == "with_body":
            start = at
    _need("SELECT " in words[start:], "a MySQL statement without a SELECT")
    at = words.index("SELECT ", start) + 1
    hints = [i for i, item in enumerate(tokens) if item["role"] == "statement_hint"]
    totals = any(
        item["subject"]["kind"] == "window"
        and (item["role"] == "total_guard_open" or word == "AVG(")
        for item, word in zip(tokens, words, strict=True)
    )
    sets = any(
        item["role"] == "set_operator" and word.split()[0] in {"INTERSECT", "EXCEPT"}
        for item, word in zip(tokens, words, strict=True)
    )
    unjoined = joins_no_tests(document["sql"])
    plain = mysql_hint(
        windows=totals,
        sets=sets,
        again=plans_again(document["sql"]),
        stored=stores_tests(document["sql"]),
        doubled=not unjoined and keeps_doubles(document["sql"]),
        unjoined=unjoined,
        many=joins_many(document["sql"]),
        batched=looks_none_up(document["sql"]),
    )
    _need(hints == [at] and words[at] == plain + " ", "wrong MySQL statement hint")
    before, hint = tokens[at - 1 : at + 1]
    place = {"role": "select", "start": 0, "end": 0}
    _need(
        encoded({**hint, **place}) == encoded({**before, **place}),
        "wrong MySQL statement hint",
    )
    return _cut(document, [(hint["start"], hint["end"] - hint["start"])])


def _cut(document, spans):
    """The document without the syntax tokens at `spans`, in order of their place."""
    starts = {at for at, _ in spans}

    def moved(item):
        start, end = (
            item[key] - sum(width for at, width in spans if at < item[key])
            for key in ("start", "end")
        )
        return {**item, "start": start, "end": end}

    sql = document["sql"].encode()
    for at, width in reversed(spans):
        sql = sql[:at] + sql[at + width :]
    return {
        **document,
        "sql": sql.decode(),
        "ranges": [
            moved(item)
            for item in _records(document["ranges"])
            if item["kind"] != "syntax" or item["start"] not in starts
        ],
        "parameter_uses": [
            {**use, "range": moved(use["range"])}
            for use in _records(document["parameter_uses"])
        ],
    }


def _scan_definitions(document, occurrences):
    """Pair every emitted scan occurrence with the definition it names.

    Scan-naming tokens appear in exact emission order, which is also the order the
    reconciled occurrences were read in, so the pairing is positional and checked:
    one definition may never name two declared sources, and the counts must agree.
    """
    # The FULL grammar checks the repeated RIGHT arm token for token, and a copy of
    # a CTE's SQL repeats that CTE's tokens. Their physical references repeat the
    # same logical scan occurrences.
    naming = []
    repeated = False
    copy = None
    joined = False
    for interval in sorted(
        _records(document["ranges"]), key=lambda item: (item["start"], item["end"])
    ):
        role = interval.get("role")
        if copy is not None:
            if role == "copy_close" and interval["subject"] == copy:
                copy = None
        elif role == "copy_open":
            copy = interval["subject"]
        elif role == "full_union":
            _need(not repeated)
            repeated = True
        elif role == "full_orphan":
            _need(repeated)
            repeated = False
        elif role in {"asof_union", "asof_bound_open"}:
            # The window reads the joined source once, for its latest-row test.
            joined = role == "asof_union"
        elif joined and role == "asof_namespace":
            naming.append(interval["subject"])
        elif not repeated and role in {
            "namespace",
            "join_namespace",
            "set_namespace",
            "exists_namespace",
        }:
            naming.append(interval["subject"])
    _need(not repeated and copy is None)
    _need(len(naming) == len(occurrences), "scan occurrence and relation counts")
    paired, selectors = [], {}
    for subject, (description, _) in zip(naming, occurrences, strict=True):
        _reference(subject)
        _need(subject["kind"] == "definition", "scan definition kind")
        key = subject["position"]
        selector = _selector_key(description)
        _need(
            selectors.setdefault(key, selector) == selector,
            "one definition cannot scan two declared sources",
        )
        paired.append((key, description))
    return paired


def _source_descriptors(document, reached):
    """Definition subjects that declare a physical source descriptor.

    A source definition publishes its own descriptor; a named producer does not.
    The admitted count is fixed independently by the reconciled scan occurrences,
    so neither an invented nor a dropped descriptor is accepted, and two distinct
    sources may not share one declaration site.
    """
    descriptors, causes = set(), []
    for interval in _records(document["ranges"]):
        subject = interval["subject"]
        _reference(subject)
        if subject["kind"] != "definition":
            continue
        if [o.get("role") for o in _records(interval["origins"])] != [
            "definition",
            "source_descriptor",
        ]:
            continue
        if subject["position"] in descriptors:
            continue
        descriptors.add(subject["position"])
        origin = cast(dict[str, Any], interval["origins"][1])
        causes.append(
            tuple(
                sorted(
                    (source["path"], _ordinal_location(source["location"]))
                    for source in _records(origin["sources"])
                    if source["kind"] == "authored_cause"
                )
            )
        )
    _need(len(descriptors) == len(reached), "declared source descriptor count")
    _need(len(set(causes)) == len(causes), "repeated source declaration site")
    return descriptors


def _ordinal_location(location):
    _need(location is not None)
    return (
        location["line"],
        location["column"],
        location["end_line"],
        location["end_column"],
    )


def _range_provenance(document):
    """Range provenance with the source descriptors fixed by the real scans."""
    contract = document["request"]["contract"]
    premises = _public_premises(contract)
    occurrences, _ = _scan_occurrences(
        document, contract, premises, document["target"]["family"]
    )
    reached = {_selector_key(description) for description, _ in occurrences}
    return _named_range_provenance(document, _source_descriptors(document, reached))


def _selector_key(description):
    selector = description["selector"]
    return selector["module"], selector["kind"], selector["name"]


# A node copied by relationship predicate expansion, row normalization or an
# ANY generator publishes its authored sources in place of an authored cause.
# The expansion leads the origin's sources and its first source is the copy's
# authored site in the owner: the call, the normalized expression or the ANY.
EXPANSION_SITES = {
    "relationship_predicate_call",
    "relationship_predicate_generated_call",
    "normalized_expression",
    "existence_generator_expansion",
    "existence_value_expansion",
}
EXPANSIONS = EXPANSION_SITES | {
    "relationship_predicate_body",
    "relationship_predicate_argument",
    "relationship_predicate_generated_argument",
}


def _cause_location(origin):
    """The authored cause, or the authored site of a validated expansion."""
    sources = origin["sources"]
    return next(
        (s["location"] for s in sources if s["kind"] == "authored_cause"),
        sources[0]["location"],
    )


# S6: the EXISTS read an `any` value expands into is caused by that `any`
# call, not by an authored clause: its own read tokens and its block use only.
EXISTENCE_EXPANSION = "existence_value_expansion"
EXISTENCE_EXPANSION_ROLES = {
    "expression": frozenset(
        {
            "exists_open",
            "exists_select",
            "exists_sentinel",
            "exists_from",
            "exists_where",
            "exists_close",
            "exists",
        }
    ),
    "expression_block_use": frozenset({"exists_alias", "exists_scope"}),
}
# S6: a JOIN-prefix `any` becomes one hidden SEMI/ANTI JOIN, caused by that
# `any` expansion: every subject with a range inside that JOIN's own CTE.
GENERATOR_EXPANSION = "existence_generator_expansion"


def _hidden_membership_subjects(document):
    """Subjects of each membership JOIN CTE no authored JOIN clause causes."""
    intervals = sorted(
        _records(document["ranges"]), key=lambda item: (item["start"], item["end"])
    )
    found = set()
    for opening in intervals:
        if opening.get("role") != "membership_open":
            continue
        join = opening["subject"]
        names = [
            i for i in intervals if i["role"] == "cte_name" and i["subject"] == join
        ]
        closes = [
            i
            for i in intervals
            if i["role"] == "cte_body_close" and i["subject"] == join
        ]
        if len(names) != 1 or len(closes) != 1:
            continue
        start, end = names[0]["start"], closes[0]["end"]
        found.update(
            (i["subject"]["kind"], i["subject"]["position"])
            for i in intervals
            if start <= i["start"] and i["end"] <= end
        )
    return found


def _named_range_provenance(document, descriptors):
    modules = {source["module"] for source in document["request"]["sources"]}
    subjects, positions = {}, {}
    hidden = _hidden_membership_subjects(document)
    roles = {
        "selected_plan": ["selected_owner"],
        "definition": ["definition"],
        "source_port": ["source_port"],
        "result_port": ["result_port"],
        "input_use": ["input_use"],
        "input_port": ["input_port"],
        "projection": ["projection"],
        # A SELECT export is both a stage export and an export; a SET-owned
        # export has no SELECT stage behind it.
        "export": (["stage_export", "export"], ["stage_export"]),
        "expression": ["expression"],
        "literal_site": ["literal_site"],
        # Slice6 stage bodies own their own generated scope, carried stage ports
        # and filter root; each one still declares exactly its own origin role.
        "select_block": ["select_block"],
        "stage_port": ["stage_port"],
        "filter": ["filter"],
        # Slice8 aggregation stages own their determinants and occurrences.
        "aggregation": ["aggregation"],
        "group_key": ["group_key"],
        "aggregate": ["aggregate"],
        "aggregate_projection": ["aggregate_projection"],
        # Slice9 window stages own their own occurrence and its policy.
        "window": ["window"],
        "window_policy": ["window_policy"],
        # Slice7 JOIN units own their own occurrence, inputs, ports and tail.
        "join": ["join"],
        "join_input": ["join_input"],
        "join_port": ["join_port"],
        "join_tail": ["join_tail"],
        "relationship_match": ["relationship_match"],
        # Slice10 result boundaries own their own boundary, quotient, ORDER
        # occurrence/items and static LIMIT.
        "result_boundary": ["result_boundary"],
        "distinct": ["distinct"],
        "relation_order": ["relation_order"],
        "order_item": ["order_item"],
        "result_limit": ["result_limit"],
        # Slice11 SET units own their body, each operand use and each input, and a
        # MySQL derived table each column it reads.
        "set_body": ["set_body"],
        "set_operand": ["set_operand"],
        "set_input": ["set_input"],
        "set_column": ["set_column"],
        # Phase70 VALUES units own their body and each declared column.
        "values_body": ["values_body"],
        "values_column": ["values_column"],
        # Phase70: one expression block use per relation read.
        "expression_block_use": ["expression_block_use"],
        # Phase70 S10: one capture record per capture line.
        "capture": ["capture"],
        # Phase71 S08: one record per Collect read.
        "collect": ["collect"],
        "unnest": ["unnest"],
    }
    associations = {
        "authored_cause",
        "expression_body",
        "field_declaration",
        "type_reference",
        "referenced_declaration",
        "import_item",
        "export_item",
        "source_connector",
        # Slice9 window provenance associates an effective occurrence with its
        # authored one, each component with the occurrence that authored or
        # inherited it, and a named use with its declaration.
        "effective_to_authored_window",
        "authored_or_inherited_window_component",
        "named_window_declaration",
        *EXPANSIONS,
    }
    for interval in _records(document["ranges"]):
        expansion = interval.get("role") in EXISTENCE_EXPANSION_ROLES.get(
            interval["subject"]["kind"], ()
        )
        generated = (
            interval["subject"]["kind"],
            interval["subject"]["position"],
        ) in hidden
        _reference(interval["subject"])
        key = interval["subject"]["kind"], interval["subject"]["position"]
        origins = _records(interval["origins"])
        expected = (
            ["definition", "source_descriptor"]
            if key[0] == "definition" and key[1] in descriptors
            else roles.get(key[0])
        )
        alternatives = expected if type(expected) is tuple else (expected,)
        _need(
            expected is not None and [o.get("role") for o in origins] in alternatives,
            "range origin roles",
        )
        _need(
            key not in subjects or subjects[key] == origins,
            "inconsistent repeated-subject provenance",
        )
        subjects[key] = origins
        previous = -1
        for origin in origins:
            _keys(origin, ("position", "role", "sources"))
            _need(_ordinal(origin["position"]) and origin["position"] > previous)
            previous = origin["position"]
            _need(
                origin["position"] not in positions
                or positions[origin["position"]] == key,
                "foreign origin subject",
            )
            positions[origin["position"]] = key
            kinds = []
            for source in _records(origin["sources"]):
                _keys(source, ("path", "kind", "location"))
                # S6: a lone existence expansion causes only the EXISTS read an
                # `any` value expands into (its read tokens and block use) or a
                # subject inside the hidden SEMI/ANTI JOIN of a JOIN-prefix `any`.
                misplaced = len(origin["sources"]) == 1 and (
                    source["kind"] == EXISTENCE_EXPANSION
                    and not expansion
                    or source["kind"] == GENERATOR_EXPANSION
                    and not generated
                )
                _need(
                    source["path"] in modules
                    and source["kind"] in associations
                    and not misplaced,
                    "range origin module or association",
                )
                _location(source["location"])
                location = source["location"]
                if location is None:
                    raise ValueError("missing origin location")
                _need(location["path"] == source["path"])
                _need(
                    all(
                        type(location[k]) is int
                        for k in ("line", "column", "end_line", "end_column")
                    )
                )
                _need(
                    (location["line"], location["column"])
                    <= (location["end_line"], location["end_column"])
                )
                kinds.append(source["kind"])
            # Exactly one authored cause, or else a copy's leading expansion.
            expanded = [kind for kind in kinds if kind in EXPANSIONS]
            having_bridge = (
                kinds.count("authored_cause") == 1
                and bool(expanded)
                and all(kind == "normalized_expression" for kind in expanded)
                and document["target"]["family"] == "postgres"
                and any(item["role"] == "satisfying" for item in document["ranges"])
            )
            _need(
                having_bridge
                or kinds.count("authored_cause") + bool(expanded) == 1
                and kinds[: len(expanded)] == expanded
                and (not expanded or expanded[0] in EXPANSION_SITES),
                "missing authored range cause",
            )
    return subjects


def _declared_sources(contract, premises):
    """Each declared source with its source-scoped premise positions, in order:
    `"source"` in its own premises, or a `{"kind": "source"}` scope selecting it."""
    result = []
    base = len(contract["environment"])
    for source in contract["sources"]:
        selected = {"kind": "source", "selector": source["selector"]}
        own = range(base, base + len(source["premises"]))
        positions = [
            i
            for i, p in enumerate(premises)
            if p["scope"] == selected or (i in own and p["scope"] == "source")
        ]
        result.append((source, positions))
        base += len(source["premises"])
    return result


def _statement_premises(premises, family):
    statements = [i for i, p in enumerate(premises) if p["scope"] == "statement"]
    for key, expected in (
        ("operator_environment", "builtin_only"),
        ("client_encoding", "UTF8" if family == "postgres" else "utf8mb4"),
    ):
        found = [premises[i]["value"] for i in statements if premises[i]["key"] == key]
        _need(bool(found) and all(value == expected for value in found))
    return statements


def _scan_occurrences(document, contract, premises, family):
    """One record per emitted physical scan occurrence, in requirement order.

    One declared source may legitimately be scanned by several uses, so these are
    occurrences, not sources: they are never deduplicated by selector, relation
    spelling or premise closure. A named CTE reference is not a scan occurrence and
    contributes no record here.
    """
    statements = _statement_premises(premises, family)
    declared = _declared_sources(contract, premises)
    occurrences = []
    for requirement in document["requirements"]:
        if requirement.get("denominator") != "generated" or (
            requirement.get("kind") != "qualified_scan"
        ):
            continue
        candidates = [
            (source, positions)
            for source, positions in declared
            if requirement["premises"] == sorted([*statements, *positions])
        ]
        _need(len(candidates) == 1, "ambiguous physical row source")
        description, source_positions = candidates[0]
        for key in ("row_domain_matches", "read_only_object"):
            _need(
                any(
                    premises[i]["key"] == key and premises[i]["value"] is True
                    for i in source_positions
                ),
                "unestablished physical scan premise",
            )
        occurrences.append((description, source_positions))
    valued = any(
        r.get("denominator") == "generated"
        and r.get("kind") in {"values_rows", "table_function"}
        for r in document["requirements"]
    )
    _need(
        bool(occurrences) or valued,
        "an emitted query must reach a physical relation or a VALUES body",
    )
    return occurrences, statements


def _selected_scan(document, contract, premises, family):
    """The one physical scan a single-input public grammar must agree on."""
    occurrences, statements = _scan_occurrences(document, contract, premises, family)
    _need(len(occurrences) == 1)
    description, source_positions = occurrences[0]
    return description, source_positions, statements


def _premise_domain(premises, selector, scoped, sites):
    """Statement/source premises, plus expression premises at these exact sites."""
    result = list(scoped)
    for position, premise in enumerate(premises):
        if any(
            premise["scope"]
            == {
                "kind": "expression",
                "source": selector,
                "site": {"kind": "expression_site", "position": projection},
                "context": {"kind": "select_block", "position": block},
            }
            for projection, block in sites
        ):
            result.append(position)
    return sorted(result)


def _field_premises(premises, description, scoped, field_uses):
    """One applicable premise domain per retained field, keyed by its ordinal."""
    return {
        field["ordinal"]: _premise_domain(
            premises,
            description["selector"],
            scoped,
            [(p, b) for ordinal, p, b in field_uses if ordinal == field["ordinal"]],
        )
        for field in description["fields"]
    }


# MC.05: MySQL's guarded Float `*`, as (role, text) around its operands x, y,
# x, y, x, y; restated here, never imported from the emitter.
MYSQL_PRODUCT_GUARD = (
    ("product_guard_open", "CASE WHEN ("),
    ("arithmetic_operator", " * "),
    ("product_guard_zero", ") = 0 AND "),
    ("product_guard_and", " <> 0 AND "),
    (
        "product_guard_then",
        " <> 0 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) ELSE (",
    ),
    ("arithmetic_operator", " * "),
    ("product_guard_close", ") END"),
)
# MySQL's guarded Float `/`: its zero divisor raises with the addend 4, which no
# other guard writes, and its underflow as the product's; restated here, never
# imported from the emitter.
MYSQL_QUOTIENT_GUARD = (
    ("quotient_guard_open", "CASE WHEN ("),
    ("arithmetic_operator", " / "),
    ("quotient_guard_and", ") = 0 AND "),
    (
        "quotient_guard_underflow",
        " <> 0 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN ",
    ),
    ("quotient_guard_present", " IS NOT NULL AND "),
    (
        "quotient_guard_zero",
        " = 0 THEN CAST(9223372036854775807 AS SIGNED) + CAST(4 AS SIGNED) ELSE (",
    ),
    ("arithmetic_operator", " / "),
    ("quotient_guard_close", ") END"),
)
# The two in a statement with an outer JOIN, where the failures stand in a factor of 1.
MYSQL_OUTER_PRODUCT = (
    ("product_guard_open", "(IF(("),
    *MYSQL_PRODUCT_GUARD[1:4],
    (
        "product_guard_then",
        " <> 0, CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED), 1) * (",
    ),
    ("arithmetic_operator", " * "),
    ("product_guard_close", "))"),
)
MYSQL_OUTER_QUOTIENT = (
    ("quotient_guard_open", "(IF(("),
    *MYSQL_QUOTIENT_GUARD[1:3],
    (
        "quotient_guard_underflow",
        " <> 0, CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED), IF(",
    ),
    ("quotient_guard_present", " IS NOT NULL AND "),
    (
        "quotient_guard_zero",
        " = 0, CAST(9223372036854775807 AS SIGNED) + CAST(4 AS SIGNED), 1)) * (",
    ),
    ("arithmetic_operator", " / "),
    ("quotient_guard_close", "))"),
)
# MySQL's guarded Int `/` and `%`: a zero divisor raises with the addend 5, which no
# other guard writes; restated here, never imported from the emitter.
MYSQL_ZERO_DIVISOR = "CAST(9223372036854775807 AS SIGNED) + CAST(5 AS SIGNED)"
# Each guard's opening role: its tokens, also beside an outer JOIN, the operand (0 or 1) before each token
# but the first, and the operator it guards.
MYSQL_FLOAT_GUARDS = {
    "product_guard_open": (
        (MYSQL_PRODUCT_GUARD, MYSQL_OUTER_PRODUCT),
        (0, 1, 0, 1, 0, 1),
        " * ",
    ),
    "quotient_guard_open": (
        (MYSQL_QUOTIENT_GUARD, MYSQL_OUTER_QUOTIENT),
        (0, 1, 0, 0, 1, 0, 1),
        " / ",
    ),
}
