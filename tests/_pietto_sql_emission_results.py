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
    never_none,
)
from _pietto_sql_emission_document import _keys, _reference, _temporal_carrier
from _pietto_sql_emission_state import _State


class _Results(_State):
    def result_order_key(self, alias, incoming, distinct, grouped):
        """One ORDER BY key of a result body: a column of its projection."""
        shown_token = None
        if self.peek() == "float_key_open":
            shown_token, _ = self.take("syntax", "float_key_open", "ANY_VALUE(")
        scope_token, scope_alias = self.take("identifier", "order_scope")
        port = scope_token["subject"]
        _need(
            scope_alias == alias and port["kind"] == "result_port",
            "an ORDER key reads the result scope through a result port",
        )
        qualifier, _ = self.take("syntax", "order_qualifier", ".")
        item = qualifier["subject"]
        _need(item["kind"] == "order_item", "ORDER item subject kind")
        column_token, column_name = self.take("identifier", "order_column")
        matches = [
            column
            for column in incoming
            if column["name"] == column_name
            and column["terminal"] == column_token["subject"]
        ]
        _need(len(matches) == 1, "an ORDER key is one established column")
        read = matches[0]
        if shown_token is not None:
            _need(shown_token["subject"] == item, "a shown Float key")
            self.take("syntax", "float_key_close", ")", item)
        # PostgreSQL orders a DISTINCT only by its columns as they are written.
        _need(
            self.one_zero(item)
            == (
                distinct is not None
                and not grouped
                and read.get("group") is None
                and _float_key(read["realization"])
            ),
            "an ORDER key of a DISTINCT",
        )
        _need(
            (shown_token is not None)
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
                    "kind": "pg_uuid" if self.family == "postgres" else "my_uuid_bytes"
                },
            ),
            "relation ORDER comparison domain",
        )
        _need(
            distinct is None or not read["helper"],
            "DISTINCT ORDER keys are visible quotient columns",
        )
        return {"item": item, "port": port, "read": read}

    def sorted_column(self):
        """A column of the derived table that a MySQL statement sorts: its subject and name."""
        scope, _ = self.take("identifier", "sorted_scope", "__pietto_order")
        self.take("syntax", "sorted_qualifier", ".", scope["subject"])
        _, name = self.take("identifier", "sorted_column", None, scope["subject"])
        return scope["subject"], name

    def result_select(self, block, final, cte_terminals, inline=False):
        """One result body: DISTINCT, the carried visible tuple, ORDER BY, LIMIT.

        The stage law is re-derived from the token order alone: the body reads
        its own closed projection, DISTINCT precedes the columns, ORDER BY
        follows the scan and LIMIT closes the body; every ORDER key is a quoted
        carried column of the stage alias, never an ordinal or a label. Result
        ports are counted independently from the projection width, so a terminal
        cannot silently skip a boundary.
        """
        _need(block["kind"] == "result_boundary", "result body scope")
        select, _ = self.take("syntax", "select", "SELECT ", block)
        # The outer SELECT sorts the final rows or adds the constant after DISTINCT.
        marked = (
            self.family == "mysql" and not final and select["start"] in self.row_selects
        )
        outputs = []
        while self.peek() == "sorted_scope" or outputs and self.peek() == "separator":
            separator = None
            if outputs:
                separator, _ = self.take("syntax", "separator", ", ")
            export, name = self.sorted_column()
            _need(separator is None or separator["subject"] == export, "separator")
            self.take("syntax", "alias", " AS ", export)
            _, label = self.take("identifier", "label", None, export)
            outputs.append((export, name, label))
        if outputs:
            self.take("syntax", "sorted_open", " FROM (", block)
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
                group = self.result_group(
                    final, len(parsed) if final else self.next_place()
                )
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
            shown_token = None
            if self.peek() == "float_key_open":
                shown_token, _ = self.take("syntax", "float_key_open", "ANY_VALUE(")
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
            if shown_token is not None:
                _need(shown_token["subject"] == export, "a shown Float key")
                self.take("syntax", "float_key_close", ")", export)
            one_zero = self.one_zero(export)
            alias_token, _ = self.take("syntax", "alias", " AS ")
            _need(alias_token["subject"] == export, "result column alias subject")
            if outputs:
                _, name_there = self.take("identifier", "sorted_name", None, export)
                _need(
                    len(parsed) < len(outputs)
                    and outputs[len(parsed)][:2] == (export, name_there)
                    and name_there == f"c{len(parsed)}",
                    "a sorted column",
                )
                label = outputs[len(parsed)][2]
            else:
                _, label = self.take("identifier", "label", None, export)
            _need(separator is None or separator["subject"] == export, "separator")
            parsed.append(
                {
                    "port": projection_port,
                    "export": export,
                    "name": name,
                    "label": label,
                    "alias": carry_alias,
                    "shown": shown_token is not None,
                    "one_zero": one_zero,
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
            _need(
                separator["subject"] == ordinal["order"]
                and re.fullmatch(r"c(0|[1-9][0-9]*)", ordinal["name"]) is not None,
                "ordinal column",
            )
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
        _need(self.scope_named(alias, f"t{block['position']}"), "result scope spelling")
        if not inline_source:
            self.copy_columns(name, copied)
        incoming = source_body["outgoing"]
        # The projection's own columns, those that are left out too, and its hidden ones.
        width = source_body["width"]
        visible_width = width - source_body["helpers"]
        places = [
            slot if final else self.place(item["label"])
            for slot, item in enumerate(parsed)
        ]
        ports = [item["port"] for item in parsed]
        visible = [
            column
            for column in incoming
            if not column["helper"] and column["terminal"] in ports
        ]
        whole = final or distinct is not None or self.peek() == "distinct_group_by"
        _need(
            places == sorted(set(places))
            and places[-1] < visible_width
            and [column["name"] for column in visible] == [f"c{i}" for i in places]
            and (not whole or len(places) == visible_width),
            "result column labels",
        )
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
            "the result tuple is the visible projection, in order",
        )
        grouped = self.peek() == "distinct_group_by"
        counted, keyed = False, []
        if grouped:
            # MySQL groups a DISTINCT with a Float by all of its columns, counts the rows
            # of one that it must not take from the keys of an index, and groups an
            # ordered one of its last SELECT.
            _need(distinct is None, "one DISTINCT")
            token, _ = self.take("syntax", "distinct_group_by", " GROUP BY ")
            distinct = token["subject"]
            _need(distinct["kind"] == "distinct", "DISTINCT subject kind")
            ports = [item["port"] for item in parsed]
            for position in range(len(parsed)):
                separator = None
                if position:
                    separator, _ = self.take("syntax", "distinct_separator", ", ")
                scope, _ = self.take("identifier", "distinct_scope", alias)
                _need(scope["subject"] in ports, "a DISTINCT output")
                output = ports.index(scope["subject"])
                item, export = parsed[output], parsed[output]["export"]
                _need(separator is None or separator["subject"] == export, "separator")
                self.take("syntax", "distinct_qualifier", ".", export)
                self.take("identifier", "distinct_column", item["name"], item["port"])
                keyed.append(output)
                if _mysql_float_key(visible[output]["realization"]):
                    self.take("syntax", "float_key_zero", " + 0e0", export)
            counted = self.peek() == "distinct_having"
            if counted:
                self.take("syntax", "distinct_having", " HAVING COUNT(*) > 0", distinct)
        floats = [
            column.get("group") is None and _mysql_float_key(column["realization"])
            for column in visible
        ]
        _need(
            not (counted and any(floats))
            and all(
                item.get("shown", False) == (grouped and is_float)
                for item, is_float in zip(parsed, floats, strict=True)
            ),
            "a MySQL DISTINCT with a Float has one zero",
        )
        _need(
            all(
                item.get("one_zero", False)
                == (
                    distinct is not None
                    and column.get("group") is None
                    and _float_key(column["realization"])
                )
                for item, column in zip(parsed, visible, strict=True)
            ),
            "a DISTINCT Float shows one zero",
        )
        _need(
            distinct is None or all(c.get("group") is None for c in visible),
            "a DISTINCT body never compares a nested group",
        )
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
                key, direction, written = self.order_key(
                    lambda: self.result_order_key(alias, incoming, distinct, grouped),
                    "order_direction",
                )
                item = key["item"]
                _need(
                    not order_items
                    or (separator is not None and separator["subject"] == item),
                    "ORDER separator subject",
                )
                end = self.lexical[self.cursor - 1][0]["end"]
                self.expected_ranges.append(("order_item", item, start, end))
                order_items.append(
                    key
                    | {
                        "direction": direction,
                        "written": written,
                        "nulls": self.null_place(
                            written, direction, never_none(key["read"])
                        ),
                    }
                )
                if self.peek() != "order_separator":
                    break
        _need(
            all(
                any(entry["read"] is column for entry in order_items)
                for column in incoming
                if column["helper"]
            ),
            "an ORDER key reads each hidden column",
        )
        limit = None
        if self.peek() == "limit":
            token, _ = self.take("syntax", "limit", " LIMIT ")
            limit_ref = token["subject"]
            _need(limit_ref["kind"] == "result_limit", "LIMIT subject kind")
            _, text = self.take("literal", "limit_value", None, limit_ref)
            _need(re.fullmatch(r"0|[1-9][0-9]*", text) is not None, "LIMIT spelling")
            limit = {"limit": limit_ref, "value": int(text)}
        # MySQL gives DISTINCT rows in the order of a temporary table, unless it sorts
        # them after: outside a derived table, or as groups where they have a key and no
        # LIMIT.
        sorts = self.family == "mysql" and final and order_ref is not None
        by_group = any(floats) or counted
        names = [column["name"] for column in visible]
        ordered = order_items if distinct is not None else []
        read = [names.index(entry["read"]["name"]) for entry in ordered]
        first = read if grouped and not by_group else []
        _need(
            keyed == list(dict.fromkeys([*first, *range(len(parsed) * grouped)])),
            "a DISTINCT groups by its outputs, those that it is sorted by first",
        )
        _need(
            grouped >= (distinct is not None and by_group)
            and (not grouped or by_group or sorts and limit is None)
            and len(outputs)
            == len(parsed)
            * (distinct is not None and (sorts or marked) and not grouped),
            "a MySQL DISTINCT is sorted or marked after it",
        )
        if outputs:
            self.take("syntax", "sorted_close", ") AS ", block)
            self.take("identifier", "sorted_table", "__pietto_order", block)
        if outputs and sorts:
            self.take("syntax", "order_by", " ORDER BY ", order_ref)
            for position, entry in enumerate(order_items):
                item = entry["item"]
                if position:
                    self.take("syntax", "order_separator", ", ", item)
                start = self.lexical[self.cursor][0]["start"]
                written = self.order_key(self.sorted_column, "order_direction", item)
                _need(
                    written
                    == (
                        (item, f"c{read[position]}"),
                        entry["direction"],
                        entry["written"],
                    ),
                    "the second ORDER BY restates the first",
                )
                end = self.lexical[self.cursor - 1][0]["end"]
                self.expected_ranges.append(("order_item", item, start, end))
        stored = distinct is not None or limit is not None
        if ordinal is not None:
            _need(
                distinct is None
                and not final
                and ordinal["name"] == f"c{visible_width}"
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
        total_width = width + visible_width + (stage_count - 1) * 2 * visible_width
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
            cursor_position = (
                anchor[0]["position"] - places[0] - (total_width - visible_width)
            )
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
                for i in range(visible_width)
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
            cursor_position += width + visible_width
            width = visible_width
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
            _need(anchor == [terminals[i] for i in places], "declared result terminals")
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
                # For a non-null field both authored placements have identical SQL.
                nullable = not never_none(entry["read"])
                evidence = (
                    None
                    if inline
                    else (
                        "result",
                        {
                            "direction": entry["direction"],
                            "nulls": (entry["nulls"],)
                            if nullable
                            else ("first", "last"),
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
                if nullable:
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
        for position in places:
            self.row_generated.append(
                ("result_terminal_column", terminals[position], "R03", "naming", None)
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
        for position, item, column in zip(places, parsed, visible, strict=True):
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
            _need(not (final and column.get("untyped")), "a result without its type")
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
            "width": visible_width,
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
        if self.family == "postgres" and self.guarded and limit is None:
            body["passed"] = visible
        self.row_bodies.append(body)
        _need(
            sum(len(c["group"]["carriers"]) if c.get("group") else 1 for c in columns)
            + (ordinal is not None)
            <= self.limits["columns"],
            "physical result width",
        )
        return body
