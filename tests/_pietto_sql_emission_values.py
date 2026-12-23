"""The fixed decoder's VALUES and table-function family."""

from __future__ import annotations

import math
import re
from typing import Any, cast

from _pietto_sql_emission import _need, encoded
from _pietto_sql_emission_document import _keys
from _pietto_sql_emission_parameters import _fixed_payload, _fixed_physical
from _pietto_sql_emission_state import _State


class _Values(_State):
    def values_cell(self, tag, token):
        """One fixed cell token, decoded by its declared tag alone."""
        if token == "NULL":
            return None
        if tag == "Bool":
            _need(token in {"TRUE", "FALSE"}, "VALUES Bool cell")
            return token == "TRUE"
        if tag == "Int":
            return _fixed_payload("Int", token)
        if tag == "Float":
            if self.family == "postgres":
                _need(token.startswith("'") and token.endswith("'"), "VALUES Float")
                spelling = token[1:-1]
            else:
                _need("e" in token, "VALUES Float exponent")
                spelling = token[:-2] if token.endswith("e0") else token
            value = float(spelling)
            _need(math.isfinite(value) and repr(value) == spelling, "VALUES Float")
            return value
        if self.family == "postgres":
            _need(re.fullmatch(r"E'(?:\\[0-3][0-7]{2})*'", token) is not None)
            value = bytes(
                int(token[i + 1 : i + 4], 8) for i in range(2, len(token) - 1, 4)
            ).decode()
            _need("\0" not in value, "VALUES PostgreSQL text NUL")
            return value
        _need(re.fullmatch(r"X'(?:[0-9a-f]{2})*'", token) is not None)
        return bytes.fromhex(token[2:-1]).decode()

    def values_anchor_close(self, tag):
        physical = _fixed_physical(self.family, tag)
        close = (
            " AS "
            + {
                "pg_bool": "pg_catalog.bool",
                "pg_int8": "pg_catalog.int8",
                "pg_float8": "pg_catalog.float8",
                "pg_text": "pg_catalog.text",
                "my_signed_bool": "SIGNED",
                "my_signed_int": "SIGNED",
                "my_double": "DOUBLE",
                "my_utf8mb4_text": "CHAR CHARACTER SET utf8mb4",
            }[physical]
            + ")"
        )
        if tag == "Text":
            close += (
                ' COLLATE "C"'
                if self.family == "postgres"
                else " COLLATE utf8mb4_0900_bin"
            )
        return physical, close

    def values_cast(self, tag):
        """One `CAST(<cell> AS <declared type>)`, returning its decoded cell."""
        token, _ = self.take("syntax", "anchor_open", "CAST(")
        column = token["subject"]
        _need(column["kind"] == "values_column", "VALUES cell column subject")
        literal, text = self.take("literal", tag, None, column)
        _, close = self.values_anchor_close(tag)
        self.take("syntax", "anchor_close", close, column)
        return self.values_cell(tag, text)

    def function_select(self, block, final, cte_terminals):
        """One table-function CTE: its one column read from the qualified call.

        The identity, the three CAST values and the row bound are decoded from
        the tokens alone and must equal the published requirement evidence.
        """
        _need(
            self.family == "postgres" and not final, "a PostgreSQL table-function CTE"
        )
        reference = self.ref("values_column", self.row_counts["values_column"])
        _need(
            self.values_evidence.get(encoded(reference))
            == [{"position": 0, "tag": "Int", "nullable": False}],
            "the table-function column is Int",
        )
        self.take("syntax", "select", "SELECT ", block)
        _, binding = self.take("identifier", "function_scope", None, reference)
        self.take("syntax", "function_qualifier", ".", reference)
        self.take("identifier", "function_column", binding, reference)
        self.take("syntax", "from", " FROM ", block)
        self.take("syntax", "function", "pg_catalog.generate_series", block)
        self.take("syntax", "function_open", "(", block)
        values = []
        for position in range(3):
            if position:
                self.take("syntax", "separator", ", ", block)
            self.take("syntax", "anchor_open", "CAST(", block)
            _, text = self.take("literal", "Int", None, block)
            values.append(_fixed_payload("Int", text))
            self.take("syntax", "anchor_close", " AS pg_catalog.int8)", block)
        self.take("syntax", "function_close", ") AS ", block)
        self.take("identifier", "function_alias", binding, block)
        self.take("syntax", "function_columns_open", "(", block)
        self.take("identifier", "function_column_alias", binding, reference)
        self.take("syntax", "function_columns_close", ")", block)
        start, stop, step = values
        _need(step != 0, "a nonzero step")
        rows = (
            0
            if (step > 0 and start > stop) or (step < 0 and start < stop)
            else abs(stop - start) // abs(step) + 1
        )
        _need(rows <= 1 << 20, "the static row bound")
        evidence = {
            "function": "pg_catalog.generate_series("
            "pg_catalog.int8,pg_catalog.int8,pg_catalog.int8)",
            "arguments": [str(value) for value in values],
            "rows": rows,
        }
        _need(
            self.function_evidence.get(encoded(block)) == [evidence],
            "published table-function evidence",
        )
        (terminal,) = self.result_ports(block, "function", 1, cte_terminals)
        self.row_counts["values_column"] += 1
        _need(cte_terminals == [terminal], "declared table-function terminal")
        self.row_generated.append(("table_function", block, "R04", "naming", evidence))
        self.row_generated.append(
            (
                "values_column",
                reference,
                "R02",
                [],
                {"position": 0, "tag": "Int", "nullable": False},
            )
        )
        realization = {
            "tag": "Int",
            "storage": {"kind": "pg_int8"},
            "nullable": False,
            "domain": {
                "kind": "int_range",
                "min": str(-(1 << 63)),
                "max": str((1 << 63) - 1),
            },
            "proven_int_range": (-(1 << 63), (1 << 63) - 1),
        }
        self.row_generated.append(("read_only_select_bytes", None, "R23", [], None))
        self.result_nodes[0] += 2 + 1 + 3
        body = {
            "block": block,
            "columns": [
                {
                    "label": "c0",
                    "export": None,
                    "terminal": terminal,
                    "realization": realization,
                    "field": None,
                    "literal": None,
                    "root": None,
                    "position": 0,
                    "origin": None,
                }
            ],
            "outgoing": [
                {
                    "name": "c0",
                    "terminal": terminal,
                    "source_port": None,
                    "realization": realization,
                    "field": None,
                    "literal": None,
                    "origin": None,
                    "helper": False,
                }
            ],
            "projection": True,
            "final": False,
            "definition": self.next_row_definition(),
            "scan": {"kind": "values"},
            "header": cte_terminals,
            "deferred": [],
            "helpers": 0,
            "values": True,
            "stored": True,
        }
        self.row_bodies.append(body)
        return body

    def values_select(self, block, final, cte_terminals):
        """One VALUES unit: typed fixed rows, every alias written by the SQL.

        Column tags come from the published declared-column evidence; each cell
        is decoded from its own literal token under its CAST, and the realization
        of every column is re-derived from those cells alone.
        """
        _need(block["kind"] == "values_body", "VALUES body scope")
        if encoded(block) in self.function_evidence:
            return self.function_select(block, final, cte_terminals)
        base = self.row_counts["values_column"]
        columns_seen: list[dict[str, Any]] = []
        rows: list[list[Any]] = []
        labelled = self.peek() == "select"
        scope_name = f"v{block['position']}"

        def declared(position):
            reference = self.ref("values_column", base + position)
            evidence = self.values_evidence.get(encoded(reference))
            _need(
                type(evidence) is list and len(evidence) == 1,
                "declared VALUES column evidence",
            )
            item = cast(dict[str, Any], cast(list, evidence)[0])
            _keys(item, ("position", "tag", "nullable"))
            _need(
                item["position"] == position
                and item["tag"] in {"Bool", "Int", "Float", "Text"}
                and type(item["nullable"]) is bool,
                "declared VALUES column",
            )
            return reference, item["tag"], item["nullable"]

        if labelled:
            self.take("syntax", "select", "SELECT ", block)
            while True:
                position = len(columns_seen)
                reference, tag, nullable = declared(position)
                if position:
                    self.take("syntax", "separator", ", ", reference)
                if self.peek() == "values_scope":
                    self.take("identifier", "values_scope", scope_name, reference)
                    self.take("syntax", "values_qualifier", ".", reference)
                    self.take("identifier", "values_column", f"c{position}", reference)
                    empty = False
                else:
                    _need(self.values_cast(tag) is None, "a zero-row column is NULL")
                    empty = True
                self.take("syntax", "alias", " AS ", reference)
                label_token, label = self.take("identifier", "label")
                export = label_token["subject"]
                _need(export["kind"] == "export", "VALUES label export kind")
                columns_seen.append(
                    {
                        "reference": reference,
                        "tag": tag,
                        "nullable": nullable,
                        "label": label,
                        "export": export,
                        "empty": empty,
                    }
                )
                if self.peek() != "separator":
                    break
            width = len(columns_seen)
            _need(len({c["empty"] for c in columns_seen}) == 1, "one VALUES spelling")
            if columns_seen[0]["empty"]:
                self.take("syntax", "values_empty", " WHERE FALSE", block)
            else:
                _need(final, "only a selected VALUES statement labels its table")
                self.take("syntax", "values_open", " FROM (", block)
        else:
            # A VALUES CTE is as wide as its own column list; the columns of a
            # later VALUES body of the statement follow its columns directly.
            _need(cte_terminals is not None, "VALUES CTE column list")
            width = len(cast(list, cte_terminals))
            columns_seen = [
                dict(
                    zip(
                        ("reference", "tag", "nullable"),
                        declared(position),
                        strict=True,
                    ),
                    label=f"c{position}",
                    export=None,
                    empty=False,
                )
                for position in range(width)
            ]
        _need(width > 0, "a VALUES body declares columns")
        if not columns_seen[0]["empty"]:
            self.take("syntax", "values", "VALUES ", block)
            while True:
                if rows:
                    self.take("syntax", "values_row_separator", ", ", block)
                self.take(
                    "syntax",
                    "values_row_open",
                    "(" if self.family == "postgres" else "ROW(",
                    block,
                )
                row = []
                for position, column in enumerate(columns_seen):
                    if position:
                        self.take("syntax", "separator", ", ", column["reference"])
                    value = self.values_cast(column["tag"])
                    _need(
                        value is not None or column["nullable"],
                        "a NULL cell needs a nullable column",
                    )
                    row.append(value)
                self.take("syntax", "values_row_close", ")", block)
                rows.append(row)
                if self.peek() != "values_row_separator":
                    break
            if final:
                self.take("syntax", "values_close", ") AS ", block)
                self.take("identifier", "values_alias", scope_name, block)
                self.take("syntax", "values_columns_open", " (", block)
                for position, column in enumerate(columns_seen):
                    if position:
                        self.take("syntax", "separator", ", ", column["reference"])
                    self.take(
                        "identifier",
                        "values_column_alias",
                        f"c{position}",
                        column["reference"],
                    )
                self.take("syntax", "values_columns_close", ")", block)
        _need(len(rows) <= 1000 and width <= 64, "VALUES static bounds")
        if not final:
            _need(
                [c["label"] for c in columns_seen] == [f"c{i}" for i in range(width)],
                "VALUES CTE column labels",
            )
        terminals = self.result_ports(block, "values", width, cte_terminals)
        self.row_counts["values_column"] += width
        if cte_terminals is not None:
            _need(cte_terminals == terminals, "declared VALUES terminals")
        encoding = [
            i for i in self.statements if self.premises[i]["key"] == "client_encoding"
        ]
        self.row_generated.append(
            (
                "values_rows",
                block,
                "R04",
                "naming",
                {"rows": len(rows), "columns": width},
            )
        )
        outgoing, published = [], []
        for position, column in enumerate(columns_seen):
            tag = column["tag"]
            present = [row[position] for row in rows if row[position] is not None]
            proven = None
            if tag == "Int":
                low, high = (
                    (min(present), max(present))
                    if present
                    else (-(1 << 63), (1 << 63) - 1)
                )
                domain: dict[str, Any] = {
                    "kind": "int_range",
                    "min": str(low),
                    "max": str(high),
                }
                proven = (-(1 << 63), (1 << 63) - 1)
            elif tag == "Text":
                domain = {
                    "kind": "text",
                    "max_characters": max((len(v) for v in present), default=0),
                    "encoding": "UTF8" if self.family == "postgres" else "utf8mb4",
                    "collation": "C"
                    if self.family == "postgres"
                    else "utf8mb4_0900_bin",
                    "padding": "NO PAD",
                }
            elif tag == "Float":
                domain = {"kind": "finite_float", "format": "binary64"}
            else:
                domain = {"kind": "bool01"}
            realization = {
                "tag": tag,
                "storage": {"kind": _fixed_physical(self.family, tag)},
                "nullable": column["nullable"],
                "domain": domain,
            }
            if proven is not None:
                realization["proven_int_range"] = proven
            self.row_generated.append(
                (
                    "values_column",
                    column["reference"],
                    "R02",
                    encoding if tag == "Text" else [],
                    {"position": position, "tag": tag, "nullable": column["nullable"]},
                )
            )
            outgoing.append(
                {
                    "name": f"c{position}",
                    "terminal": terminals[position],
                    "source_port": None,
                    "realization": realization,
                    "field": None,
                    "literal": None,
                    "origin": None,
                    "helper": False,
                }
            )
            published.append(
                {
                    "label": column["label"],
                    "export": column["export"],
                    "terminal": terminals[position],
                    "realization": realization,
                    "field": None,
                    "literal": None,
                    "root": None,
                    "position": position,
                    "origin": None,
                }
            )
            if final:
                _need(
                    position < len(self.document["columns"]), "published VALUES columns"
                )
                expected = {
                    "ordinal": position,
                    "label": column["label"],
                    "logical_type": {
                        "kind": "builtin",
                        "name": tag,
                        "parameters": None,
                    },
                    "nullable": column["nullable"],
                    "representation": {
                        "storage": realization["storage"],
                        "nullable": column["nullable"],
                        "domain": domain,
                    },
                    "correspondence": {
                        "export": column["export"],
                        "sql_symbol": position + 1,
                    },
                }
                _need(
                    encoded(self.document["columns"][position]) == encoded(expected),
                    "VALUES output published",
                )
        if final:
            _need(len(self.document["columns"]) == width, "published VALUES columns")
        self.row_generated.append(("read_only_select_bytes", None, "R23", [], None))
        self.result_nodes[0] += 2 + width * (1 + len(rows))
        body = {
            "block": block,
            "columns": published,
            "outgoing": outgoing,
            "projection": True,
            "final": final,
            "definition": self.next_row_definition(),
            "scan": {"kind": "values"},
            "header": cte_terminals,
            "deferred": [],
            "helpers": 0,
            "values": True,
            "stored": bool(rows),
        }
        self.row_bodies.append(body)
        return body
