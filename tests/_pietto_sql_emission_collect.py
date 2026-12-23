"""The fixed decoder's Collect and Unnest family."""

from __future__ import annotations

from _pietto_sql_emission import _need, encoded
from _pietto_sql_emission_document import _keys, _reference
from _pietto_sql_emission_state import _State


class _Collect(_State):
    def ordinal_parse(self):
        """Phase71 S08: ``ROW_NUMBER() OVER (ORDER BY <keys>) AS <name>``, one
        collected terminal's private sequence; its keys are checked against the
        ORDER they restate by the caller."""
        token, _ = self.take("syntax", "ordinal_window", "ROW_NUMBER() OVER (ORDER BY ")
        order = token["subject"]
        _need(order["kind"] == "relation_order", "ordinal ORDER subject kind")
        keys = []
        while True:
            separator = None
            if keys:
                separator, _ = self.take("syntax", "order_separator", ", ")
            scope_token, scope = self.take("identifier", "order_scope")
            qualifier, _ = self.take("syntax", "order_qualifier", ".")
            item = qualifier["subject"]
            _need(
                item["kind"] == "order_item"
                and (separator is None or separator["subject"] == item),
                "ordinal key subject",
            )
            column_token, name = self.take("identifier", "order_column")
            direction_token, direction = self.take("syntax", "order_direction")
            _need(
                direction in {" ASC", " DESC"} and direction_token["subject"] == item,
                "ordinal key direction",
            )
            keys.append(
                {
                    "item": item,
                    "port": scope_token["subject"],
                    "scope": scope,
                    "name": name,
                    "terminal": column_token["subject"],
                    "direction": direction.strip().lower(),
                }
            )
            if self.peek() != "order_separator":
                break
        self.take("syntax", "ordinal_window", ")", order)
        self.take("syntax", "alias", " AS ", order)
        _, name = self.take("identifier", "ordinal_column", None, order)
        _need(
            all(key["scope"] == keys[0]["scope"] for key in keys),
            "one ordinal reads one scope",
        )
        return {"order": order, "keys": keys, "scope": keys[0]["scope"], "name": name}

    def ordinal_restates(self, ordinal, terminal, scope, columns):
        """The ordinal keys are exactly the terminal's ORDER items, in order,
        read through ``scope`` by the column names ``columns`` gives them."""
        items = terminal["order_items"]
        return (
            terminal["order_ref"] is not None
            and ordinal["order"] == terminal["order_ref"]
            and ordinal["scope"] == scope
            and len(ordinal["keys"]) == len(items)
            and all(
                (key["item"], key["port"], key["terminal"], key["direction"])
                == (
                    entry["item"],
                    entry["port"],
                    entry["read"]["terminal"],
                    entry["direction"],
                )
                and key["name"] == columns(entry)
                for key, entry in zip(ordinal["keys"], items, strict=True)
            )
        )

    def collect_lateral(self, alias, incoming):
        """Phase71 S08: one Collect read, ``LEFT JOIN LATERAL (SELECT COUNT(*)
        AS "n", ARRAY_AGG(e.c<j> ORDER BY e.c<V>) AS "a<j>", ... FROM <terminal>
        AS e) AS g ON TRUE``, after the FROM of its parent body. The terminal is
        the collected let's ordered result body: a CTE, or a captured let's
        inline chain reading the parent row; a DISTINCT terminal is wrapped by
        its ordinal. Returns the lateral and its requirements, in order."""
        _need(self.family == "postgres", "a Collect read is PostgreSQL only")
        collect = self.lexical[self.cursor][0]["subject"]
        _need(collect["kind"] == "collect", "Collect lateral subject kind")
        self.take("syntax", "collect_lateral_open", " LEFT JOIN LATERAL (", collect)
        self.take("syntax", "select", "SELECT ", collect)
        self.take("syntax", "collect_count", "COUNT(*)", collect)
        self.take("syntax", "alias", " AS ", collect)
        self.take("identifier", "label", "n", collect)
        arrays = []
        while self.peek() == "separator":
            separator, _ = self.take("syntax", "separator", ", ")
            child = separator["subject"]
            _need(child["kind"] == "export", "Collect child subject kind")
            self.take("syntax", "collect_array", "ARRAY_AGG(", child)
            use_token, scope = self.take("identifier", "collect_reference")
            use = use_token["subject"]
            _need(
                use["kind"] == "expression_block_use"
                and scope == f"e{use['position']}",
                "Collect read scope",
            )
            self.take("syntax", "qualifier", ".", child)
            _, read = self.take("identifier", "collect_array", None, child)
            self.take("syntax", "collect_array_order", " ORDER BY ", child)
            self.take("identifier", "collect_reference", scope, use)
            self.take("syntax", "qualifier", ".", child)
            _, sequence = self.take("identifier", "ordinal_column", None, child)
            self.take("syntax", "collect_array", ")", child)
            self.take("syntax", "alias", " AS ", child)
            self.take("identifier", "label", f"a{len(arrays)}", child)
            arrays.append(
                {"child": child, "read": read, "sequence": sequence, "use": use}
            )
        _need(bool(arrays), "a Collect read has at least one child field")
        use = arrays[0]["use"]
        n = use["position"]
        _need(
            all(a["use"] == use for a in arrays)
            and len({encoded(a["child"]) for a in arrays}) == len(arrays),
            "one Collect read reads one terminal",
        )
        self.take("syntax", "from", " FROM ", collect)
        mark = len(self.row_generated)
        wrapper = None
        if self.peek() == "distinct_wrapper_open":
            self.take("syntax", "distinct_wrapper_open", "(", collect)
            self.take("syntax", "select", "SELECT ", collect)
            wrapped = []
            for position, entry in enumerate(arrays):
                if position:
                    self.take("syntax", "separator", ", ", entry["child"])
                self.take("identifier", "result_carry_scope", f"d{n}", entry["child"])
                self.take("syntax", "result_carry_qualifier", ".", entry["child"])
                _, source = self.take(
                    "identifier", "result_carry_column", None, entry["child"]
                )
                self.take("syntax", "alias", " AS ", entry["child"])
                self.take("identifier", "label", entry["read"], entry["child"])
                wrapped.append(source)
            separator, _ = self.take("syntax", "separator", ", ")
            wrapper = {"sources": wrapped, "ordinal": self.ordinal_parse()}
            _need(
                separator["subject"] == wrapper["ordinal"]["order"],
                "wrapper ordinal separator",
            )
            self.take("syntax", "from", " FROM ", collect)
        producer = self.lexical[self.cursor][0]["subject"]
        _need(producer["kind"] == "result_boundary", "a Collect read reads a result")
        inline = self.peek() == "inline_open"
        if inline:
            # A captured let is the derived relation of its own read; its
            # captured fields read this parent row.
            frame = {"alias": alias, "incoming": incoming}
            self.capture_frames.append(frame)
            self.take("syntax", "inline_open", "(", producer)
            terminal = self.result_select(producer, False, None, inline=True)
            self.take("syntax", "inline_close", ")", producer)
            _need(self.capture_frames.pop() is frame)
        else:
            _, name = self.take("identifier", "collect_reference", None, producer)
            terminal = self.row_ctes.get(name)
            _need(terminal is not None, "a Collect read names a complete terminal")
        assert terminal is not None
        inline_generated = self.row_generated[mark:]
        del self.row_generated[mark:]
        if wrapper is not None:
            self.take("syntax", "alias", " AS ", collect)
            self.take("identifier", "result_scope", f"d{n}", collect)
            self.take("syntax", "distinct_wrapper_close", ")", collect)
        self.take("syntax", "alias", " AS ", use)
        self.take("identifier", "collect_reference", f"e{n}", use)
        self.take("syntax", "collect_lateral_close", ") AS ", collect)
        self.take("identifier", "collect_scope", f"g{n}", collect)
        self.take("syntax", "collect_on_true", " ON TRUE", collect)
        visible = terminal["outgoing"]
        names = [column["name"] for column in visible]
        _need(
            terminal["block"] == producer
            and terminal.get("result") is True
            and terminal["projection"]
            and not terminal["final"]
            and terminal["order_ref"] is not None
            and len(arrays) == len(visible)
            and [a["child"] for a in arrays]
            == [c["export"] for c in terminal["columns"]]
            and all(column.get("group") is None for column in visible),
            "a Collect read reads every column of one ordered closed terminal",
        )
        width = len(arrays)
        if wrapper is None:
            _need(
                terminal["distinct"] is None
                and terminal["ordinal"] is not None
                and [a["read"] for a in arrays] == names
                and all(a["sequence"] == f"c{width}" for a in arrays),
                "a Collect read orders by its terminal's own ordinal",
            )
        else:

            def visible_name(entry):
                matches = [
                    i
                    for i, read in enumerate(terminal["visible_inputs"])
                    if read is entry["read"]
                ]
                _need(len(matches) == 1, "a DISTINCT ORDER key is one visible column")
                return names[matches[0]]

            _need(
                terminal["distinct"] is not None
                and terminal["ordinal"] is None
                and wrapper["sources"] == names
                and [a["read"] for a in arrays] == [f"c{j}" for j in range(width)]
                and wrapper["ordinal"]["name"] == f"c{width}"
                and all(a["sequence"] == f"c{width}" for a in arrays)
                and self.ordinal_restates(
                    wrapper["ordinal"], terminal, f"d{n}", visible_name
                ),
                "a DISTINCT terminal is wrapped by exactly its ordinal",
            )
        claims = [
            entry["evidence"]
            for entry in self.document["requirements"]
            if entry.get("denominator") == "generated"
            and entry.get("kind") == "collect_lateral"
            and entry.get("subject") == collect
        ]
        _need(
            bool(claims)
            and all(type(value) is list and len(value) == 1 for value in claims),
            "one Collect binding evidence object per occurrence",
        )
        _need(
            all(value == claims[0] for value in claims),
            "conflicting Collect binding evidence",
        )
        binding = claims[0][0]
        _keys(binding, ("use", "producer", "terminal", "children"))
        for key in ("use", "producer", "terminal"):
            _reference(binding[key])
        _need(type(binding["children"]) is list, "Collect binding children")
        for child in binding["children"]:
            _reference(child)
        expected_binding = {
            "use": use,
            "producer": binding["producer"],
            "terminal": producer,
            "children": [a["child"] for a in arrays],
        }
        _need(
            binding == expected_binding
            and binding["producer"]["kind"] == "definition"
            and binding["producer"]["position"] not in self.source_definition_positions,
            "Collect binding does not describe the actual terminal",
        )
        ckey, tkey, pkey = (
            encoded(value).decode()
            for value in (collect, producer, binding["producer"])
        )
        _need(
            self.collect_bindings.setdefault(ckey, binding) == binding
            and self.terminal_producers.setdefault(tkey, binding["producer"])
            == binding["producer"]
            and self.producer_terminals.setdefault(pkey, producer) == producer,
            "Collect producer/terminal binding drift",
        )
        requirements = [
            ("collect_lateral", collect, "R27", "naming", expected_binding),
            ("collect_count", None, "R27", [], None),
            *(("collect_array", a["child"], "R27", [], None) for a in arrays),
        ]
        if wrapper is not None:
            requirements.append(
                ("collect_ordinal", wrapper["ordinal"]["order"], "R27", [], None)
            )
            requirements.append(("read_only_select_bytes", None, "R23", [], None))
        if inline:
            requirements.extend(inline_generated)
        else:
            _need(not inline_generated, "a named Collect terminal adds no body")
        requirements.append(("read_only_select_bytes", None, "R23", [], None))
        lateral = {
            "collect": collect,
            "use": use,
            "producer": binding["producer"],
            "arrays": arrays,
            "terminal": terminal,
            "wrapper": wrapper is not None,
            "requirements": requirements,
        }
        self.row_collects.append(lateral)
        return lateral

    def carrier_group(
        self, scope_role, scope_subject, final, position, *, count_kinds=("export",)
    ):
        """Phase71 S08: one nested group's 1+F physical columns read through one
        scope: the count under the field's label, then each child's array."""
        carriers = []
        scope = None
        count_start = self.lexical[self.cursor][0]["start"]
        count_end = None
        while True:
            separator = None
            if carriers:
                separator, _ = self.take("syntax", "separator", ", ")
            scope_token, alias = self.take("identifier", scope_role)
            _need(
                scope_token["subject"] == scope_subject
                and (scope is None or alias == scope),
                "one nested group reads one scope",
            )
            scope = alias
            qualifier, _ = self.take("syntax", "qualifier", ".")
            subject = qualifier["subject"]
            _need(
                subject["kind"] in (count_kinds if not carriers else ("export",))
                and (separator is None or separator["subject"] == subject),
                "nested carrier subject",
            )
            token, name = self.take(
                "identifier", "collect_carrier_column", None, subject
            )
            if not carriers:
                count_end = token["end"]
            self.take("syntax", "alias", " AS ", subject)
            _, label = self.take("identifier", "label", None, subject)
            carriers.append({"subject": subject, "name": name, "label": label})
            if not (
                self.following("separator", scope_role, "qualifier")
                and self.lexical[self.cursor + 1][0]["subject"] == scope_subject
            ):
                break
        _need(
            len({encoded(c["subject"]) for c in carriers}) == len(carriers)
            and len(carriers) > 1,
            "a nested group is a count and at least one array",
        )
        _need(
            final
            or [c["label"] for c in carriers]
            == [
                f"c{position}",
                *(f"c{position}_{j}" for j in range(len(carriers) - 1)),
            ],
            "nested carrier labels",
        )
        return {
            "count_span": (count_start, count_end),
            "export": carriers[0]["subject"],
            "label": carriers[0]["label"],
            "scope": scope,
            "carriers": carriers,
        }

    def result_group(self, final, position):
        """A result body's carried nested group, read by its projection port."""
        port = self.lexical[self.cursor][0]["subject"]
        _need(port["kind"] == "result_port", "nested result port kind")
        group = self.carrier_group("result_carry_scope", port, final, position)
        return {
            **group,
            "port": port,
            "name": group["carriers"][0]["name"],
            "alias": group["scope"],
        }

    def collect_output(
        self, position, item, lateral, published=None, *, container_nullable=False
    ):
        """Independently rebuild one published nested column (Q1 option (a)):
        a ``collection`` of the terminal's child fields carried by its count
        and one array per child (``pg_column_arrays_v1``)."""
        _need(position < len(self.document["columns"]), "published column denominator")
        if published is None:
            published = self.document["columns"][position]
        published_columns = self.document["columns"]
        physical = position + 1
        for earlier in published_columns[:position]:
            element = earlier["logical_type"].get("element")
            physical += 0 if element is None else len(element)
        terminal = lateral["terminal"]
        carriers = item["carriers"]
        _need(
            len(carriers) == 1 + len(lateral["arrays"])
            and [c["subject"] for c in carriers[1:]]
            == [a["child"] for a in lateral["arrays"]]
            and carriers[0]["subject"] == item["export"],
            "nested output carriers",
        )
        elements, fields = [], []
        for j, (carrier, column) in enumerate(
            zip(carriers[1:], terminal["outgoing"], strict=True)
        ):
            realization = column["realization"]
            _need(type(realization["nullable"]) is bool, "child nullability")
            elements.append(
                {
                    "ordinal": j,
                    "label": carrier["label"],
                    "logical_type": {
                        "kind": "builtin",
                        "name": realization["tag"],
                        "parameters": {
                            "precision": realization["domain"]["precision"],
                            "scale": realization["domain"]["scale"],
                        }
                        if realization["tag"] == "Decimal"
                        else None,
                    },
                    "nullable": realization["nullable"],
                }
            )
            fields.append(
                {
                    "role": "field",
                    "child": j,
                    "storage": realization["storage"],
                    "sql_symbol": physical + 1 + j,
                }
            )
        expected = {
            "ordinal": position,
            "label": carriers[0]["label"],
            "logical_type": {
                "kind": "collection",
                "name": None,
                "parameters": None,
                "element": elements,
            },
            "nullable": container_nullable,
            "representation": {
                "carrier": "pg_column_arrays_v1",
                "columns": [{"role": "count", "sql_symbol": physical}, *fields],
            },
            "correspondence": {
                "collect": lateral["collect"],
                "use": lateral["use"],
                "producer": lateral["producer"],
                "children": [a["child"] for a in lateral["arrays"]],
                "export": item["export"],
                "sql_symbol": position + 1,
            },
        }
        _need(encoded(published) == encoded(expected), "nested output published")

    def unnest_relation(self, left):
        """Rebuild the one S13 right input from its already parsed left group."""
        _need(
            self.family == "postgres" and not self.row_unnests and left is not None,
            "Unnest route",
        )
        assert left is not None
        event, _ = self.take("syntax", "unnest_rows_open", "LATERAL ROWS FROM (")
        input_ref = event["subject"]
        _need(input_ref["kind"] == "join_input", "Unnest input subject")
        unnest_ref = self.ref("unnest", 0)
        source_ref = None
        names = []
        while True:
            if names:
                self.take("syntax", "separator", ", ", unnest_ref)
            self.take("syntax", "unnest_function", "pg_catalog.unnest(", unnest_ref)
            scoped, _ = self.take("identifier", "unnest_scope", left["alias"])
            if source_ref is None:
                source_ref = scoped["subject"]
            _need(
                scoped["subject"] == source_ref and source_ref["kind"] == "join_port",
                "Unnest source port",
            )
            self.take("syntax", "qualifier", ".", source_ref)
            _, name = self.take("identifier", "unnest_array", subject=source_ref)
            names.append(name)
            self.take("syntax", "unnest_function_close", ")", unnest_ref)
            if self.peek() != "separator":
                break
        groups = [
            (i, column["group"])
            for i, column in enumerate(left["columns"])
            if column.get("group") is not None
            and not column.get("withheld", False)
            and [item["name"] for item in column["group"]["carriers"][1:]] == names
        ]
        _need(len(groups) == 1, "one exact Unnest collection source")
        group_position, group = groups[0]
        children = group["lateral"]["terminal"]["outgoing"]
        arrays = group["carriers"][1:]
        _need(bool(children) and len(arrays) == len(children), "Unnest array width")
        for child in children:
            realization = child["realization"]
            _need(
                realization["tag"]
                in {
                    "Int",
                    "Bool",
                    "Text",
                    "Float",
                    "Decimal",
                    "Date",
                    "Timestamp",
                    "UUID",
                },
                "Unnest child leaf",
            )
            if realization["tag"] == "Text":
                _need(
                    realization["domain"].get("kind") == "text"
                    and type(realization["domain"].get("max_characters")) is int
                    and realization["domain"]["max_characters"] > 0,
                    "Unnest finite Text",
                )
        self.take("syntax", "unnest_rows_close", ")", input_ref)
        self.take("syntax", "join_alias", " AS ", input_ref)
        _, alias = self.take(
            "identifier", "join_scope", f"m{input_ref['position']}", input_ref
        )
        _need(alias not in self.join_aliases, "Unnest alias collision")
        self.join_aliases.add(alias)
        self.take("syntax", "unnest_columns_open", " (", input_ref)
        columns, exports = [], []
        for i, child in enumerate(children):
            if i:
                self.take("syntax", "separator", ", ", input_ref)
            event, _ = self.take("identifier", "unnest_column", f"c{i}")
            _need(event["subject"]["kind"] == "export", "Unnest output export kind")
            exports.append(event["subject"])
            columns.append(
                {
                    **child,
                    "name": f"c{i}",
                    "terminal": event["subject"],
                    "nulled": False,
                }
            )
        _need(
            len({encoded(value) for value in exports}) == len(children),
            "complete unique Unnest output vector",
        )
        self.take("syntax", "unnest_columns_close", ")", input_ref)
        descriptor = {
            "ref": unnest_ref,
            "definition": self.next_row_definition(),
            "source": source_ref,
            "group_position": group_position,
            "exports": exports,
            "group": group,
        }
        self.row_unnests.append(descriptor)
        return {
            "kind": "unnest",
            "input": input_ref,
            "alias": alias,
            "columns": columns,
            "description": None,
            "index": None,
            "body": None,
            "unnest": descriptor,
        }
