"""The fixed decoder: `_FixedDecoder` composes the family mixins; the token reader, CTE reads, row definitions and the row driver."""

from __future__ import annotations

from collections import Counter
import json
import re
from typing import Any, cast

from _pietto_sql_emission import _need, encoded
from _pietto_sql_emission_aggregates import _Aggregates
from _pietto_sql_emission_asof import MYSQL_COLLATE, _Asof
from _pietto_sql_emission_collect import _Collect
from _pietto_sql_emission_document import (
    _cause_location,
    _field_premises,
    _identifier_token,
    _keys,
    _ordinal,
    _public_premises,
    _range_provenance,
    _records,
    _reference,
    _scan_definitions,
    _scan_occurrences,
)
from _pietto_sql_emission_first import _First
from _pietto_sql_emission_fractions import _Fractions
from _pietto_sql_emission_joins import _Joins
from _pietto_sql_emission_late import miscounted, single_columns, single_position
from _pietto_sql_emission_laterals import _Laterals
from _pietto_sql_emission_mysql import _Mysql
from _pietto_sql_emission_parameters import (
    _fixed_payload,
    _fixed_value,
    decoded_arguments,
)
from _pietto_sql_emission_pushed import TWICE_EQUAL, misread_equalities
from _pietto_sql_emission_requirements import _decode_row_denominators
from _pietto_sql_emission_results import _Results
from _pietto_sql_emission_scalars import _Scalars
from _pietto_sql_emission_select import (
    _Select,
    column_place,
    projection_widths,
)
from _pietto_sql_emission_sets import _Sets
from _pietto_sql_emission_stages import _Stages
from _pietto_sql_emission_values import _Values
from _pietto_sql_emission_windows import _Windows


