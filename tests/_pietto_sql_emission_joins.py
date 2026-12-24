"""The fixed decoder's join family: relations, conditions, lateral rows and NULL-extension markers."""

from __future__ import annotations

import re

from _pietto_sql_emission import _need, encoded
from _pietto_sql_emission_state import _State


class _Joins(_State):
    def every_row(self, block, body):
        """MySQL's largest LIMIT, which keeps MySQL from merging the relation, or a HAVING,
        which does so too but takes a reader's conditions."""
        if self.peek() == "every_row":
            self.take("syntax", "every_row", " LIMIT 18446744073709551615", block)
            body["every_row"] = "no outer JOIN needs it"
            for column in body["outgoing"]:
                column["limited"] = True
        elif self.peek() == "kept_apart":
            self.take("syntax", "kept_apart", " HAVING TRUE", block)
            body["kept_apart"] = "no LATERAL table needs it"

    def never_null(self, column):
        nullable = column["realization"]["nullable"]
        return (column.get("derived") if nullable is None else nullable) is False

    def never_none(self, column):
        """Whether each row that a relation reads has a value in a column, also a row that its
        filter or the ON of an INNER JOIN removes."""
        return column.get("never_none", self.never_null(column))

    def tells(self, column, limits=True):
        """Whether a column has a value in each row that a relation reads and none in the row
        that an outer JOIN leaves out."""
        return (
            self.never_none(column)
            and not self.raises_column(column)
            and self.left_out_column(column)[limits] == "null"
        )

    def recomputed(self, column):
        """A value that MySQL computes where it is read: no LIMIT stores it on its way."""
        return column.get("value", False) and not column.get("limited", False)

    def filled(self, kind, column, limits=True):
        """A value that MySQL finds, or can fail to, for a row that an outer JOIN leaves out. It
        can compute any value of a FULL JOIN before it has read a row."""
        if kind == "full":
            return self.recomputed(column) if limits else column.get("value", False)
        return self.left_out_column(column)[limits] != "null"

    def extension_markers(self, kind, inputs, nulls, equalities, predicate):
        """By each NULL-extended side whose input publishes values that MySQL computes for a
        missing row too, and that are not NULL there by themselves, or of a FULL JOIN, the
        columns that are no such computation and NULL only there. An input without one is a
        relation that MySQL may not merge, also where Pietto's SQL can fail for one of its
        values: no guard above the JOIN could tell a missing row."""
        found = {}
        for side in nulls if self.family == "mysql" else ():
            columns = [c for c in inputs[side]["columns"] if c.get("group") is None]
            merges = kind != "full" and inputs[side]["kind"] in {"join", "named"}
            if merges and not any(self.tells(c, limits=False) for c in columns):
                inputs[side]["body"]["untold"] = True
            # No filter of a let with a capture counts above its JOIN.
            raises = inputs[side]["kind"] != "lateral" and any(
                self.raises_column(c) for c in columns
            )
            if not raises and not any(
                self.filled(kind, c, limits=False) for c in columns
            ):
                continue
            # Only a FULL JOIN keeps a row of the side that its ON does not match.
            matched = (
                []
                if kind == "full"
                else self.join_null_rejected("inner", inputs, equalities, predicate)
            )

            def telling(value):
                return [
                    c
                    for c in columns
                    if not value(c)
                    and (self.never_null(c) or any(c is m for m in matched))
                ]

            if not telling(lambda c: c.get("value", False)):
                body = inputs[side]["body"]
                _need("every_row" in body, "a merged relation of values alone")
                body["every_row"] = None
            found[side] = telling(self.recomputed)
        return found

    def join_relation(self, expected_kind, lateral_frame=None):
        """One JOIN input relation, its capture-free alias and pre-match columns."""
        role = self.peek()
        if role == "unnest_rows_open":
            _need(
                expected_kind == "right" and lateral_frame is not None,
                "Unnest must be the right input",
            )
            return self.unnest_relation(lateral_frame)
        name = copied = None
        if role == "join_namespace":
            relation = self.lexical[self.cursor][0]["subject"]
            item, index = self.bind_scan(relation)
            self.take(
                "identifier", "join_namespace", item["relation"]["namespace"], relation
            )
            self.take("syntax", "join_qualifier", ".", relation)
            self.take("identifier", "join_relation", item["relation"]["name"], relation)
            _need(self.cause(relation)["path"] == item["selector"]["module"])
            columns = [
                {
                    "name": field["column"],
                    "terminal": self.source_port(relation, field),
                    "source_port": self.source_port(relation, field),
                    "realization": self.row_field_realization(field),
                    "field": field,
                    "literal": None,
                    "nulled": False,
                }
                for field in item["fields"]
            ]
            record = {"kind": "scan", "description": item, "index": index, "body": None}
        elif role == "lateral_open":
            _need(expected_kind == "right" and lateral_frame is not None)
            assert lateral_frame is not None
            producer = self.lexical[self.cursor][0]["subject"]
            _need(producer["kind"] == "join_input", "LATERAL input subject kind")
            self.take("syntax", "lateral_open", "LATERAL (", producer)
            begin = self.cursor
            block = self.lexical[self.cursor][0]["subject"]
            _need(
                block["kind"] in {"select_block", "result_boundary"},
                "LATERAL body scope",
            )
            self.inline_owners.append(self.next_row_definition())
            frame = {
                "alias": lateral_frame["alias"],
                "incoming": lateral_frame["columns"],
            }
            self.capture_frames.append(frame)
            mark = len(self.row_generated)
            body = (
                self.result_select(block, False, None, inline=True)
                if block["kind"] == "result_boundary"
                else self.row_select(block, False, None, inline=True)
            )
            generated = self.row_generated[mark:]
            del self.row_generated[mark:]
            _need(self.capture_frames.pop() is frame)
            kept = self.lexical[self.cursor - 1][0]["role"] == "limit_value"
            # MySQL keeps every row of a LATERAL body with a column that mixes a field and a
            # read, or of one whose values an outer JOIN needs stored (`every_row`).
            mixed = (
                self.family == "mysql"
                and not kept
                and self.mixes_a_read(self.lexical[begin : self.cursor])
            )
            _need(
                not mixed or self.peek() == "every_row",
                "a mixing LATERAL body keeps every row",
            )
            self.every_row(block, body)
            if mixed:
                body["every_row"] = None
            kept = kept or "every_row" in body
            self.take("syntax", "lateral_close", ")", producer)
            columns = [
                {**column, "nulled": column.get("nulled", False)}
                for column in body["outgoing"]
            ]
            record = {
                "kind": "lateral",
                "description": None,
                "index": None,
                "body": body,
                "generated": generated,
                "kept": kept,
            }
        else:
            copied = self.copy_of(None) is not None
            producer = self.lexical[self.cursor][0]["subject"]
            _need(role == "join_reference" or copied, "JOIN input relation role")
            _need(copied or producer["kind"] == "join_input", "JOIN input subject kind")
            name, copied = self.read_cte("join_reference", producer)
            body = self.row_ctes.get(name)
            _need(
                body is not None,
                "a JOIN input must read an emitted definition or earlier JOIN",
            )
            assert body is not None
            _need(
                body["projection"] or body.get("join") is True,
                "a JOIN input reads a complete terminal, never a partial stage",
            )
            columns = [
                {**column, "nulled": column.get("nulled", False)}
                for column in body["outgoing"]
            ]
            record = {
                "kind": "join" if body.get("join") else "named",
                "description": None,
                "index": None,
                "body": body,
            }
        alias_event, _ = self.take("syntax", "join_alias", " AS ")
        producer = alias_event["subject"]
        _need(producer["kind"] == "join_input", "JOIN input subject kind")
        _, alias = self.take("identifier", "join_scope", None, producer)
        _need(alias == f"m{producer['position']}", "JOIN scope spelling")
        if record["kind"] in {"join", "named"}:
            self.copy_columns(name, copied)
        _need(alias not in self.join_aliases, "JOIN aliases must stay capture-free")
        self.join_aliases.add(alias)
        return {"input": producer, "alias": alias, "columns": columns, **record}

    def join_condition(self, inputs, join_ref, owner, place="once"):
        """Every emitted condition component, in its own role and order."""
        scopes = {item["alias"]: item for item in inputs}
        equalities, predicate = [], None
        while self.peek() in {"equality_open", "equality_separator"}:
            if self.peek() == "equality_separator":
                self.take("syntax", "equality_separator", " AND ")
            open_token, _ = self.take("syntax", "equality_open", "(")
            match = open_token["subject"]
            _need(
                match["kind"] == "relationship_match",
                "relationship equality subject kind",
            )
            start = open_token["start"]
            pair, token, zeros = self.compared_pair(
                match,
                "equality_operator",
                lambda _: self.equality_side(
                    match, lambda: self.join_equality_side(scopes, match)
                ),
            )
            (left, right), casts = zip(*pair, strict=True)
            _need(token == " = ", "a relationship equality")
            closed, _ = self.take("syntax", "equality_close", ")", match)
            _need(
                left["alias"] != right["alias"],
                "a relationship equality must cross its two inputs",
            )
            _need(
                left["read"]["realization"]["tag"]
                == right["read"]["realization"]["tag"],
                "relationship equality type pair",
            )
            self.equality_casts(
                [side["read"]["realization"] for side in (left, right)], [*casts]
            )
            if self.family == "mysql" and left["read"]["realization"]["tag"] == "Float":
                ordered = "join" if self.reads_in_order() else None
                self.float_equalities.append(
                    (start, zeros, ordered, True, False, False)
                )
            else:
                _need(zeros is None, "canonical zero outside a Float equality of rows")
            if left["read"]["realization"]["tag"] in {"Timestamp", "Date", "UUID"}:
                _need(
                    left["read"]["realization"]["storage"]
                    == right["read"]["realization"]["storage"]
                    and left["read"]["realization"]["domain"]
                    == right["read"]["realization"]["domain"],
                    "temporal/uuid relationship representation",
                )
            self.expected_ranges.append(
                ("relationship_equality", match, start, closed["end"])
            )
            equalities.append({"match": match, "left": left, "right": right})
            keys = [side["read"]["realization"] for side in (left, right)]
            if any(key["nullable"] for key in keys):
                self.equated.update(key["tag"] for key in keys)
        if equalities:
            if self.peek() == "condition_separator":
                self.take("syntax", "condition_separator", " AND ")
                predicate = self.condition_parse(owner, "join_port", place)
        else:
            predicate = self.condition_parse(owner, "join_port", place)
        _need(
            bool(equalities) or predicate is not None,
            "an emitted JOIN condition needs one component",
        )
        return equalities, predicate, scopes

    def null_safe_keys(self, predicate):
        """PostgreSQL writes a conjunct `same_value` between the two inputs by `=`, and no
        other `same_value`."""

        def nodes(node):
            return [node, *(n for o in node.get("operands", ()) for n in nodes(o))]

        def aliases(node):
            return {n["alias"] for n in nodes(node) if n["kind"] == "reference"}

        conjuncts = [] if predicate is None else [predicate]
        for node in conjuncts:
            if node["kind"] == "logical" and node["operator"] == " AND ":
                conjuncts.extend(node["operands"])
        for node in nodes(predicate) if predicate else ():
            if node["kind"] != "scalar_call" or node["name"] != "same_value":
                continue
            left, right = map(aliases, node["operands"])
            crosses = len(left) == len(right) == 1 and left != right
            crosses = crosses and any(node is conjunct for conjunct in conjuncts)
            direct = all(n["kind"] == "reference" for n in node["operands"])
            keyed = node["stand_ins"] is not None
            _need(
                crosses if keyed else not (crosses and direct) or self.family == "mysql"
            )

    def join_equality_side(self, scopes, match):
        """One equality operand: an exact pre-match port of one of the inputs."""
        scope_token, alias = self.take("identifier", "equality_scope")
        port = scope_token["subject"]
        _need(port["kind"] == "join_port", "equality operand port kind")
        self.take("syntax", "equality_qualifier", ".", match)
        token, name = self.take("identifier", "equality_column")
        item = scopes.get(alias)
        _need(item is not None, "an equality operand reads one of this JOIN's inputs")
        assert item is not None
        matches = [
            c
            for c in item["columns"]
            if c["name"] == name and c["terminal"] == token["subject"]
        ]
        _need(len(matches) == 1, "equality operand outside its pre-match input")
        key = encoded(port).decode()
        _need(
            self.row_port_reads.setdefault(key, matches[0]) is matches[0],
            "pre-match port binding drift",
        )
        return {"alias": alias, "port": port, "read": matches[0]}

    def join_null_rejected(self, kind, inputs, equalities, predicate):
        """Pre-match carriers this JOIN's own condition proves can never be NULL.

        Only a matched-pairs INNER join publishes every row through its condition,
        so only there does a NULL operand remove the row. A top-level AND conjunct
        proves its own direct comparison operands, the operand of its IS NOT NULL
        test, and itself when it is a direct reference; an OR branch, an IS NULL
        test and a computed operand prove nothing. This is derived from the parsed
        condition alone -- never from a published realization.
        """
        if kind != "inner":
            return []
        proved = [
            side["read"]
            for item in equalities
            for side in (item["left"], item["right"])
        ]
        scoped = {item["alias"]: item for item in inputs}
        pending = [] if predicate is None else [predicate]
        while pending:
            node = pending.pop()
            if node["kind"] == "logical":
                if node["operator"] == " AND ":
                    pending.extend(node["operands"])
                continue
            if node["kind"] == "reference":
                operands = [node]
            elif node["kind"] == "comparison" or (
                node["kind"] == "null_test" and node["operator"] == "is not null"
            ):
                operands = node["operands"]
            else:
                continue
            for operand in operands:
                if operand["kind"] != "reference":
                    continue
                item = scoped.get(operand["alias"])
                if item is None:
                    continue
                proved.extend(
                    column
                    for column in item["columns"]
                    if column["name"] == operand["name"]
                    and column["terminal"] == operand["terminal"]
                )
        return proved

    def full_orphans(
        self, join_ref, arm_start, range_start, left, equalities, predicate
    ):
        """Prove disjointness using a left key that must be non-null on a match, or a
        left column that is never NULL where MySQL computes the key; where each key is
        `same_value`, using a generated row that is there with each left row."""
        matches = [
            side["read"]
            for item in equalities
            for side in (item["left"], item["right"])
            if side["alias"] == left["alias"]
        ]
        pending = [] if predicate is None else [predicate]
        while pending:
            node = pending.pop()
            if node["kind"] == "logical" and node["operator"] == " AND ":
                pending.extend(node["operands"])
                continue
            a, b = node["operands"]
            _need(a["kind"] == b["kind"] == "reference" and a["alias"] != b["alias"])
            if node["kind"] == "scalar_call" and node["name"] == "same_value":
                continue
            _need(node["kind"] == "comparison" and node["operator"] == " = ")
            matches.extend(v for v in (a, b) if v["alias"] == left["alias"])

        # Copy the already checked projections, bindings and condition exactly.
        # Match endpoints again because RIGHT and LEFT have different widths.
        arm = self.lexical[arm_start : self.cursor]
        self.take("syntax", "full_union", " UNION ALL ", join_ref)
        ranges = self.expected_ranges[range_start:]
        if not matches:
            join = " CROSS JOIN (SELECT 1 AS `c0`) AS `m` RIGHT JOIN "
            self.repeated_tokens(arm, ranges, right_join=join_ref, join=join)
            self.take("syntax", "full_orphan", " WHERE `m`.`c0` IS NULL", join_ref)
            return
        self.repeated_tokens(arm, ranges, right_join=join_ref)
        self.take("syntax", "full_orphan", " WHERE ", join_ref)
        self.take("identifier", "full_key_scope", left["alias"], join_ref)
        self.take("syntax", "full_key_qualifier", ".", join_ref)
        key, name = self.take("identifier", "full_key_column")
        read = [
            c
            for c in left["columns"]
            if c["name"] == name and c["terminal"] == key["subject"]
        ]
        markers = self.extension_markers("full", [left], (0,), equalities, predicate)
        told = markers.get(0, [])
        _need(
            len(read) == 1
            and (
                any(c is read[0] for c in told)
                or any(
                    m["name"] == name and m["terminal"] == key["subject"]
                    for m in matches
                )
                and not (told and self.filled("full", read[0]))
            ),
            "FULL orphan test must read a left equality key",
        )
        self.take("syntax", "full_key_null", " IS NULL", join_ref)

    def mixes_a_read(self, tokens):
        """Whether a column holds a field and a subquery: MySQL merges a LATERAL body
        without LIMIT into its JOIN, conditions and all, but not one with such a column."""
        item: set[str] | None = None
        for interval, _ in tokens:
            role = interval["role"]
            if role in {"select", "separator"}:
                item = set()
            elif role == "from":
                item = None
            elif item is not None:
                item.add(role)
                reads = item & {"exists_open", "in_open", "scalar_open"}
                if reads and item & {"value_scope", "capture_scope"}:
                    return True
        return False

    def lateral_row(self, join_ref, right):
        """MySQL pushes a LIMIT above this JOIN below it unless a condition reads the
        LATERAL body that it keeps: ``NULLIF(c, c) IS NULL`` holds for each row."""
        if not right.get("kept"):
            return
        column = right["columns"][0]
        self.take("syntax", "lateral_row_open", " WHERE NULLIF(", join_ref)
        for role, text in (("separator", ", "), ("close", ") IS NULL")):
            self.take("identifier", "lateral_row_scope", right["alias"], join_ref)
            self.take("syntax", "lateral_row_qualifier", ".", join_ref)
            self.take(
                "identifier", "lateral_row_column", column["name"], column["terminal"]
            )
            self.take("syntax", f"lateral_row_{role}", text, join_ref)

    def join_select(self, join_ref, header, header_names):
        """One JOIN occurrence's own generated SELECT, independently reconciled."""
        arm_start, range_start = self.cursor, len(self.expected_ranges)
        self.take("syntax", "select", "SELECT ", join_ref)
        parsed = []
        while True:
            separator = None
            if parsed:
                separator, _ = self.take("syntax", "separator", ", ")
            if self.following("join_column_scope", "qualifier"):
                match = self.lexical[self.cursor][0]["subject"]
                _need(
                    match["kind"] == "join_port" and len(parsed) < len(header_names),
                    "JOIN nested input",
                )
                position = int(header_names[len(parsed)][1:])
                group = self.carrier_group(
                    "join_column_scope",
                    match,
                    False,
                    position,
                    count_kinds=("join_port",),
                )
                _need(
                    separator is None or separator["subject"] == group["export"],
                    "JOIN nested separator",
                )
                parsed.append(
                    {
                        "kind": "group",
                        "alias": group["scope"],
                        "match": match,
                        "port": group["export"],
                        "label": group["label"],
                        "carriers": group["carriers"],
                    }
                )
                if self.peek() != "separator":
                    break
                continue
            marker = extended = None
            if self.peek() == "null_extension_open":
                opened, _ = self.take("syntax", "null_extension_open", "IF(")
                extended = opened["subject"]
                _, scope = self.take(
                    "identifier", "null_extension_scope", None, extended
                )
                self.take("syntax", "null_extension_qualifier", ".", extended)
                read, column = self.take("identifier", "null_extension_column")
                self.take("syntax", "null_extension_then", " IS NULL, NULL, ", extended)
                marker = (scope, column, read["subject"])
            scope_token, alias = self.take("identifier", "join_column_scope")
            match = scope_token["subject"]
            _need(match["kind"] == "join_port", "carried pre-match port kind")
            qualifier, _ = self.take("syntax", "join_column_qualifier", ".")
            token, name = self.take("identifier", "join_column")
            if marker is not None:
                self.take("syntax", "null_extension_close", ")", extended)
            alias_token, _ = self.take("syntax", "alias", " AS ")
            port = alias_token["subject"]
            _need(marker is None or extended == port, "NULL-extended port")
            _need(port["kind"] == "join_port", "published JOIN port kind")
            _need(qualifier["subject"] == port, "published port qualifier")
            _, label = self.take("identifier", "label", None, port)
            _need(separator is None or separator["subject"] == port, "separator")
            _need(
                re.fullmatch(r"c[0-9]+", label) is not None,
                "published JOIN column label",
            )
            parsed.append(
                {
                    "kind": "flat",
                    "alias": alias,
                    "match": match,
                    "name": name,
                    "terminal": token["subject"],
                    "port": port,
                    "label": label,
                    "marker": marker,
                }
            )
            if self.peek() != "separator":
                break
        self.take("syntax", "from", " FROM ", join_ref)
        left = self.join_relation("left")
        membership, kind = None, None
        if self.peek() == "join_kind":
            _, token = self.take("syntax", "join_kind", subject=join_ref)
            _need(token in self.NATIVE_JOIN_KINDS, "native JOIN kind spelling")
            kind = self.NATIVE_JOIN_KINDS[token]
            _need(kind != "full" or self.family == "postgres", "native FULL target")
            # MySQL merges the WHERE of a LATERAL input into the ON of its LEFT JOIN.
            self.outer_on[0] = self.family == "mysql" and kind in {"left", "right"}
            right = self.join_relation(
                "right", left if kind in {"cross", "inner", "left"} else None
            )
            if kind == "cross":
                equalities, predicate, scopes = (
                    [],
                    None,
                    {item["alias"]: item for item in (left, right)},
                )
            else:
                self.take("syntax", "join_on", " ON ", join_ref)
                equalities, predicate, scopes = self.join_condition(
                    (left, right), join_ref, join_ref
                )
                self.null_safe_keys(predicate)
                self.outer_on[0] = False
                if self.peek() == "full_union":
                    _need(self.family == "mysql" and kind == "left")
                    self.full_orphans(
                        join_ref, arm_start, range_start, left, equalities, predicate
                    )
                    kind = "full"
            if self.family == "mysql" and kind in {"cross", "inner"}:
                self.lateral_row(join_ref, right)
        else:
            token_event, token = self.take(
                "syntax", "membership_open", subject=join_ref
            )
            compared = token in {" WHERE (EXISTS (", " WHERE NOT (EXISTS ("}
            _need(
                compared or token in {" WHERE EXISTS (", " WHERE NOT EXISTS ("},
                "membership wrapper spelling",
            )
            membership = "not_exists" if "NOT" in token else "exists"
            kind = "semi" if membership == "exists" else "anti"
            tests = [(join_ref, membership == "exists")]
            self.conditions.append(
                (
                    tests,
                    [join_ref] if compared else [],
                    self.condition_cte[0],
                    False,
                    "once",
                )
            )
            # The condition of the test stands in its subquery.
            cte, self.condition_cte[0] = self.condition_cte[0], None
            begin = self.cursor
            self.take("syntax", "membership_select", "SELECT ", join_ref)
            self.take("literal", "membership_sentinel", "1", join_ref)
            self.take("syntax", "membership_from", " FROM ", join_ref)
            right = self.join_relation("right")
            self.take("syntax", "correlation", " WHERE ", join_ref)
            equalities, predicate, scopes = self.join_condition(
                (left, right), join_ref, join_ref, "rerun"
            )
            # A test that reads no column of the left input, as MySQL compares it.
            if not equalities and not any(
                token["role"] == "capture_scope"
                or token["role"] == "value_scope"
                and text == left["alias"]
                for token, text in self.lexical[begin : self.cursor]
            ):
                self.rowless_tests.append(join_ref)
            closing = ") <> 0)" if compared else ")"
            self.take("syntax", "membership_close", closing, join_ref)
            self.condition_cte[0] = cte
        inputs = (left, right)
        carriers = [*left["columns"], *right["columns"]]
        nulls = () if membership is not None else self.JOIN_NULLS[kind]
        rejected = self.join_null_rejected(kind, inputs, equalities, predicate)
        markers = self.extension_markers(kind, inputs, nulls, equalities, predicate)
        widths = (len(left["columns"]), len(right["columns"]))
        logical_width = widths[0] if membership is not None else len(carriers)
        _need(bool(parsed), "nonempty published JOIN")
        positions = [int(item["label"][1:]) for item in parsed]
        _need(
            positions == sorted(set(positions))
            and all(0 <= i < logical_width for i in positions)
            and header_names == [item["label"] for item in parsed],
            "published JOIN port arity/names",
        )
        base = parsed[0]["match"]["position"] - positions[0]
        _need(
            base >= 0
            and all(
                item["match"] == self.ref("join_port", base + i)
                and item["port"] == self.ref("join_port", base + len(carriers) + i)
                and item["label"] == f"c{i}"
                for i, item in zip(positions, parsed, strict=True)
            ),
            "JOIN match/output identity",
        )
        if right["kind"] == "unnest":
            descriptor = right["unnest"]
            _need(
                descriptor["source"]
                == self.ref("join_port", base + descriptor["group_position"]),
                "Unnest exact logical source slot",
            )
        omitted = set(range(logical_width)) - set(positions)
        _need(
            all(carriers[i].get("group") is not None for i in omitted),
            "only nested JOIN ports may be withheld",
        )
        outgoing, columns = [], []
        for position, item in zip(positions, parsed, strict=True):
            side = 0 if position < widths[0] else 1
            carrier = carriers[position]
            _need(
                not carrier.get("withheld", False), "withheld JOIN input cannot be read"
            )
            if item["kind"] == "group":
                group = carrier.get("group")
                _need(
                    group is not None
                    and item["alias"] == inputs[side]["alias"]
                    and [c["name"] for c in item["carriers"]]
                    == [c["name"] for c in group["carriers"]]
                    and [c["subject"] for c in item["carriers"][1:]]
                    == [c["subject"] for c in group["carriers"][1:]],
                    "JOIN carried group source",
                )
                assert group is not None
                nulled = bool(carrier.get("nulled", False)) or side in nulls
                renamed = {
                    **group,
                    "carriers": [
                        {"subject": c["subject"], "name": c["label"]}
                        for c in item["carriers"]
                    ],
                }
                outgoing.append(
                    {
                        "name": item["label"],
                        "terminal": item["port"],
                        "source_port": None,
                        "realization": None,
                        "field": None,
                        "literal": None,
                        "origin": None,
                        "helper": False,
                        "strict": False,
                        "proof": False,
                        "nulled": nulled,
                        "group": renamed,
                        "withheld": False,
                    }
                )
                columns.append({"port": item["port"], "nulled": nulled})
                continue
            _need(
                item["alias"] == inputs[side]["alias"]
                and item["name"] == carrier["name"]
                and item["terminal"] == carrier["terminal"],
                "a published JOIN port must carry its own pre-match column",
            )
            telling = markers.get(side, []) if self.filled(kind, carrier) else []
            _need(
                item["marker"]
                in [(item["alias"], c["name"], c["terminal"]) for c in telling]
                or not telling
                and item["marker"] is None,
                "a value on MySQL's NULL-extended side is NULL by a column that tells",
            )
            nulled = bool(carrier["nulled"]) or side in nulls
            # A computed carrier (nullable None) keeps its publication and its
            # own NON NULL proof unless this JOIN null-extends it.
            computed = carrier["realization"]["nullable"] is None and not nulled
            narrowing = not nulled and any(carrier is item for item in rejected)
            narrowed = bool(carrier["realization"]["nullable"]) and narrowing
            realization = {
                **carrier["realization"],
                "nullable": None
                if computed
                else (
                    nulled
                    or (bool(carrier["realization"]["nullable"]) and not narrowed)
                ),
            }
            outgoing.append(
                {
                    "name": item["label"],
                    "terminal": item["port"],
                    "source_port": carrier.get("source_port"),
                    "realization": realization,
                    "field": carrier["field"],
                    "literal": carrier["literal"],
                    # An outer JOIN may null-extend an already computed aggregate
                    # value; it never recomputes it, so the origin rides along.
                    "origin": carrier.get("origin"),
                    "nulled": nulled,
                    "proof": computed and bool(carrier.get("proof", False)),
                    # The ON of an INNER JOIN proves a computed carrier too.
                    "derived": (False if narrowing else carrier.get("derived"))
                    if computed
                    else None,
                    "value": side not in nulls and carrier.get("value", False),
                    "limited": carrier.get("limited", False),
                    "left_out": carrier.get("left_out"),
                    "raises": carrier.get("raises", False),
                    "never_none": side not in nulls and self.never_none(carrier),
                }
            )
            columns.append({"port": item["port"], "nulled": nulled})
        _need(header == [item["port"] for item in parsed], "declared JOIN terminals")
        carrier_ports = [item["match"] for item in parsed]
        _need(
            len({encoded(item).decode() for item in carrier_ports}) == len(parsed)
            and not (
                {encoded(item).decode() for item in carrier_ports}
                & {encoded(item["port"]).decode() for item in parsed}
            ),
            "each published port carries its own distinct pre-match port",
        )
        by_position = dict(zip(positions, outgoing, strict=True))
        logical_outputs, logical_outgoing = [], []
        for i, carrier in enumerate(carriers[:logical_width]):
            side = 0 if i < widths[0] else 1
            port = self.ref("join_port", base + len(carriers) + i)
            nulled = bool(carrier.get("nulled", False)) or side in nulls
            logical_outputs.append({"port": port, "nulled": nulled})
            logical_outgoing.append(
                by_position[i]
                if i in by_position
                else {
                    **carrier,
                    "name": f"c{i}",
                    "terminal": port,
                    "withheld": True,
                    "nulled": nulled,
                }
            )
        self.join_generated(
            join_ref,
            kind,
            membership,
            inputs,
            equalities,
            predicate,
            logical_outputs,
            scopes,
        )
        body = {
            "block": join_ref,
            "columns": columns,
            "outgoing": logical_outgoing,
            "projection": False,
            "final": False,
            "scan": {"kind": "join"},
            "header": header,
            "join": True,
            "stored": True if kind == "full" else None,
            "kind": kind,
            "inputs": inputs,
            "carriers": {
                i: [c["subject"] for c in item["carriers"][1:]]
                for i, item in enumerate(parsed)
                if item["kind"] == "group"
            },
        }
        self.row_bodies.append(body)
        _need(
            sum(
                len(item["carriers"]) if item["kind"] == "group" else 1
                for item in parsed
            )
            <= self.limits["columns"],
            "JOIN physical column limit",
        )
        return body

    def join_generated(
        self, join_ref, kind, membership, inputs, equalities, predicate, columns, scopes
    ):
        """This JOIN's own requirement expectations, in the exact emitted order."""
        rule = (
            "R11"
            if membership is not None
            else "R09"
            if kind == "full"
            else "R08"
            if kind in {"left", "right"}
            else "R07"
        )
        self.row_generated.append(("join", join_ref, rule, "naming", None))
        for item in inputs:
            self.row_generated.append(
                ("join_input", item["input"], "R07", "naming", None)
            )
            if item["kind"] == "scan":
                index = item["index"]
                self.row_generated.append(
                    ("qualified_scan", None, "R01", ("scan", index), None)
                )
                for field in item["description"]["fields"]:
                    self.row_generated.append(
                        (
                            "source_representation",
                            None,
                            "R02",
                            ("field", index, field["ordinal"]),
                            None,
                        )
                    )
            elif item["kind"] == "lateral":
                self.row_generated.append(
                    (
                        "lateral_input",
                        ("opaque", "lateral_input"),
                        "R11",
                        "naming",
                        None,
                    )
                )
                self.row_generated.extend(item["generated"])
        for item in equalities:
            self.row_generated.append(
                ("relationship_equality", item["match"], "R07", "naming", None)
            )
        if predicate is not None:
            root_ref = (
                predicate["value"]["expression"]
                if predicate["kind"] == "constant"
                else predicate["expression"]
            )
            self.row_generated.append(
                (
                    "match_condition",
                    root_ref,
                    "R07",
                    self.row_node_premises("Bool", (), "match_condition"),
                    None,
                )
            )
            root = self.row_resolve(predicate, [], None, join_ref, scopes, join_ref)
            _need(
                root["tag"] == "Bool" and root["domain"]["kind"] == "bool01",
                "a JOIN matching root is not a Boolean value",
            )
        if kind == "full":
            self.row_generated.append(
                ("full_condition", join_ref, "R09", "naming", None)
            )
        if membership is not None:
            self.row_generated.append(("membership", join_ref, "R11", "naming", None))
            self.row_generated.append(("correlation", join_ref, "R11", "naming", None))
            self.row_generated.append(("sentinel", join_ref, "R11", "naming", None))
            right = inputs[1]
            if right.get("body") is not None and (
                right["body"].get("result") or right["body"].get("set")
            ):
                # The right side is a complete post-DISTINCT/ORDER/LIMIT terminal.
                self.row_generated.append(
                    ("complete_right_terminal", right["input"], "R11", "naming", None)
                )
        for item in columns:
            self.row_generated.append(
                ("join_output", item["port"], "R07", "naming", None)
            )
            if item["nulled"]:
                self.row_generated.append(
                    ("null_extension", item["port"], "R08", "naming", None)
                )
