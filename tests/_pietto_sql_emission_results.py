"""The fixed decoder's result family: ORDER BY and LIMIT."""

from __future__ import annotations

import re

from _pietto_sql_emission import (
    _float_key,
    _mysql_float_key,
    _need,
    _pg_float_key,
    encoded,
    FINITE_FLOAT,
    FLOAT_STORAGE,
    GROUPING_TAGS,
)
from _pietto_sql_emission_document import _keys, _reference, _temporal_carrier
from _pietto_sql_emission_state import _State


class _Results(_State):
    def result_select(self, block, final, cte_terminals, inline=False):
        """One result body: DISTINCT, the carried visible tuple, ORDER BY, LIMIT.

        The stage law is re-derived from the token order alone: the body reads
        its own closed projection, DISTINCT precedes the columns, ORDER BY
        follows the scan and LIMIT closes the body; every ORDER key is a quoted
        carried column of the stage alias, never an ordinal or a label, and no
        NULLS spelling exists. Result ports are counted independently from the
        projection width, so a terminal cannot silently skip a boundary.
        """
        _need(block["kind"] == "result_boundary", "result body scope")
        self.take("syntax", "select", "SELECT ", block)
        distinct = None
        if self.peek() == "distinct":
            token, _ = self.take("syntax", "distinct", "DISTINCT ")
            distinct = token["subject"]
            _need(distinct["kind"] == "distinct", "DISTINCT subject kind")
        parsed = []
        while True:
            separator = None
            if parsed:
                separator, _ = self.take("syntax", "separator", ", ")
            if self.following("result_carry_scope", "qualifier"):
                # Phase71 S08: a carried nested group, its count then arrays.
                group = self.result_group(final, len(parsed))
                _need(
                    separator is None or separator["subject"] == group["export"],
                    "separator",
                )
                parsed.append(group)
                if self.peek() != "separator" or self.following(
                    "separator", "ordinal_window"
                ):
                    break
                continue
            shown = None
            if self.peek() == "float_key_open":
                shown, _ = self.take("syntax", "float_key_open", "ANY_VALUE(")
            scope_token, carry_alias = self.take("identifier", "result_carry_scope")
            projection_port = scope_token["subject"]
            _need(projection_port["kind"] == "result_port", "result carry port kind")
            qualifier, _ = self.take("syntax", "result_carry_qualifier", ".")
            export = qualifier["subject"]
            _need(export["kind"] == "export", "result carry export kind")
            column_token, name = self.take("identifier", "result_carry_column")
            _need(
                column_token["subject"] == projection_port,
                "a result column reads exactly its own projection port",
            )
            if shown is not None:
                _need(shown["subject"] == export, "a shown Float key")
                self.take("syntax", "float_key_close", ")", export)
            alias_token, _ = self.take("syntax", "alias", " AS ")
            _need(alias_token["subject"] == export, "result column alias subject")
            _, label = self.take("identifier", "label", None, export)
            _need(separator is None or separator["subject"] == export, "separator")
            _need(final or label == f"c{len(parsed)}", "result column label")
            parsed.append(
                {
                    "port": projection_port,
                    "export": export,
                    "name": name,
                    "label": label,
                    "alias": carry_alias,
                    "shown": shown is not None,
                }
            )
            if self.peek() != "separator" or self.following(
                "separator", "ordinal_window"
            ):
                break
        ordinal = None
        if self.following("separator", "ordinal_window"):
            # Phase71 S08: a collected terminal's private ordinal column.
            separator, _ = self.take("syntax", "separator", ", ")
            ordinal = self.ordinal_parse()
            _need(separator["subject"] == ordinal["order"], "ordinal separator")
        from_token, _ = self.take("syntax", "from", " FROM ")
        producer = from_token["subject"]
        _need(producer["kind"] == "select_block", "result producer kind")
        inline_source = self.peek() == "inline_open"
        name = copied = None
        if inline_source:
            _need(inline)
            self.take("syntax", "inline_open", "(", producer)
            source_body = self.row_select(producer, False, None, inline=True)
            self.take("syntax", "inline_close", ")", producer)
        else:
            name, copied = self.read_cte("stage_reference", producer)
            source_body = self.row_ctes.get(name)
        _need(
            source_body is not None
            and source_body["block"] == producer
            and source_body["projection"]
            and not source_body["final"]
            and (inline_source or source_body is self.row_bodies[-1]),
            "a result body reads its own immediately preceding closed projection",
        )
        assert source_body is not None
        alias_token, _ = self.take("syntax", "alias", " AS ")
        _need(alias_token["subject"] == block, "result scope binding")
        _, alias = self.take("identifier", "result_scope", None, block)
        _need(alias == f"t{block['position']}", "result scope spelling")
        if not inline_source:
            self.copy_columns(name, copied)
        incoming = source_body["outgoing"]
        visible = [column for column in incoming if not column["helper"]]
        _need(
            len(parsed) == len(visible)
            and all(
                item["alias"] == alias
                and item["name"] == column["name"]
                and item["port"] == column["terminal"]
                and (item.get("carriers") is None) == (column.get("group") is None)
                and (
                    item.get("carriers") is None
                    or [c["name"] for c in item["carriers"]]
                    == [c["name"] for c in column["group"]["carriers"]]
                    and [c["subject"] for c in item["carriers"]]
                    == [c["subject"] for c in column["group"]["carriers"]]
                )
                for item, column in zip(parsed, visible, strict=True)
            ),
            "the result tuple is exactly the visible projection, in order",
        )
        grouped = self.peek() == "distinct_group_by"
        counted = False
        if grouped:
            # MySQL groups a DISTINCT with a Float by all of its columns, and counts
            # the rows of one that it must not take from the keys of an index.
            _need(distinct is None, "one DISTINCT")
            token, _ = self.take("syntax", "distinct_group_by", " GROUP BY ")
            distinct = token["subject"]
            _need(distinct["kind"] == "distinct", "DISTINCT subject kind")
            for position, item in enumerate(parsed):
                export = item["export"]
                if position:
                    self.take("syntax", "distinct_separator", ", ", export)
                self.take("identifier", "distinct_scope", alias, item["port"])
                self.take("syntax", "distinct_qualifier", ".", export)
                self.take("identifier", "distinct_column", item["name"], item["port"])
                if _mysql_float_key(visible[position]["realization"]):
                    self.take("syntax", "float_key_zero", " + 0e0", export)
            counted = self.peek() == "distinct_having"
            if counted:
                self.take("syntax", "distinct_having", " HAVING COUNT(*) > 0", distinct)
        floats = [
            column.get("group") is None and _mysql_float_key(column["realization"])
            for column in visible
        ]
        _need(
            grouped == (distinct is not None and (any(floats) or counted))
            and not (counted and any(floats))
            and all(
                item.get("shown", False) == (grouped and is_float)
                for item, is_float in zip(parsed, floats, strict=True)
            ),
            "a MySQL DISTINCT with a Float has one zero",
        )
        _need(
            distinct is None or all(c.get("group") is None for c in visible),
            "a DISTINCT body never compares a nested group",
        )
        width = len(incoming)
        encoding = [
            i for i in self.statements if self.premises[i]["key"] == "client_encoding"
        ]
        order_items = []
        order_ref = None
        if self.peek() == "order_by":
            token, _ = self.take("syntax", "order_by", " ORDER BY ")
            order_ref = token["subject"]
            _need(order_ref["kind"] == "relation_order", "ORDER BY subject kind")
            while True:
                if order_items:
                    separator, _ = self.take("syntax", "order_separator", ", ")
                start = self.lexical[self.cursor][0]["start"]
                operation = (
                    self.take("syntax", "order_math_open")
                    if self.peek() == "order_math_open"
                    else None
                )
                shown = None
                if self.peek() == "float_key_open":
                    shown, _ = self.take("syntax", "float_key_open", "ANY_VALUE(")
                scope_token, scope_alias = self.take("identifier", "order_scope")
                port = scope_token["subject"]
                _need(
                    scope_alias == alias and port["kind"] == "result_port",
                    "an ORDER key reads the result scope through a result port",
                )
                qualifier, _ = self.take("syntax", "order_qualifier", ".")
                item = qualifier["subject"]
                _need(item["kind"] == "order_item", "ORDER item subject kind")
                _need(
                    not order_items
                    or (separator is not None and separator["subject"] == item),
                    "ORDER separator subject",
                )
                column_token, column_name = self.take("identifier", "order_column")
                matches = [
                    column
                    for column in incoming
                    if column["name"] == column_name
                    and column["terminal"] == column_token["subject"]
                ]
                _need(len(matches) == 1, "an ORDER key is one established column")
                read = matches[0]
                if shown is not None:
                    _need(shown["subject"] == item, "a shown Float key")
                    self.take("syntax", "float_key_close", ")", item)
                _need(
                    (shown is not None)
                    == (
                        grouped
                        and read.get("group") is None
                        and _mysql_float_key(read["realization"])
                    ),
                    "an ORDER key of a grouped DISTINCT",
                )
                _need(
                    read.get("group") is None
                    and (
                        read["realization"]["tag"] in ("Int", "Bool", "Text", "Decimal")
                        or _temporal_carrier(read["realization"], self.family)
                        # A finite Float orders by real value on both targets,
                        # a PostgreSQL distribution result too (E6).
                        or read["realization"]["tag"] == "Float"
                        and read["realization"]["storage"]
                        == {"kind": FLOAT_STORAGE[self.family]}
                        and read["realization"]["domain"] == FINITE_FLOAT
                        or self.family == "postgres"
                        and _pg_float_key(read["realization"])
                        or read["realization"]["tag"] == "UUID"
                        and read["realization"]["storage"]
                        == {
                            "kind": "pg_uuid"
                            if self.family == "postgres"
                            else "my_uuid_bytes"
                        },
                    ),
                    "relation ORDER comparison domain",
                )
                _need(
                    distinct is None or not read["helper"],
                    "DISTINCT ORDER keys are visible quotient columns",
                )
                if operation is not None:
                    token, opening = operation
                    negative = (
                        "(-CAST("
                        if self.family == "postgres"
                        else "(CAST(0 AS SIGNED) - CAST("
                    )
                    _need(
                        final
                        and distinct is None
                        and token["subject"] == item
                        and read["realization"]["tag"] == "Int"
                        and opening in ("(CAST(", negative),
                        "computed ORDER input",
                    )
                    order_width = "BIGINT" if self.family == "postgres" else "SIGNED"
                    if opening == "(CAST(":
                        _, operator = self.take(
                            "syntax", "order_math_operator", subject=item
                        )
                        _need(
                            operator
                            in {f" AS {order_width}) {op} CAST(" for op in "+-*"},
                            "computed ORDER operator",
                        )
                        _, text = self.take("literal", "order_math_value", subject=item)
                        _need(
                            re.fullmatch(r"0|[1-9][0-9]{0,18}", text) is not None
                            and int(text) < 2**63,
                            "computed ORDER literal",
                        )
                    self.take(
                        "syntax", "order_math_close", f" AS {order_width}))", item
                    )
                direction_token, direction = self.take("syntax", "order_direction")
                _need(
                    direction in {" ASC", " DESC"}
                    and direction_token["subject"] == item,
                    "ORDER direction spelling",
                )
                self.expected_ranges.append(
                    ("order_item", item, start, direction_token["end"])
                )
                order_items.append(
                    {
                        "item": item,
                        "port": port,
                        "read": read,
                        "direction": direction.strip().lower(),
                    }
                )
                if self.peek() != "order_separator":
                    break
        limit = None
        if self.peek() == "limit":
            token, _ = self.take("syntax", "limit", " LIMIT ")
            limit_ref = token["subject"]
            _need(limit_ref["kind"] == "result_limit", "LIMIT subject kind")
            _, text = self.take("literal", "limit_value", None, limit_ref)
            _need(re.fullmatch(r"0|[1-9][0-9]*", text) is not None, "LIMIT spelling")
            limit = {"limit": limit_ref, "value": int(text)}
        stored = distinct is not None or limit is not None
        if ordinal is not None:
            _need(
                distinct is None
                and not final
                and ordinal["name"] == f"c{len(parsed)}"
                and self.ordinal_restates(
                    ordinal,
                    {"order_ref": order_ref, "order_items": order_items},
                    alias,
                    lambda entry: entry["read"]["name"],
                ),
                "a collected terminal's ordinal restates its ORDER",
            )
        # Independent result-port accounting: every boundary consumes its inputs
        # and re-publishes the visible outputs; the terminal is the last output.
        stage_count = sum(
            (distinct is not None, order_ref is not None, limit is not None)
        )
        _need(stage_count > 0, "result boundary chain")
        total_width = width + len(visible) + (stage_count - 1) * 2 * len(visible)
        anchor = cte_terminals
        if anchor is None and final:
            anchor = [
                column["correspondence"]["result_origin"]["terminal"]
                for column in self.document["columns"]
            ]
        if anchor is not None:
            _need(len(anchor) == len(visible), "result terminal width")
            for port in anchor:
                _reference(port)
            cursor_position = anchor[0]["position"] - (total_width - len(visible))
            _need(cursor_position >= 0, "result boundary span")
        else:
            prior = self.result_allocations.get(
                (encoded(block).decode(), "boundary_inputs")
            )
            cursor_position = (
                self.row_counts["result"] if prior is None else prior[0]["position"]
            )
        stages = []
        boundary_position = block["position"]
        for present, kind in (
            (distinct is not None, "distinct"),
            (order_ref is not None, "relation_ordering"),
            (limit is not None, "limit"),
        ):
            if not present:
                continue
            inputs = [
                self.ref("result_port", cursor_position + i) for i in range(width)
            ]
            outputs = [
                self.ref("result_port", cursor_position + width + i)
                for i in range(len(visible))
            ]
            boundary_ref = self.ref("result_boundary", boundary_position)
            self.result_ports(boundary_ref, "boundary_inputs", len(inputs), inputs)
            self.result_ports(boundary_ref, "boundary_outputs", len(outputs), outputs)
            stages.append(
                {
                    "kind": kind,
                    "boundary": self.ref("result_boundary", boundary_position),
                    "inputs": inputs,
                    "outputs": outputs,
                }
            )
            cursor_position += width + len(visible)
            width = len(visible)
            boundary_position += 1
        _need(stages and stages[0]["boundary"] == block, "result boundary chain")
        for entry in order_items:
            order_stage = [
                stage for stage in stages if stage["kind"] == "relation_ordering"
            ]
            _need(
                entry["port"] in order_stage[0]["inputs"],
                "an ORDER key binds an input port of its own boundary",
            )
        terminals = stages[-1]["outputs"]
        if anchor is not None:
            _need(anchor == terminals, "declared result terminals")
        quotient_base = self.row_counts["quotient_field"]
        if distinct is not None:
            self.row_counts["quotient_field"] += len(visible)
        if inline_source:
            self.row_generated.append(
                (
                    "inline_stage_use",
                    ("opaque", "inline_stage_use"),
                    "R11",
                    "naming",
                    None,
                )
            )
        else:
            self.row_generated.append(("stage_use", producer, "R03", "naming", None))
            self.row_generated.extend(
                ("stage_terminal", column, "R03", "naming", None)
                for column in source_body["header"]
            )
        if distinct is not None:
            _need(
                all(
                    column["realization"]["tag"] in GROUPING_TAGS
                    and (
                        column["realization"]["tag"] != "Float"
                        or _float_key(column["realization"])
                    )
                    for column in visible
                ),
                "DISTINCT comparison domain",
            )
            self.row_generated.append(
                ("distinct_quotient", distinct, "R18", [], {"fields": len(visible)})
            )
            for i, column in enumerate(visible):
                self.row_generated.append(
                    (
                        "quotient_field_comparison",
                        self.ref("quotient_field", quotient_base + i),
                        "R18",
                        encoding if column["realization"]["tag"] == "Text" else [],
                        None,
                    )
                )
        if order_ref is not None:
            self.row_generated.append(
                (
                    "relation_ordering",
                    order_ref,
                    "R19",
                    [],
                    None if inline else ("result", {"items": len(order_items)}),
                )
            )
            for entry in order_items:
                evidence = (
                    None
                    if inline
                    else (
                        "result",
                        {
                            "direction": entry["direction"],
                            "nulls": "target_defined",
                            "value_port": entry["port"],
                        },
                    )
                )
                self.row_generated.append(
                    (
                        "order_item",
                        entry["item"],
                        "R19",
                        encoding
                        if entry["read"]["realization"]["tag"] == "Text"
                        else [],
                        evidence,
                    )
                )
                value = entry["read"]
                # A carried computed value omits the posture exactly when its own
                # producer proof shows it non-null, as for a published column.
                claimed = value["realization"]["nullable"] is None and value.get(
                    "proof", False
                )
                if value["realization"]["nullable"] is not False and not claimed:
                    self.row_generated.append(
                        ("order_null_posture", entry["item"], "R19", [], evidence)
                    )
        if limit is not None:
            self.row_generated.append(
                (
                    "static_limit",
                    limit["limit"],
                    "R21",
                    [],
                    None if inline else {"value": limit["value"]},
                )
            )
        if not final and (order_ref is not None or limit is not None):
            self.row_generated.append(
                ("inner_result_boundary", block, "R21", "naming", None)
            )
        for terminal in terminals:
            self.row_generated.append(
                ("result_terminal_column", terminal, "R03", "naming", None)
            )
        if ordinal is not None:
            self.row_generated.append(("collect_ordinal", order_ref, "R27", [], None))
        self.row_generated.append(("read_only_select_bytes", None, "R23", [], None))
        self.result_nodes[0] += (
            (0 if distinct is None else 1)
            + len(order_items)
            + (0 if limit is None else 1)
        )
        outgoing, columns = [], []
        carriers = {}
        for position, (item, column) in enumerate(zip(parsed, visible, strict=True)):
            terminal = terminals[position]
            if column.get("group") is not None:
                group = column["group"]
                if final:
                    _need(position < len(self.document["columns"]), "published columns")
                    published = self.document["columns"][position]
                    correspondence = dict(published["correspondence"])
                    origin = correspondence.pop("result_origin", None)
                    _keys(origin, ("terminal", "projection_port", "stages"))
                    _need(
                        origin["terminal"] == terminal
                        and origin["projection_port"] == item["port"]
                        and origin["stages"]
                        == [
                            {
                                "kind": stage["kind"],
                                "boundary": stage["boundary"],
                                "input_port": stage["inputs"][position],
                                "output_port": stage["outputs"][position],
                                "quotient_field": None,
                            }
                            for stage in stages
                        ],
                        "nested result origin",
                    )
                    self.collect_output(
                        position,
                        item,
                        group["lateral"],
                        {**published, "correspondence": correspondence},
                        container_nullable=bool(column.get("nulled", False)),
                    )
                else:
                    carriers[position] = [c["subject"] for c in item["carriers"][1:]]
                renamed = {
                    **group,
                    "carriers": [{**c, "name": c["label"]} for c in item["carriers"]],
                }
                outgoing.append(
                    {
                        **column,
                        "name": f"c{position}",
                        "terminal": terminal,
                        "group": renamed,
                    }
                )
                columns.append(
                    {
                        "label": item["label"],
                        "export": item["export"],
                        "terminal": terminal,
                        "realization": None,
                        "field": None,
                        "literal": None,
                        "root": None,
                        "position": position,
                        "origin": None,
                        "group": renamed,
                    }
                )
                continue
            if final:
                _need(position < len(self.document["columns"]), "published columns")
                published = self.document["columns"][position]
                correspondence = dict(published["correspondence"])
                origin = correspondence.pop("result_origin", None)
                _keys(origin, ("terminal", "projection_port", "stages"))
                expected_stages = [
                    {
                        "kind": stage["kind"],
                        "boundary": stage["boundary"],
                        "input_port": stage["inputs"][position],
                        "output_port": stage["outputs"][position],
                        "quotient_field": self.ref(
                            "quotient_field", quotient_base + position
                        )
                        if stage["kind"] == "distinct"
                        else None,
                    }
                    for stage in stages
                ]
                _need(
                    origin["terminal"] == terminal
                    and origin["projection_port"] == item["port"]
                    and origin["stages"] == expected_stages,
                    "result origin",
                )
                stripped = {**published, "correspondence": correspondence}
                deferred = source_body["deferred"][position]
                (
                    inner_position,
                    node,
                    root,
                    read,
                    realization,
                    inner_block,
                    inner_terminal,
                    export,
                    scan,
                    inner_alias,
                    inner_origin,
                    bases,
                ) = deferred
                _need(inner_position == position and export == item["export"])
                self.row_output(
                    position,
                    item["label"],
                    node,
                    root,
                    read,
                    realization,
                    inner_block,
                    inner_terminal,
                    export,
                    scan,
                    inner_alias,
                    inner_origin,
                    published=stripped,
                    bases=bases,
                )
            outgoing.append(
                {
                    **column,
                    "name": f"c{position}",
                    "terminal": terminal,
                    "value": column.get("value", False) and not stored,
                }
            )
            columns.append(
                {
                    "label": item["label"],
                    "export": item["export"],
                    "terminal": terminal,
                    "realization": column["realization"],
                    "field": column["field"],
                    "literal": column["literal"],
                    "root": None,
                    "position": position,
                    "origin": column["origin"],
                }
            )
        if final:
            _need(len(self.document["columns"]) == len(columns), "published columns")
        body = {
            "block": block,
            "columns": columns,
            "outgoing": outgoing,
            "projection": True,
            "final": final,
            "definition": source_body["definition"],
            "scan": {"kind": "result", "body": source_body},
            "header": cte_terminals,
            "deferred": [],
            "helpers": 0,
            "result": True,
            "stored": True if stored else None,
            # Phase71 S08: what a Collect read of this terminal re-derives.
            "distinct": distinct,
            "order_ref": order_ref,
            "order_items": order_items,
            "visible_inputs": visible,
            "ordinal": None if ordinal is None else ordinal["order"],
            "carriers": carriers,
        }
        self.row_bodies.append(body)
        _need(
            sum(len(c["group"]["carriers"]) if c.get("group") else 1 for c in columns)
            + (ordinal is not None)
            <= self.limits["columns"],
            "physical result width",
        )
        return body