class _FixedDecoder(
    _Select,
    _Scalars,
    _Collect,
    _Mysql,
    _Laterals,
    _Windows,
    _Aggregates,
    _Fractions,
    _Stages,
    _Results,
    _Sets,
    _Values,
    _Joins,
    _Asof,
    _First,
):
    def __init__(self, document, limits):
        self.document = document
        self.limits = limits

    def run(self):
        """Independent finite SELECT/WITH/leaf/sign grammar, including unused values."""
        self.family = self.document["target"]["family"]
        self.contract = self.document["request"]["contract"]
        self.premises = _public_premises(self.contract)
        self.joined = any(
            r.get("denominator") == "generated" and r.get("kind") == "join"
            for r in self.document["requirements"]
        )
        self.scan_occurrences, self.statements = _scan_occurrences(
            self.document, self.contract, self.premises, self.family
        )
        # The columns that a guard asks beside a `kept`, with its CTE and that of the guard.
        self.beside_kept: list[tuple[Any, Any, list[str]]] = []
        # The columns that a guard asks beside a test of an ON, by the alias of its input.
        self.beside_tests: list[tuple[str, list[str]]] = []
        # The fields of an input that a guard asks and that its JOIN does not read, by their
        # aliases, and those of all inputs that are None in no row.
        self.fields_told: set[tuple[str, str]] = set()
        self.fields_valued: set[tuple[str, str]] = set()
        self.setted = any(
            r.get("denominator") == "generated" and r.get("kind") == "set_operation"
            for r in self.document["requirements"]
        )
        self.valued = any(
            r.get("denominator") == "generated"
            and r.get("kind") in {"values_rows", "table_function"}
            for r in self.document["requirements"]
        )
        self.captured = any(
            r.get("denominator") == "generated" and r.get("kind") == "capture"
            for r in self.document["requirements"]
        )
        # A read of a relation in an expression may scan it; the walk binds every scan.
        self.existence = any(
            r.get("denominator") == "generated"
            and r.get("kind") in {"exists", "relation_membership", "scalar"}
            for r in self.document["requirements"]
        )
        # The statement leaves out a column, or a window, that nothing reads: its text has no
        # token of it, and the demands still name it.
        written = {
            encoded(token["subject"])
            for token in _records(self.document["ranges"])
            if token["kind"] != "expression_range"
        }
        left_out = {
            item["subject"]["kind"]
            for item in self.document["requirements"]
            if item["denominator"] == "original"
            and encoded(item["subject"]) not in written
        }
        self.windows_left_out = "window" in left_out
        self.columns_left_out = not left_out.isdisjoint(
            {"export", "stage_port", "window"}
        )
        # Phase71 S08: a Collect read scans its collected let beside its parent.
        self.collected = any(
            r.get("denominator") == "generated" and r.get("kind") == "collect_lateral"
            for r in self.document["requirements"]
        )
        if not (
            self.joined
            or self.setted
            or self.captured
            or self.existence
            or self.collected
            # What reads the other relation may be left out itself.
            or self.columns_left_out
        ):
            _need(
                len(self.scan_occurrences) == 1
                or self.valued
                and len(self.scan_occurrences) <= 1,
                "one physical scan without a JOIN",
            )
        self.description, self.source_positions = (
            self.scan_occurrences[0] if self.scan_occurrences else (cast(Any, None), [])
        )
        self.scan_order = list(self.scan_occurrences)
        self.scan_definitions = _scan_definitions(self.document, self.scan_occurrences)
        # One source definition owns one contiguous block of plan source ports, and the
        # blocks follow definition position, not the order the scans are emitted in. A
        # second scan of the SAME definition therefore repeats that definition's own
        # ports rather than opening a new block.
        self.source_port_base, self.source_port_owner, self.running = {}, [], 0
        for self.position in sorted({item for item, _ in self.scan_definitions}):
            self.owner = next(
                item for key, item in self.scan_definitions if key == self.position
            )
            self.source_port_base[self.position] = self.running
            self.source_port_owner.append((self.running, self.owner))
            self.running += len(self.owner["fields"])

        self.provenance = _range_provenance(self.document)
        self.literal_evidence, self.unary_evidence = {}, {}
        # The operators of arithmetic, some of which a rounded quotient takes with it.
        self.operator_evidence = {
            item["subject"]["position"]: item["evidence"][0]["operator"]
            for item in self.document["requirements"]
            if item.get("denominator") == "generated"
            and item.get("kind") == "arithmetic"
        }
        for self.requirement in self.document["requirements"]:
            if self.requirement.get("denominator") != "generated":
                continue
            self.kind = self.requirement.get("kind")
            if self.kind not in {"literal", "unary"}:
                continue
            self.subject = self.requirement["subject"]
            _reference(self.subject)
            _need(self.subject["kind"] == "expression")
            self.evidence = self.requirement["evidence"]
            _need(type(self.evidence) is list and len(self.evidence) == 1)
            self.evidence_item = cast(dict[str, Any], self.evidence[0])
            self.mapping = (
                self.literal_evidence if self.kind == "literal" else self.unary_evidence
            )
            if self.kind == "literal":
                _keys(self.evidence_item, ("tag", "value"))
                _fixed_payload(self.evidence_item["tag"], self.evidence_item["value"])
            else:
                _keys(self.evidence_item, ("operator",))
                _need(self.evidence_item["operator"] in {"+", "-"})
            # Shared expression nodes retain one equal proof at every rendered use.
            _need(
                self.subject["position"] not in self.mapping
                or encoded(self.mapping[self.subject["position"]])
                == encoded(self.evidence_item),
                "repeated literal evidence",
            )
            self.mapping[self.subject["position"]] = self.evidence_item

        self.null_expression_positions = iter(
            sorted(
                position
                for position, evidence in self.literal_evidence.items()
                if evidence["value"] is None
            )
        )
        self.membership_constant_refs = {}
        self.generated_requirements = [
            item
            for item in self.document["requirements"]
            if item["denominator"] == "generated"
        ]
        for self.index, self.requirement in enumerate(self.generated_requirements[:-1]):
            self.next_requirement = self.generated_requirements[self.index + 1]
            if (
                self.requirement["kind"] == "membership"
                and self.requirement["subject"]["kind"] == "expression"
                and self.next_requirement["kind"] == "reference"
                and self.next_requirement["subject"]["kind"] == "expression"
            ):
                self.membership_constant_refs[
                    self.requirement["subject"]["position"]
                ] = self.next_requirement["subject"]

        self.bridge_sources = {
            key: tuple(
                source["location"]
                for origin in origins
                for source in origin["sources"]
                if source["kind"] == "normalized_expression"
            )
            for key, origins in self.provenance.items()
            if any(
                source["kind"] == "authored_cause"
                for origin in origins
                for source in origin["sources"]
            )
            and any(
                source["kind"] == "normalized_expression"
                for origin in origins
                for source in origin["sources"]
            )
        }
        self.having_context: list[Any] = [None]
        self.having_ranges = []
        self.having_uses = []
        self.canonical_preservations = []

        self.sql = self.document["sql"].encode()
        self.lexical, self.enclosures = [], []
        self.offset = 0
        for self.interval in self.document["ranges"]:
            _keys(self.interval, ("start", "end", "kind", "role", "subject", "origins"))
            _need(
                type(self.interval["start"]) is int
                and type(self.interval["end"]) is int
            )
            _reference(self.interval["subject"])
            _need(0 <= self.interval["start"] < self.interval["end"] <= len(self.sql))
            if self.interval["kind"] == "expression_range":
                self.enclosures.append(self.interval)
                continue
            _need(not self.enclosures and self.interval["start"] == self.offset)
            _need(
                self.interval["kind"]
                in {"identifier", "syntax", "literal", "parameter"}
            )
            self.text = self.sql[self.offset : self.interval["end"]].decode()
            if self.interval["kind"] == "identifier":
                self.text = _identifier_token(
                    self.text, self.family, self.interval["role"]
                )
            self.lexical.append((self.interval, self.text))
            self.offset = self.interval["end"]
        _need(self.offset == len(self.sql))
        self.settle_source_ports()
        self.written = [*self.lexical]
        self.lexical, self.enclosures = self.without_guards()
        # A `Decimal(...)` of a value that has its type is a range without a token.
        subjects = {encoded(item["subject"]) for item, _ in self.lexical}
        self.bare_casts = {}
        for item in self.enclosures:
            if item["role"] == "cast" and encoded(item["subject"]) not in subjects:
                span = (item["start"], item["end"])
                self.bare_casts.setdefault(span, []).append(item["subject"])
        self.fixed = self.document["fixed_values"]
        for self.i, self.value in enumerate(self.fixed):
            _fixed_value(self.value, self.i)
        _need(
            len({(v["site"]["kind"], v["site"]["position"]) for v in self.fixed})
            == len(self.fixed)
        )
        self.uses = self.document["parameter_uses"]
        _need(len(self.uses) <= self.limits["parameters"])
        self.bound = self.document["request"]["literal_policy"] == "bind_safe_literals"
        _need(self.bound or not self.fixed and not self.uses)
        if self.fixed:
            self.protocols = [
                self.premises[i]["value"]
                for i in self.statements
                if self.premises[i]["key"] == "parameter_protocol"
            ]
            _need(
                bool(self.protocols)
                and all(
                    v
                    == (
                        "postgres_extended"
                        if self.family == "postgres"
                        else "mysql_prepared"
                    )
                    for v in self.protocols
                )
            )
        self.cursor = self.expression_count = self.projection_count = (
            self.input_count
        ) = 0
        self.scalar_ids, self.seen_sites, self.used_slots, self.expected_ranges = (
            set(),
            {},
            set(),
            [],
        )
        self.bodies, self.ctes, self.field_uses = [], {}, []
        self.seen_expressions: set[int] = set()
        self.guard_repeats = False

        self.used = 0
        self.scalar_nodes = 0

        # ---- Slice6 stage grammar ----------------------------------------------
        # One generated SELECT per actual original stage block. The shared contract,
        # field, premise, constant-leaf and parameter machinery above is reused; only
        # the carried ports, admitted operator nodes, stage scopes and the filter root
        # are new, and this walk derives their realization itself. Structure is parsed
        # first (tokens, spans, enclosures), then resolved against the body's own
        # immediate incoming columns once the FROM has named the producer.
        self.INT_BITS = {
            "pg_int2": 16,
            "pg_int4": 32,
            "pg_int8": 64,
            "my_smallint": 16,
            "my_int": 32,
            "my_bigint": 64,
            "my_signed_int": 64,
        }
        self.ARITHMETIC_TOKENS = {" + ", " - ", " * ", " / ", " % "}
        self.LOGICAL_TOKENS = {" AND ", " OR "}
        self.COMPARISON_TOKENS = {" = ", " <> ", " < ", " <= ", " > ", " >= "}
        self.COMPARABLE = (
            "Bool",
            "Int",
            "Text",
            "Decimal",
            "Float",
            "Timestamp",
            "Date",
        )
        self.row_bodies: list[dict[str, Any]] = []
        self.row_generated: list[Any] = []
        self.row_port_reads: dict[str, Any] = {}
        self.row_stage_ports: set[str] = set()
        self.row_rules: dict[int, str] = {}
        self.row_filters: list[Any] = []
        self.row_block: list[Any] = [None]
        # Phase70 S10: the reading body row each inline let's captured fields read,
        # and the definitions of the inline lets a reading body renders.
        self.capture_frames: list[dict[str, Any]] = []
        # The body of the `let` whose captured values the ON being read may name.
        self.captured_let: list[Any] = [None]
        self.inputs_apart: set[str] = set()
        self.inline_owners: list[Any] = []
        # Phase71 S08: each parsed Collect lateral, in emission order, and the
        # nested carrier and ordinal columns the CTE header being parsed declared.
        self.row_collects: list[dict[str, Any]] = []
        self.carried_collection_exports: list[
            tuple[dict[str, Any], dict[str, Any]]
        ] = []
        self.collect_bindings: dict[str, dict[str, Any]] = {}
        self.terminal_producers: dict[str, dict[str, Any]] = {}
        self.producer_terminals: dict[str, dict[str, Any]] = {}

        self.row_unnests: list[dict[str, Any]] = []
        self.ROW_OPERATORS = {
            " + ": "+",
            " - ": "-",
            " * ": "*",
            " / ": "/",
            " DIV ": "/",
            " % ": "%",
            " AND ": "and",
            " OR ": "or",
            " = ": "==",
            " <> ": "!=",
            " < ": "<",
            " <= ": "<=",
            " > ": ">",
            " >= ": ">=",
            " LIKE ": "like",
            " NOT LIKE ": "not like",
        }

        self.specialized = [False]
        self.call_argument_depth = [0]
        self.any_frames: list[dict[str, Any]] = []
        # The existence and membership tests read as compared with 0; each condition with
        # its tests, those compared, its CTE and whether an outer JOIN's ON holds it.
        self.compared_tests: list[dict[str, Any]] = []
        # The tests being read, each with the number of `any` frames open before it, the
        # number of capturing lets read inline around it and whether it reads its outer row;
        # those that read none, which MySQL compares too.
        self.open_tests: list[dict[str, Any]] = []
        self.rowless_tests: list[dict[str, Any]] = []
        # Those over a let that reads the tested row and that MySQL does not merge.
        self.stored_tests: list[dict[str, Any]] = []
        self.equality_coalesces = 0
        self.outer_keys: list[int] = []
        # In the relation of an `in` on MySQL: the equalities whose second column stands first,
        # those that stand twice, and the columns of each `same_value` that is written as the
        # equality beside it.
        self.turned: list[Any] = []
        self.twice: list[Any] = []
        self.restated: list[tuple[str, str]] = []
        # The texts of the counted arguments that no row has as None.
        self.counted_values: set[str] = set()
        self.decimal_tests: list[list[Any]] = []
        self.inline_depth = [0]
        self.conditions: list[tuple[Any, Any, str | None, bool, str]] = []
        # The types of two columns that `=` or `<>` compares, one of which can be NULL, and
        # those of the columns of each `same_value`, with whether MySQL reads it through
        # COALESCE: it drops such a `=` beside an index lookup by `<=>`.
        self.equated: set[str] = set()
        self.same_values: list[tuple[set[str], bool]] = []
        # Where each expression starts, and the MySQL Float equalities that read rows: their
        # start, the form in which they stand and the one of ``zero_form``, whether they compare two
        # row reads,
        # whether they read another relation and whether they are a range with a row in a
        # bound.
        self.expression_starts: dict[int, int] = {}
        self.float_equalities: list[
            tuple[int, str | None, str | None, bool, bool, bool]
        ] = []
        self.condition_cte: list[str | None] = [None]
        self.outer_on = [False]

        self.parsed_occurrences = {}
        # Whether the test of a MySQL guard is read, in which no Int `/` or `%` has its own.
        self.in_guard_test = False
        # Whether the place of the value being read keeps a row where it is true (1) or false
        # (-1), or neither alone.
        self.kept = 0

        # The number of the last CTE, and whether no port has told yet how many the left-out
        # relations before it have.
        self.cte_last = -1
        self.ports_skipped = False

        self.row_counts = {
            "projection": 0,
            "result": 0,
            "aggregate_projection": 0,
            "window_projection": 0,
            "quotient_field": 0,
            "set_column": 0,
            "values_column": 0,
            # The left-out columns of closed projections that no count above has passed.
            "left_out": 0,
        }
        self.result_nodes = [0]

        self.row_aggregations: dict[str, Any] = {}

        self.result_allocations: dict[tuple[str, str], list[dict[str, Any]]] = {}
        self.result_owners: dict[int, tuple[str, str]] = {}

        self.join_outputs = {
            encoded(item["subject"])
            for item in self.generated_requirements
            if item["kind"] == "join_output"
        }
        self.result_projections = iter(
            [
                item["subject"]
                for item in self.generated_requirements
                if item["kind"] == "result_projection"
            ]
        )
        # The columns that nothing reads are left out. The place of a column stands in its label,
        # and that of the next projection says how many there are.
        self.widths = projection_widths(
            self.document,
            ((token["role"], text, token["subject"]) for token, text in self.lexical),
        )

        self.row_definition_count = [0]
        self.source_definition_positions = {
            position for position, _ in self.scan_definitions
        }

        self.root_first: list[Any] = [None]

        self.row_window_arguments: dict[str, list[dict[str, Any]]] = {}
        self.row_window_uses: dict[str, list[dict[str, Any]]] = {}
        self.row_window_projection_count = [0]
        self.row_window_shape: dict[str, tuple[int, int]] = {}

        self.values_evidence = {
            encoded(r["subject"]): r["evidence"]
            for r in self.document["requirements"]
            if r.get("denominator") == "generated" and r.get("kind") == "values_column"
        }

        self.function_evidence = {
            encoded(r["subject"]): r["evidence"]
            for r in self.document["requirements"]
            if r.get("denominator") == "generated" and r.get("kind") == "table_function"
        }

        self.row_ctes: dict[str, Any] = {}
        # The columns that each CTE is said to have, which its SELECT must label.
        self.cte_terminals: dict[bytes, list[Any]] = {}
        terminals: list[Any] = []
        for item in self.generated_requirements:
            if item["kind"] == "cte_definition":
                terminals = self.cte_terminals.setdefault(encoded(item["subject"]), [])
            elif item["kind"] == "terminal_column":
                terminals.append(item["subject"])
        self.skipped = self.skipped_columns()
        # Each CTE's block, name, body tokens and ranges, and column-list tokens (none but for
        # VALUES and a table function), which a copy of its SQL repeats.
        self.cte_copies: list[Any] = []
        self.row_scopes: list[Any] = []
        self.row_source_definitions: list[Any] = []
        self.row_scan_index: dict[str, int] = {}

        self.naming = [
            i for i in self.statements if self.premises[i]["key"] == "identifier_case"
        ]

        self.NATIVE_JOIN_KINDS = {
            " CROSS JOIN ": "cross",
            " INNER JOIN ": "inner",
            " LEFT JOIN ": "left",
            " RIGHT JOIN ": "right",
            " FULL JOIN ": "full",
        }
        # Which side one JOIN kind null-extends. A membership wrapper adds none.
        self.JOIN_NULLS = {
            "cross": (),
            "inner": (),
            "left": (1,),
            "right": (0,),
            "full": (0, 1),
        }

        self.join_aliases: set[str] = set()

        self.row_grammar = any(
            interval["role"] in {"select", "values"}
            and interval["subject"]["kind"] in {"select_block", "values_body"}
            for interval, _ in self.lexical
        )
        if self.row_grammar:
            self.row_driver()
            self.verify_postgres_guards()
            self.verify_having_bridges()
        elif self.peek() == "with":
            self.expected_case = (
                "quoted_exact"
                if self.family == "postgres"
                else "lower_case_table_names=0"
            )
            _need(
                bool(self.naming)
                and all(
                    self.premises[i]["value"] == self.expected_case for i in self.naming
                )
            )
            self.take("syntax", "with", "WITH ", self.ref("selected_plan", 0))
            while True:
                self.index = len(self.ctes)
                self.definition = self.ref("definition", self.index + 1)
                if self.index:
                    self.take("syntax", "cte_separator", ", ", self.definition)
                self._, self.name = self.take(
                    "identifier", "cte_name", f"p{self.index}", self.definition
                )
                self.take("syntax", "cte_body_open", " AS (", self.definition)
                first = self.projection_count
                self.columns = self.select(self.definition)
                terminals = [c["terminal"] for c in self.columns]
                _need(
                    terminals
                    == [
                        self.ref("result_port", first + column["place"])
                        for column in self.columns
                    ]
                    # A column that nothing reads stands in no range: it has no origins.
                    and all(
                        self.cause(term) == self.cause(self.definition)
                        for term in terminals
                        if (term["kind"], term["position"]) in self.provenance
                    )
                )
                self.take("syntax", "cte_body_close", ")", self.definition)
                self.ctes[self.name] = {
                    "definition": self.definition,
                    "columns": self.columns,
                    "width": self.bodies[-1]["width"],
                    "producer": self.bodies[-1]["producer"],
                }
                if self.peek() != "cte_separator":
                    break
            self.take(
                "syntax", "with_body", " ", self.ref("definition", len(self.ctes) + 1)
            )
            _need(
                self.cause(self.ref("definition", len(self.ctes) + 1))
                == self.cause(self.ref("selected_plan", 0))
            )
        if not self.row_grammar:
            self.select(self.ref("selected_plan", 0), final=True)
        _need(
            self.cursor == len(self.lexical)
            and self.used == len(self.uses)
            and self.used_slots == set(range(len(self.fixed)))
        )
        _need(
            all(
                coalesced
                == (self.family == "mysql" and not self.equated.isdisjoint(tags))
                for tags, coalesced in self.same_values
            ),
            "MySQL reads a same_value of two columns through COALESCE beside their =",
        )
        _need(not self.compared_tests, "a compared test outside a condition")
        self.lost = self.lost_ctes()
        self.extended = self.extended_ctes() if self.family == "mysql" else set()
        for (
            self.tests,
            self.compared,
            self.cte,
            self.held,
            self.place,
        ) in self.conditions:
            _need(
                self.compared
                == self.rule_compared(
                    self.tests, self.held or self.cte in self.extended, self.place
                ),
                "tests compare with 0 exactly inside a MySQL outer JOIN, beside a semijoin "
                "or over rows that MySQL stores for each tested row",
            )
        sql, misread = self.document["sql"], []
        if self.family == "mysql":
            single = single_columns(sql)
            once, twice = TWICE_EQUAL.subn(r"(\1 \2 \3)", sql)
            _need(twice == len(self.twice), "each column of an equality in a COALESCE")
            misread = misread_equalities(once, single)
            _need(
                all(
                    [has for *_, has in sides]
                    == [at == single_position(sides, same, single) for at in (0, 1)]
                    for sides, same in self.decimal_tests
                ),
                "a column of one value beside a Decimal stands in a COALESCE",
            )
        _need(
            len(misread) == self.equality_coalesces + len(self.outer_keys)
            and Counter(pair for pair in misread if pair[0] != pair[1])
            == Counter((None, side) for side in self.outer_keys),
            "each one-sided COALESCE protects an equality or a correlated outer key",
        )
        _need(
            not (self.turned or self.twice or self.restated) or "IN (SELECT " in sql,
            "only the relation of an `in` has another order of its columns",
        )
        for one, other in self.restated:
            pairs = [f"{one} = {other}", f"{other} = {one}", f"{one} <> {other}"]
            pairs += [f"{other} <> {one}", f"{one} IN ({other})", f"{other} IN ({one})"]
            _need(
                sum(sql.count(pair) for pair in pairs) > 1,
                "a same_value is an equality only beside that equality",
            )
        if self.family == "mysql":
            self.kept_relations()
            _need(
                not miscounted(self.document["sql"], self.counted_values),
                "a COUNT stands before a COUNT(DISTINCT ..) exactly for an argument that "
                "MySQL computes once",
            )
        _need(
            not any(body.get("every_row") for body in self.row_bodies),
            "a relation keeps every row by a LIMIT only for an outer JOIN, a LATERAL table or two "
            "reads",
        )
        _need(
            not any(body.get("kept_apart") for body in self.row_bodies),
            "a relation ends in HAVING TRUE only for a LATERAL table or a column left out",
        )
        # A single stage body emits no WITH, so the selected plan is not a range
        # subject there; the selected definition's own last body carries the owner.
        _need(
            self.cause(
                self.row_bodies[-1]["block"]
                if self.row_grammar
                else self.ref("selected_plan", 0)
            )["path"]
            == self.document["request"]["owner"]["module"]
        )
        if not self.row_grammar:
            self.visited, self.previous = set(), self.bodies[-1]["producer"]
            while self.previous is not None:
                _need(self.previous not in self.visited)
                self.visited.add(self.previous)
                self.previous = self.ctes[self.previous]["producer"]
            _need(self.visited == set(self.ctes))
        _need(len(self.enclosures) == len(self.expected_ranges))
        for self.interval, (self.role, self.subject, self.start, self.end) in zip(
            self.enclosures, self.expected_ranges, strict=True
        ):
            _need(
                (
                    self.interval["role"],
                    self.interval["subject"],
                    self.interval["start"],
                    self.interval["end"],
                )
                == (self.role, self.subject, self.start, self.end)
            )
        decoded_arguments(self.document)
        if self.row_grammar:
            # Check complete statement inventories, including windows whose results
            # are consumed by a later body rather than published as final columns.
            self.window_demands: dict[str, list[Any]] = {}
            for self.requirement in self.document["requirements"]:
                if (
                    self.requirement["denominator"] == "original"
                    and self.requirement["kind"] == "window"
                ):
                    self.subject = self.requirement["subject"]
                    self.window_demands.setdefault(self.subject["kind"], []).append(
                        self.subject
                    )
            # A window or a window's column that nothing reads keeps its demands.
            self.expected_windows = [json.loads(key) for key in self.row_window_shape]
            _need(
                [
                    window
                    for window in self.window_demands.get("window", [])
                    if not self.windows_left_out or window in self.expected_windows
                ]
                == self.expected_windows,
                "statement window inventory",
            )
            for self.kind, self.count in (
                ("window_policy", len(self.expected_windows)),
                (
                    "window_argument",
                    sum(len(items) for items in self.row_window_arguments.values()),
                ),
                ("window_projection", self.row_window_projection_count[0]),
                (
                    "window_use",
                    sum(len(items) for items in self.row_window_uses.values()),
                ),
            ):
                demands = self.window_demands.get(self.kind, [])
                _need(
                    demands == [self.ref(self.kind, i) for i in range(len(demands))]
                    and (
                        len(demands) == self.count
                        or len(demands) > self.count
                        and (self.columns_left_out or self.windows_left_out)
                    ),
                    "statement window component inventory",
                )
            _decode_row_denominators(
                self.document,
                self.limits,
                self.premises,
                self.statements,
                self.scan_occurrences,
                self.naming,
                {
                    "bodies": self.row_bodies,
                    "source_definitions": self.row_source_definitions,
                    "scopes": self.row_scopes,
                    "generated": self.row_generated,
                    "rules": self.row_rules,
                    "left_out": self.columns_left_out,
                    "filters": self.row_filters,
                    "ports": self.row_stage_ports,
                    "expressions": self.seen_expressions,
                    "fixed": self.fixed,
                    "scalar_nodes": self.scalar_nodes + self.result_nodes[0],
                    "ctes": self.row_ctes,
                    "collects": self.row_collects,
                    "carried_collections": self.carried_collection_exports,
                    "result_ports": sorted(self.result_owners),
                    "unnests": self.row_unnests,
                },
            )
            return
        # Independent complete denominators from the parsed bodies and literal tokens.
        self.original_subjects = {
            "source_realization": [self.ref("definition", 0)],
            "export_representation": [
                self.ref("export", i) for i in range(self.projection_count)
            ],
            "expression": [
                self.ref("expression", i) for i in range(self.expression_count)
            ],
            "stage_value": [self.ref("stage_port", i) for i in range(self.input_count)],
            "scope": [self.ref("select_block", i) for i in range(len(self.bodies))],
            "result": [
                self.ref(kind, i)
                for kind in ("result_port", "result_export")
                for i in range(self.projection_count)
            ],
            "fixed_literal_transport": [
                self.ref("bind_use", i) for i in range(len(self.fixed))
            ],
        }
        self.generated = []
        self.scan_premises = sorted([*self.statements, *self.source_positions])
        self.physical = _field_premises(
            self.premises, self.description, self.scan_premises, self.field_uses
        )
        for self.cte in self.ctes.values():
            self.generated.append(
                ("cte_definition", "R03", self.cte["definition"], self.naming)
            )
            self.generated.extend(
                ("terminal_column", "R03", c["terminal"], self.naming)
                for c in self.cte["columns"]
            )
        for self.body in self.bodies:
            if self.body["producer"] is None:
                self.generated.append(
                    ("qualified_scan", "R01", None, self.scan_premises)
                )
                self.generated.extend(
                    (
                        "source_representation",
                        "R02",
                        None,
                        self.physical[field["ordinal"]],
                    )
                    for field in self.description["fields"]
                )
            else:
                self.generated.append(
                    ("named_use", "R03", self.body["use"], self.naming)
                )
                self.generated.extend(
                    ("immediate_terminal", "R03", c["terminal"], self.naming)
                    for c in self.body["incoming"]
                )
            for self.column in self.body["columns"]:
                if self.column["field"] is not None:
                    self.positions = self.physical[self.column["field"]["ordinal"]]
                    self.generated.append(
                        ("field_projection", "R02", None, self.positions)
                    )
                else:
                    self.generated.append(
                        ("value_projection", "R04", self.column["projection"], [])
                    )
                    if self.column["new_value"] is not None:
                        for self.kind, self.subject, self.tag in self.column[
                            "new_value"
                        ]["requirements"]:
                            self.keys = {"operator_environment"}
                            if self.tag == "Text":
                                self.keys.add("client_encoding")
                            if self.kind == "parameter":
                                self.keys.add("parameter_protocol")
                            self.positions = [
                                i
                                for i in self.statements
                                if self.premises[i]["key"] in self.keys
                            ]
                            self.generated.append(
                                (self.kind, "R04", self.subject, self.positions)
                            )
            self.generated.append(("read_only_select_bytes", "R23", None, []))
        if self.ctes:
            self.generated.append(("nonrecursive_with_bytes", "R23", None, []))
        # A value that nothing reads is left out with its literal, which has a rule of its own.
        self.unread_left_out = any(
            len(body["columns"]) < body["width"] for body in self.bodies
        )
        self.originals, self.actual_generated = [], []
        for self.requirement in self.document["requirements"]:
            _keys(
                self.requirement,
                (
                    "denominator",
                    "ordinal",
                    "kind",
                    "subject",
                    "rule",
                    "disposition",
                    "premises",
                    "evidence",
                ),
            )
            _need(
                self.requirement["denominator"] in {"original", "generated"}
                and self.requirement["disposition"] == "checked_rule"
            )
            _reference(self.requirement["subject"])
            _need(
                type(self.requirement["premises"]) is list
                and all(
                    _ordinal(i) and i < len(self.premises)
                    for i in self.requirement["premises"]
                )
            )
            _need(type(self.requirement["evidence"]) is list)
            self.bucket = (
                self.originals
                if self.requirement["denominator"] == "original"
                else self.actual_generated
            )
            _need(
                type(self.requirement["ordinal"]) is int
                and self.requirement["ordinal"] == len(self.bucket)
            )
            self.bucket.append(self.requirement)
        for self.kind, self.subjects in self.original_subjects.items():
            self.actual = [r for r in self.originals if r["kind"] == self.kind]
            _need(
                Counter(encoded(r["subject"]) for r in self.actual)
                == Counter(encoded(s) for s in self.subjects)
            )
            for self.r in self.actual:
                self.rule = (
                    "R04"
                    if self.kind == "fixed_literal_transport"
                    or self.kind == "expression"
                    and self.r["subject"]["position"] in self.scalar_ids
                    else "R03"
                    if self.kind == "scope" and self.ctes
                    else "R01"
                    if self.kind in {"source_realization", "expression", "scope"}
                    else "R02"
                )
                _need(
                    self.r["premises"] == []
                    and self.r["rule"]
                    in {
                        self.rule,
                        "R04"
                        if self.kind == "expression" and self.unread_left_out
                        else self.rule,
                    }
                )
        _need(
            len(self.originals) == sum(len(s) for s in self.original_subjects.values())
        )
        _need(len(self.generated) == len(self.actual_generated))
        for self.i, (
            self.actual,
            (self.kind, self.rule, self.subject, self.positions),
        ) in enumerate(zip(self.actual_generated, self.generated, strict=True)):
            _need(self.actual["kind"] == self.kind and self.actual["rule"] == self.rule)
            if self.kind not in {"literal", "unary"}:
                _need(self.actual["evidence"] == [])
            _need(
                self.actual["subject"]
                == (
                    self.subject
                    if self.subject is not None
                    else self.ref(self.kind, self.i)
                )
            )
            _need(self.actual["premises"] == self.positions)
        _need(
            3 * len(self.bodies)
            + 2 * self.projection_count
            + 2 * len(self.ctes)
            + sum(len(c["columns"]) for c in self.ctes.values())
            + self.scalar_nodes
            <= self.limits["nodes"]
        )

    def next_scan(self):
        """The next emitted physical scan occurrence, in exact emission order."""
        _need(bool(self.scan_order), "more physical scans than declared occurrences")
        return self.scan_order.pop(0)

    def ref(self, kind, position):
        return {"kind": kind, "position": position}

    def cause(self, reference):
        group = self.provenance[reference["kind"], reference["position"]]
        causes = [_cause_location(o) for o in group]
        _need(all(c == causes[0] for c in causes))
        return causes[0]

    def within(self, child, parent):
        return child["path"] == parent["path"] and (
            parent["line"],
            parent["column"],
        ) <= (child["line"], child["column"]) <= (
            child["end_line"],
            child["end_column"],
        ) <= (parent["end_line"], parent["end_column"])

    def shared_having_literal(self, site, block):
        matches = [
            key
            for key in self.bridge_sources
            if key[0] == "literal_site"
            and self.cause({"kind": key[0], "position": key[1]}) == self.cause(site)
        ]
        if not matches:
            return False
        self.canonical_preservations.append((site, block, matches))
        return True

    def source_within(self, reference, owner):
        if self.within(self.cause(reference), self.cause(owner)):
            return True
        let = self.captured_let[0]
        if let is not None and self.within(self.cause(reference), self.cause(let)):
            return True
        context = self.having_context[0]
        locations = self.bridge_sources.get(
            (reference["kind"], reference["position"]), ()
        )
        return bool(
            context is not None
            and owner == context[0]
            and locations
            and all(self.within(location, self.cause(owner)) for location in locations)
        )

    def verify_having_bridges(self):
        ranges_by_subject = {}
        for item in self.document["ranges"]:
            subject = item["subject"]
            key = subject["kind"], subject["position"]
            ranges_by_subject.setdefault(key, []).append((item["start"], item["end"]))
            if subject["kind"] in {
                "expression",
                "literal_site",
                "literal_slot",
                "bind_use",
                "fixed_value",
            }:
                for low, high, predicate, _ in self.having_ranges:
                    if (
                        low <= item["start"]
                        and item["end"] <= high
                        and not self.within(self.cause(subject), self.cause(predicate))
                    ):
                        _need(
                            key in self.bridge_sources, "missing HAVING source bridge"
                        )
        groups = {}
        bridge_owners = {}
        for (kind, position), locations in self.bridge_sources.items():
            subject = {"kind": kind, "position": position}
            spans = sorted(
                set(ranges_by_subject.get((kind, position), ())),
                key=lambda value: (value[0], -value[1]),
            )
            outer = []
            for start, end in spans:
                if not outer or not (outer[-1][0] <= start and end <= outer[-1][1]):
                    outer.append((start, end))
            scopes = []
            for start, end in outer:
                matches = [
                    (predicate, owner)
                    for low, high, predicate, owner in self.having_ranges
                    if low <= start and end <= high
                ]
                _need(len(matches) == 1, "HAVING expansion scope")
                scopes.append(matches[0])
            _need(
                bool(scopes) and all(scope == scopes[0] for scope in scopes),
                "HAVING expansion owner",
            )
            predicate, owner = scopes[0]
            bridge_owners[kind, position] = owner
            _need(
                all(
                    self.within(location, self.cause(predicate))
                    for location in locations
                ),
                "HAVING alias use source",
            )
            selected = {
                (column["export"]["kind"], column["export"]["position"])
                for body in self.row_bodies
                if body["projection"] and body["definition"] == owner
                for column in body["columns"]
                if column["export"]["kind"] == "export"
                and self.within(self.cause(subject), self.cause(column["export"]))
            }
            _need(len(selected) == 1, "HAVING expanded selected source")
            # ORDER/DISTINCT stages carry the same canonical export again.
            (selected_export,) = selected
            key = encoded((predicate, owner, selected_export, locations))
            groups.setdefault(key, []).append((subject, outer, locations))
        for entries in groups.values():
            expressions = [
                entry for entry in entries if entry[0]["kind"] == "expression"
            ]
            roots = [
                entry
                for entry in expressions
                if not any(
                    self.cause(entry[0]) != self.cause(other[0])
                    and self.within(self.cause(entry[0]), self.cause(other[0]))
                    for other in expressions
                )
            ]
            _need(len(roots) == 1, "HAVING composition source root")
            root_subject, root_ranges, locations = roots[0]
            coordinates = [
                (
                    location["path"],
                    location["line"],
                    location["column"],
                    location["end_line"],
                    location["end_column"],
                )
                for location in locations
            ]
            _need(
                coordinates == sorted(coordinates)
                and len(set(coordinates)) == len(coordinates),
                "HAVING alias source order",
            )
            _need(
                len(root_ranges) == len(locations), "HAVING alias occurrence inventory"
            )
            uses = [use for use in self.having_uses if use[0] == root_subject]
            _need(len(uses) == len(locations), "HAVING parent operand inventory")
            parents = {}
            for _, context, parent, position, siblings in uses:
                key = encoded((context, parent, siblings))
                parents.setdefault(key, (parent, siblings, []))[2].append(position)
            for parent, siblings, positions in parents.values():
                _need(
                    len(set(positions)) == len(positions),
                    "HAVING parent operand identity",
                )
                eligible = [
                    location
                    for location in locations
                    if self.within(location, self.cause(parent))
                    and all(
                        (location["end_line"], location["end_column"])
                        <= (sibling["line"], sibling["column"])
                        or (sibling["end_line"], sibling["end_column"])
                        <= (location["line"], location["column"])
                        for sibling in siblings
                    )
                ]
                _need(len(eligible) == len(positions), "HAVING alias parent operand")
            # Native round/lpad may render an operand several times inside one
            # already-proved composition occurrence.
            for _, ranges, _ in entries:
                _need(
                    all(
                        sum(low <= start and end <= high for low, high in root_ranges)
                        == 1
                        for start, end in ranges
                    ),
                    "HAVING expansion root containment",
                )

        for site, block, matches in self.canonical_preservations:
            bodies = [
                body
                for body in self.row_bodies
                if body["block"] == block and body["projection"]
            ]
            _need(
                len(bodies) == 1
                and all(
                    bridge_owners.get(key) == bodies[0]["definition"] for key in matches
                ),
                "shared literal owner",
            )
            original = self.seen_sites[site["position"]]
            _need(
                all(
                    encoded(self.literal_evidence[self.seen_sites[key[1]]["position"]])
                    == encoded(self.literal_evidence[original["position"]])
                    for key in matches
                ),
                "shared literal value",
            )

    def take(self, kind, role, text=None, subject=None):
        _need(self.cursor < len(self.lexical))
        interval, actual = self.lexical[self.cursor]
        self.cursor += 1
        _need(interval["kind"] == kind and interval["role"] == role)
        _need(text is None or text == actual)
        _need(subject is None or subject == interval["subject"])
        return interval, actual

    def collate(self, subject):
        """Whether the binary COLLATE ends the operand that was just read."""
        if self.peek() != "collate_binary":
            return False
        text = MYSQL_COLLATE if self.family == "mysql" else ' COLLATE "C"'
        self.take("syntax", "collate_binary", text, subject)
        return True

    def text_equality(self, realizations, collated):
        """MySQL compares two Text values that are no literal by a COLLATE on each whose
        collation is not the binary one; PostgreSQL's columns here have one collation,
        which decides."""
        marked = [False, False]
        if self.family == "mysql" and all(
            item is not None and item["tag"] == "Text" for item in realizations
        ):
            marked = [
                item["domain"]["collation"] != "utf8mb4_0900_bin"
                for item in realizations
            ]
        _need(collated == marked, "text equality collation")

    def peek(self):
        return (
            self.lexical[self.cursor][0]["role"]
            if self.cursor < len(self.lexical)
            else None
        )

    def one_zero(self, subject):
        """Whether the value just read, a Float that stands for rows that compare equal,
        ends in the sum that is 0.0 for both zeros."""
        if self.peek() != "one_zero":
            return False
        self.take("syntax", "one_zero", " + 0e0", subject)
        return True

    def order_key(self, key, role, subject=None):
        """One ORDER BY item: what ``key`` reads, its direction under ``role`` and the
        end at which the item itself puts None: "first", "last" or None where the
        family's own order stands. MySQL writes the key twice for it."""
        value, written = key(), None
        subject = subject or value["item"]
        if self.peek() == "order_null_prefix":
            _, test = self.take("syntax", "order_null_prefix", subject=subject)
            _need(
                self.family == "mysql" and test in {" IS NULL, ", " IS NULL DESC, "},
                "a MySQL key's NULL test",
            )
            written = "first" if test == " IS NULL DESC, " else "last"
            _need(key() == value, "the NULL test and the sort read one key")
        _, spelled = self.take("syntax", role, subject=subject)
        _need(spelled in {" ASC", " DESC"}, "ORDER direction spelling")
        if self.peek() == "order_nulls":
            _, place = self.take("syntax", "order_nulls", subject=subject)
            _need(
                self.family == "postgres" and place in {" NULLS FIRST", " NULLS LAST"},
                "a PostgreSQL key's NULLS words",
            )
            written = place.removeprefix(" NULLS ").lower()
        return value, spelled.strip().lower(), written

    def null_place(self, written, direction, never_none):
        """Where None sorts under a key. The item says it exactly where the key may
        be None and the family's own order puts it at the other end; a key that is
        never None says nothing, and its place is the default."""
        own_first = (direction == "desc") == (self.family == "postgres")
        own = "first" if own_first else "last"
        _need(
            written is None or not never_none and written != own,
            "a key places None only where the family's own order does not",
        )
        return written or ("last" if never_none else own)

    def following(self, *roles):
        """Whether the next tokens have exactly these roles."""
        return all(
            self.cursor + i < len(self.lexical)
            and self.lexical[self.cursor + i][0]["role"] == role
            for i, role in enumerate(roles)
        )

    def read_cte(self, role, subject=None):
        """A read of a CTE by its name, or on MySQL by a SELECT of all its rows or a copy
        of its SQL that stands where the name would: the name, and whether it was a copy."""
        if self.peek() == "shared_open":
            block = self.lexical[self.cursor][0]["subject"]
            self.take("syntax", "shared_open", "(SELECT * FROM ", block)
            name = self.take("identifier", role)[1]
            self.take("syntax", "shared_close", " LIMIT 18446744073709551615)", block)
            _need(
                self.family == "mysql"
                and any(c[0] == block and c[1] == name for c in self.cte_copies),
                "all rows of an emitted CTE",
            )
            return name, False
        if self.peek() != "copy_open":
            return self.take("identifier", role, subject=subject)[1], False
        block = self.lexical[self.cursor][0]["subject"]
        copy = [c for c in self.cte_copies if c[0] == block]
        _need(self.family == "mysql" and len(copy) == 1, "a copy of an emitted CTE")
        _, name, tokens, ranges, _ = copy[0]
        self.take("syntax", "copy_open", "(", block)
        self.repeated_tokens(tokens, ranges)
        self.take("syntax", "copy_close", ")", block)
        return name, True

    def scope_named(self, alias, expected):
        """Whether a FROM alias is the plan's, or a MySQL one of its own.

        MySQL would take a key of that SELECT for another output of the same name."""
        if alias == expected:
            return True
        own = self.family == "mysql" and re.fullmatch(
            r"__pietto_input[1-9]\d*_[0-9a-f]{8}", alias
        )
        if not own or alias in self.inputs_apart:
            return False
        self.inputs_apart.add(alias)
        return True

    def copy_columns(self, name, copied):
        """A copy's column list after its alias: its CTE's own, if that has one."""
        block, _, _, _, header = next(c for c in self.cte_copies if c[1] == name)
        if copied and header:
            self.take("syntax", "copy_columns_open", " (", block)
            self.repeated_tokens(header, [])
            self.take("syntax", "copy_columns_close", ")", block)

    def copy_of(self, producer):
        """The CTE that a copy or a SELECT of all its rows at the cursor reads, by its block."""
        if self.peek() not in {"copy_open", "shared_open"}:
            return None
        block = self.lexical[self.cursor][0]["subject"]
        return next(
            (self.row_ctes[c[1]] for c in self.cte_copies if c[0] == block), None
        )

    def row_field_realization(self, field):
        realization = {
            "tag": self.source_type(field)["name"],
            **field["representation"],
        }
        if realization["tag"] == "Int":
            bits = self.INT_BITS.get(realization["storage"]["kind"])
            _need(bits is not None, "Int source storage proof")
            assert bits is not None
            realization["proven_int_range"] = (
                -(1 << (bits - 1)),
                (1 << (bits - 1)) - 1,
            )
        return realization

    def result_ports(
        self, block, role, width, anchor: list[dict[str, Any]] | None = None
    ):
        key = (encoded(block).decode(), role)
        if key in self.result_allocations:
            prior = self.result_allocations[key]
            _need(
                len(prior) == width and (anchor is None or anchor == prior),
                "result allocation drift",
            )
            return prior
        if anchor is None:
            anchor = [
                self.ref("result_port", self.row_counts["result"] + i)
                for i in range(width)
            ]
        _need(
            type(anchor) is list and len(anchor) == width and width > 0,
            "result allocation width",
        )
        for item in anchor:
            _reference(item)
            _need(item["kind"] == "result_port", "result allocation kind")
        start = anchor[0]["position"]
        _need(
            [item["position"] for item in anchor] == list(range(start, start + width))
            and all(item["position"] not in self.result_owners for item in anchor),
            "overlapping result allocation",
        )
        self.result_allocations[key] = anchor
        for item in anchor:
            self.result_owners[item["position"]] = key
        while self.row_counts["result"] in self.result_owners:
            self.row_counts["result"] += 1
        return anchor

    place = staticmethod(column_place)

    def settle_source_ports(self):
        """The ports of a source that only left-out columns read stand between those of the others,
        and no scan says how many it has. A read of a column says where those of its own begin."""
        demanded = {
            item["subject"]["position"]
            for item in self.document["requirements"]
            if item["denominator"] == "original"
            and item["kind"] == "source_realization"
        }
        if demanded <= set(self.source_port_base):
            return
        _need(self.columns_left_out, "source realization demand")
        scans: dict[str, int] = {}
        reads: list[tuple[str, str, int]] = []
        alias, scope = None, ""
        for token, text in self.lexical:
            kind = token["subject"]["kind"]
            if token["role"].endswith("namespace"):
                alias = token["subject"]
            elif token["kind"] == "identifier" and alias is not None:
                if not token["role"].endswith("relation"):
                    scans[text], alias = alias["position"], None
            elif token["kind"] == "identifier" and kind == "source_port":
                reads.append((scope, text, token["subject"]["position"]))
            if token["kind"] == "identifier":
                scope = text
        owners = dict(self.scan_definitions)
        for scope, column, position in reads:
            fields = [field["column"] for field in owners[scans[scope]]["fields"]]
            self.source_port_base[scans[scope]] = position - fields.index(column)
        self.running = 0
        for position in sorted(self.source_port_base):
            base = max(self.running, self.source_port_base[position])
            self.source_port_base[position] = base
            self.running = base + len(owners[position]["fields"])
        self.source_port_owner = [
            (base, owners[position])
            for position, base in sorted(self.source_port_base.items())
        ]

    @staticmethod
    def cte_number(name):
        match = re.fullmatch(r"p(0|[1-9][0-9]*)", name)
        _need(match is not None, "stage CTE name")
        assert match is not None
        return int(match[1])

    def skipped_columns(self):
        """How many columns the relations have that stand before each CTE in the query alone, as
        only left-out columns read them.

        Their columns follow those of the last projection before them, whose own number then
        follows from the ports of the result that reads it."""
        bodies: list[tuple[str, Any, list[tuple[Any, str]]]] = []
        first = False
        for token, text in self.lexical:
            if token["role"] == "with_body":
                break
            if token["role"] == "cte_name":
                first = self.is_first(text)
                if not first:
                    bodies.append((text, token["subject"], []))
            elif first:
                continue
            elif bodies:
                bodies[-1][2].append((token, text))
        # No projection stands before the columns of the first of them. An operand that MySQL's
        # guard writes again has a label of its first place, so a place can be negative.
        first = min((base for base in self.widths if base >= 0), default=0)
        skipped = {bodies[0][0]: first} if bodies else {}
        last: int | None = None
        for at, (name, _, _) in enumerate(bodies):
            exports, _ = self.cte_places(bodies[at])
            ahead = self.cte_number(name) - (at and self.cte_number(bodies[at - 1][0]))
            if last is not None and ahead > 1:
                places, base = self.cte_places(bodies[last])
                own = self.own_width(bodies, last, places, base)
                skipped[name] = self.widths[base] - own
                self.widths[base] = own
            if exports:
                last = at
        return skipped

    def cte_places(self, body):
        """The places of the exports among the labels of a CTE's own SELECT, and the position
        that the first of its columns has."""
        depth, places, base = 0, [], 0
        for token, text in body[2]:
            depth += token["role"] in {"inline_open", "collect_lateral_open"}
            depth -= token["role"] in {"inline_close", "collect_lateral_close"}
            if (
                not depth
                and token["role"] == "label"
                and token["subject"]["kind"] == "export"
                and re.fullmatch(r"c[0-9]+", text)
            ):
                places.append(self.place(text))
                base = token["subject"]["position"] - places[-1]
        return places, base

    def own_width(self, bodies, at, places, base):
        following = bodies[at + 1 : at + 2]
        if not following or following[0][1]["kind"] != "result_boundary":
            return max(places) + 1
        # A projection has a port for each column and each hidden ORDER helper, and so have the
        # inputs of the first boundary over it. Each boundary's outputs, and the inputs of each
        # later one, are the columns alone.
        ports = [self.cte_terminals[encoded(b[1])] for b in bodies[at : at + 2]]
        names = [
            [text for token, text in b[2] if token["role"] == "label"]
            for b in bodies[at : at + 2]
        ]
        first, outputs = (
            port[0]["position"] - self.place(name[0])
            for port, name in zip(ports, names, strict=True)
        )
        roles = {token["role"] for token, _ in following[0][2]}
        stages = sum(
            not roles.isdisjoint(kind)
            for kind in ({"distinct", "distinct_group_by"}, {"order_by"}, {"limit"})
        )
        hidden = len(ports[0]) - len(places)
        own, rest = divmod((outputs - first) // 2 - hidden, stages)
        _need(rest == 0 and own > max(places), "the columns of a projection")
        return own

    def next_place(self):
        """The place that the next label says."""
        return self.place(
            next(
                text
                for token, text in self.lexical[self.cursor :]
                if token["role"] == "label"
            )
        )

    def counted(self, kind, counts, reference):
        """The next `kind`, past the left-out columns before it."""
        _reference(reference)
        gap = reference["position"] - counts[kind]
        _need(
            reference["kind"] == kind and 0 <= gap <= counts["left_out"],
            "a counted column",
        )
        counts[kind] += gap
        counts["left_out"] -= gap
        return reference

    def next_row_definition(self):
        while self.row_definition_count[0] in self.source_definition_positions:
            self.row_definition_count[0] += 1
        owner = self.ref("definition", self.row_definition_count[0])
        self.row_definition_count[0] += 1
        return owner

    def bind_scan(self, producer):
        """Consume the next emitted scan occurrence and bind it to this relation."""
        _need(producer["kind"] == "definition", "scan definition kind")
        item, positions = self.next_scan()
        index = len(self.scan_occurrences) - len(self.scan_order) - 1
        _need(
            self.scan_definitions[index][0] == producer["position"],
            "scan occurrence names its own definition",
        )
        if producer not in self.row_source_definitions:
            self.row_source_definitions.append(producer)
            self.row_source_definitions.sort(key=lambda value: value["position"])
        key = encoded(producer).decode()
        seen = self.row_scan_index.setdefault(key, index)
        _need(
            encoded(self.scan_occurrences[seen][0]["selector"])
            == encoded(item["selector"]),
            "one definition cannot scan two declared sources",
        )
        return item, index

    def source_port(self, definition, field):
        """This source definition's own plan port for one of its declared fields."""
        base = self.source_port_base[definition["position"]]
        return self.ref("source_port", base + field["ordinal"])

    def projection_inline_frame(self):
        """Read one SELECT's own outer row before its inline bytes."""
        depth = 0
        reads = int(self.peek() == "inline_open")
        for index in range(self.cursor, len(self.lexical)):
            token, _ = self.lexical[index]
            role = token["role"]
            if depth == 0 and role in {"exists_from", "scalar_from", "in_from"}:
                reads += int(self.lexical[index + 1][0]["role"] == "inline_open")
            if role == "inline_open":
                depth += 1
                continue
            if role == "inline_close":
                depth -= 1
                continue
            if depth or role != "from":
                continue
            if not reads:
                return 0, None
            producer = token["subject"]
            lookahead = index + 1
            next_token, name = self.lexical[lookahead]
            next_role = next_token["role"]
            scopes = {
                "cte_reference": "relation_scope",
                "stage_reference": "stage_scope",
                "join_reference": "join_scope",
            }
            if next_role in scopes:
                lookahead += 1
                body = self.row_ctes.get(name)
                _need(self.lexical[lookahead][0]["role"] == "alias")
                lookahead += 1
                alias_token, alias = self.lexical[lookahead]
                _need(
                    body is not None and alias_token["role"] == scopes[next_role],
                    "projected correlated named row",
                )
                assert body is not None
                return reads, {
                    "alias": alias,
                    "incoming": body["outgoing"],
                    "body": body,
                }
            _need(
                producer["kind"] == "definition" and next_role == "namespace",
                "a projected correlated read needs its physical row",
            )
            owners = [
                description
                for position, description in self.scan_definitions
                if position == producer["position"]
            ]
            _need(bool(owners) and all(item == owners[0] for item in owners))
            lookahead += 1
            _need(self.lexical[lookahead][0]["role"] == "qualifier")
            lookahead += 1
            _need(self.lexical[lookahead][0]["role"] == "relation")
            lookahead += 1
            _need(self.lexical[lookahead][0]["role"] == "alias")
            lookahead += 1
            alias_token, alias = self.lexical[lookahead]
            _need(
                alias_token["role"] == "relation_scope",
                "projected correlated row alias",
            )
            return reads, {
                "alias": alias,
                "incoming": [
                    {
                        "name": field["column"],
                        "terminal": self.source_port(producer, field),
                        "source_port": self.source_port(producer, field),
                        "realization": self.row_field_realization(field),
                        "field": field,
                        "literal": None,
                    }
                    for field in owners[0]["fields"]
                ],
            }
        return 0, None

    def scanned_source(self, read):
        """The declared source a read reaches, resolved through its OWN port.

        Several sources may be scanned in one document, so the first one is never
        an answer for every column.
        """
        port = read.get("source_port")
        _need(port is not None, "a source field read declares its own port")
        _reference(port)
        _need(port["kind"] == "source_port", "source port kind")
        owner = [
            description
            for position, description in self.source_port_owner
            if position <= port["position"] < position + len(description["fields"])
        ]
        _need(len(owner) == 1, "a source port belongs to exactly one declared source")
        return owner[0]

    def row_case_premise(self):
        expected_case = (
            "quoted_exact" if self.family == "postgres" else "lower_case_table_names=0"
        )
        _need(
            bool(self.naming)
            and all(self.premises[i]["value"] == expected_case for i in self.naming),
            "generated stage scopes need the identifier-case premise",
        )

    def row_driver(self):
        """Walk every emitted stage definition once, in dependency order."""
        if self.peek() != "with":
            block = self.lexical[self.cursor][0]["subject"]
            if block["kind"] == "values_body":
                self.values_select(block, True, None)
                return
            _need(block["kind"] == "select_block", "stage body scope")
            self.row_select(block, True, None)
            return
        self.row_case_premise()
        self.take("syntax", "with", "WITH ", self.ref("selected_plan", 0))
        while True:
            separator = None
            if self.row_ctes:
                separator, _ = self.take("syntax", "cte_separator", ", ")
            name_token, name = self.take("identifier", "cte_name")
            self.condition_cte[0] = name
            block = name_token["subject"]
            _need(
                block["kind"]
                in {
                    "select_block",
                    "join",
                    "result_boundary",
                    "set_body",
                    "values_body",
                }
                or self.is_first(name),
                "a generated CTE binds a select block, one JOIN, a result, SET or VALUES",
            )
            if self.is_first(name):
                _need(
                    separator is None or separator["subject"] == block, "CTE separator"
                )
                self.row_ctes[name] = self.first_select(name, block)
                if self.peek() != "cte_separator":
                    break
                continue
            ahead = self.cte_number(name) - self.cte_last
            _need(ahead == 1 or ahead > 1 and self.columns_left_out, "stage CTE name")
            self.cte_last += ahead
            self.ports_skipped |= ahead > 1
            self.row_counts["left_out"] += self.skipped.get(name, 0)
            _need(separator is None or separator["subject"] == block, "CTE separator")
            _need(encoded(block) in self.cte_terminals, "an undeclared CTE")
            header = self.cte_terminals[encoded(block)]
            _need(
                bool(header)
                and all(
                    token["kind"] in {"stage_port", "result_port", "join_port"}
                    for token in header
                )
                and len({encoded(token) for token in header}) == len(header),
                "declared terminals",
            )
            # Only the columns of VALUES and of a table function have no label of their own.
            header_tokens: list[Any] = []
            opening = " AS ("
            if self.peek() == "cte_columns_open":
                _need(block["kind"] == "values_body", "a needless CTE column list")
                opening = ") AS ("
                self.take("syntax", "cte_columns_open", " (", block)
                header_start = self.cursor
                for position, terminal in enumerate(header):
                    if position:
                        self.take("syntax", "terminal_separator", ", ", terminal)
                    self.take("identifier", "terminal_column", f"c{position}", terminal)
                header_tokens = self.lexical[header_start : self.cursor]
            stored = self.asof_stored(block)
            if block["kind"] == "set_body":
                # `set_select` tells whether this set is one that is stored.
                stored = self.lexical[self.cursor][1].endswith(" AS MATERIALIZED (")
                self.set_stored = stored
            if stored:
                opening = opening.replace(" AS (", " AS MATERIALIZED (")
            self.take("syntax", "cte_body_open", opening, block)
            if self.ports_skipped and header[0]["kind"] == "result_port":
                self.ports_skipped = False
                self.row_counts["result"] = header[0]["position"] - self.next_place()
            body_start, range_start = self.cursor, len(self.expected_ranges)
            self.body_start = body_start
            self.row_scopes.append(("cte_definition", block, "R03", "naming", None))
            self.row_scopes.extend(
                ("terminal_column", terminal, "R03", "naming", None)
                for terminal in header
            )
            self.row_ctes[name] = (
                self.join_select(block, header)
                if block["kind"] == "join"
                else self.result_select(block, False, header)
                if block["kind"] == "result_boundary"
                else self.set_select(block, False, header)
                if block["kind"] == "set_body"
                else self.values_select(block, False, header)
                if block["kind"] == "values_body"
                else self.row_select(block, False, header)
            )
            self.every_row(block, self.row_ctes[name])
            self.cte_copies.append(
                (
                    block,
                    name,
                    self.lexical[body_start : self.cursor],
                    self.expected_ranges[range_start:],
                    header_tokens,
                )
            )
            self.take("syntax", "cte_body_close", ")", block)
            if self.peek() != "cte_separator":
                break
        self.condition_cte[0] = None
        final_token, _ = self.take("syntax", "with_body", " ")
        origin = self.document["columns"][0]["correspondence"].get("computed_origin")
        if self.ports_skipped and origin is not None:
            self.row_counts["result"] = origin["terminal"]["position"]
        final_block = final_token["subject"]
        _need(
            final_block["kind"]
            in {"select_block", "result_boundary", "set_body", "values_body"},
            "final stage scope",
        )
        if final_block["kind"] == "result_boundary":
            self.result_select(final_block, True, None)
        elif final_block["kind"] == "set_body":
            self.set_select(final_block, True, None)
        elif final_block["kind"] == "values_body":
            self.values_select(final_block, True, None)
        else:
            self.row_select(final_block, True, None)
        self.canonical_zeros()


def _decode_fixed_public(document, limits):
    return _FixedDecoder(document, limits).run()
