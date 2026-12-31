"""The fixed decoder's stage family: stage bodies and their outputs."""

from __future__ import annotations

import re
from typing import Any

from _pietto_sql_emission import (
    _float_key,
    _mysql_float_key,
    _need,
    CARRIED_KINDS,
    CARRIER_ROLES,
    encoded,
    FINITE_FLOAT,
    GROUPING_TAGS,
    HIDDEN_KEYS,
    I64_MAX,
    holds_its_row,
    never_none,
    range_thresholds_exact,
    SPREAD_FUNCTIONS,
    TARGET_CHECKED,
    WINDOW_NAVIGATION_FUNCTIONS,
    WINDOW_NUMERIC_AGGREGATES,
    WINDOW_SPELLINGS,
)
from _pietto_sql_emission_document import _keys, _records, _reference
from _pietto_sql_emission_state import _State


class _Stages(_State):
    def literal_origin(self, value, export, terminal):
        """One literal's own origin, at the stage that actually produced it."""
        return {
            **{key: value[key] for key in ("expression", "leaf", "site", "slot")},
            "export": export,
            "terminal": terminal,
        }

    def root_first_body(self):
        """The lexical start of the selected definition's first body: the last
        top-level body that opens a definition of its own rather than reading
        an earlier stage, a JOIN unit or a result of its definition."""
        if self.root_first[0] is None:
            if not self.lexical or self.lexical[0][0]["role"] != "with":
                starts = [(0, self.lexical[0][0]["subject"] if self.lexical else None)]
            else:
                starts = [
                    (i + 1, token["subject"])
                    for i, (token, _) in enumerate(self.lexical)
                    if token["role"] in ("cte_body_open", "with_body")
                ]
            fresh = []
            for start, block in starts:
                if block is None or block["kind"] in ("result_boundary", "join"):
                    continue
                if block["kind"] != "select_block":
                    fresh.append(start)
                    continue
                depth = 0
                for j in range(start, len(self.lexical) - 1):
                    role = self.lexical[j][0]["role"]
                    if role == "inline_open":
                        depth += 1
                    elif role == "inline_close":
                        depth -= 1
                    elif depth == 0 and role == "from":
                        if self.lexical[j + 1][0]["role"] != "stage_reference":
                            fresh.append(start)
                        break
            self.root_first[0] = fresh[-1] if fresh else -1
        return self.root_first[0]

    def row_output(
        self,
        position,
        label,
        node,
        root,
        read,
        realization,
        block,
        terminal,
        export,
        scan,
        alias,
        origin=None,
        *,
        published=None,
        bases=None,
    ):
        """Independently rebuild one published output column and compare it.

        A result body publishes the columns of the closed projection it reads,
        so that projection's description is checked later against the published
        column with its result stages removed and its own counters restored.
        """
        _need(position < len(self.document["columns"]), "published column denominator")
        if published is None:
            published = self.document["columns"][position]
        counts = self.row_counts if bases is None else bases
        _keys(
            published,
            (
                "ordinal",
                "label",
                "logical_type",
                "nullable",
                "representation",
                "correspondence",
            ),
        )
        nullable = realization["nullable"]
        if nullable is None:
            nullable = published["nullable"]
            _need(
                nullable is True or nullable is False or nullable == "unknown",
                "computed nullability",
            )
            # A carried computed determinant keeps its producer's own proof.
            strict = (root or read).get("proof", False) or (root or {}).get("strict")
            _need(
                nullable is not False or strict,
                "NON_NULL claimed over a nullable operand: " + label,
            )
            realization = {**realization, "nullable": nullable}
        logical = {
            "kind": "builtin",
            "name": realization["tag"],
            "parameters": {
                "precision": realization["domain"]["precision"],
                "scale": realization["domain"]["scale"],
            }
            if realization["tag"] == "Decimal"
            else None,
        }
        if node["kind"] == "result":
            assert origin is not None
            correspondence = {
                "aggregate_origin": self.aggregate_origin(published, origin),
                "input_port": node["port"],
                "export": export,
                "projection": self.counted(
                    "aggregate_projection",
                    counts,
                    published["correspondence"].get("projection"),
                ),
                "sql_symbol": position + 1,
            }
            carried = None if read is None else read.get("literal")
            if carried is not None:
                correspondence = {"literal_origin": carried["origin"], **correspondence}
            expected = {
                "ordinal": position,
                "label": label,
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
                "representation": {
                    "storage": realization["storage"],
                    "nullable": realization["nullable"],
                    "domain": realization["domain"],
                },
                "correspondence": correspondence,
            }
            _need(encoded(published) == encoded(expected), "aggregate output published")
            return realization
        if node["kind"] == "window_result":
            assert origin is not None
            expected = {
                "ordinal": position,
                "label": label,
                "logical_type": logical,
                "nullable": realization["nullable"],
                "representation": {
                    "storage": realization["storage"],
                    "nullable": realization["nullable"],
                    "domain": realization["domain"],
                },
                "correspondence": {
                    "window_origin": self.window_origin(published, origin),
                    "input_port": node["port"],
                    "export": export,
                    "projection": self.counted(
                        "window_projection",
                        counts,
                        published["correspondence"].get("projection"),
                    ),
                    "sql_symbol": position + 1,
                },
            }
            _need(encoded(published) == encoded(expected), "window output published")
            return realization
        projection = self.counted(
            "projection", counts, published["correspondence"].get("projection")
        )
        link = None
        if scan["kind"] in {"scan", "named"} and root is not None and "read" in root:
            correspondence_link = published["correspondence"]
            _reference(correspondence_link["input_port"])
            _need(
                correspondence_link["input_port"]["kind"] == "input_port",
                "immediate input port",
            )
            producer = correspondence_link["producer"]
            _keys(producer, ("export", "terminal"))
            _reference(producer["export"])
            _reference(producer["terminal"])
            _need(
                producer["terminal"] == read["terminal"],
                "a named read must declare the terminal it read",
            )
            link = (correspondence_link["input_port"], producer)
        correspondence: dict[str, Any] = {
            "expression": root["root"] if root is not None else None,
            "input_port": None if link is None else link[0],
            "producer": None if link is None else link[1],
            "export": export,
            "projection": projection,
            "sql_symbol": position + 1,
        }
        _need(node["kind"] == "value", "the selected body carries no column")
        assert root is not None
        if origin is not None:
            # A carried result keeps its producer's own provenance: a window
            # result travels as its window, anything else as its aggregation.
            transport = (
                {"window_transport": self.window_origin(published, origin)}
                if origin["role"] == "window_result"
                else {"aggregate_transport": self.aggregate_origin(published, origin)}
            )
            correspondence = {**transport, **correspondence}
        carried = None if read is None else read.get("literal")
        if "value" in root:
            correspondence = {
                "literal_origin": self.literal_origin(root["value"], export, terminal),
                **correspondence,
            }
        elif carried is not None and (read is None or read["field"] is None):
            # A value that entered as a literal keeps its OWN producing origin
            # through every later carrier, including a JOIN port that may
            # null-extend it. Becoming transportable never turns a pre-JOIN marker
            # into a post-JOIN constant.
            correspondence = {"literal_origin": carried["origin"], **correspondence}
        else:
            site = published["correspondence"]["computed_origin"]["site"]
            role = published["correspondence"]["computed_origin"]["role"]
            _reference(site)
            _need(site["kind"] == "expression_site" and role == "select", "value site")
            correspondence = {
                "computed_origin": {
                    "kind": root["kind"] if "kind" in root else "reference",
                    "expression": root["root"],
                    "site": site,
                    "role": role,
                    "stage": block,
                    "export": export,
                    "terminal": terminal,
                    "operands": root.get("operands", []),
                    "source": None
                    if read is None or read["field"] is None
                    else self.scanned_source(read)["selector"],
                    "field": None
                    if read is None or read["field"] is None
                    else read["field"]["ordinal"],
                    "source_port": None if read is None else read.get("source_port"),
                },
                **correspondence,
            }
        expected = {
            "ordinal": position,
            "label": label,
            "logical_type": logical,
            "nullable": realization["nullable"],
            "representation": {
                "storage": realization["storage"],
                "nullable": realization["nullable"],
                "domain": realization["domain"],
            },
            "correspondence": correspondence,
        }
        _need(
            encoded(published) == encoded(expected),
            "row output correspondence: " + label,
        )
        return realization

    def row_select(self, block, final, cte_terminals, inline=False):
        """One stage body. On MySQL it can stand in the derived table of a SELECT that takes the
        extremes of one window from the last of the rows that tie."""
        start = self.cursor
        around = self.ties_open(block) if self.peek() == "checked_select" else {}
        around["start"] = start
        body = self.stage_select(block, final, cte_terminals, inline, around)
        if "outputs" in around:
            self.ties_close(block, around)
        return body

    def stage_select(self, block, final, cte_terminals, inline, around):
        """One stage body: parse its columns, bind its scan, then realize them.

        An inline body (Phase70 S10) is a let with capture lines nested in its
        reading body's existence read; it is never a CTE.
        """
        body_start = around["start"]
        self.take("syntax", "select", "SELECT ", block)
        parsed = []
        windows_seen: list[dict[str, Any]] = []
        _, projection_input = self.projection_inline_frame()
        while True:
            separator = None
            if parsed:
                separator, _ = self.take("syntax", "separator", ", ")
            if self.peek() == "collect_scope":
                # Phase71 S08: one Collect read's count and arrays, read from
                # its lateral, which follows this body's FROM.
                collect = self.lexical[self.cursor][0]["subject"]
                _need(collect["kind"] == "collect", "nested group subject kind")
                group = self.carrier_group(
                    "collect_scope",
                    collect,
                    final,
                    len(parsed) if final else self.next_place(),
                )
                _need(
                    separator is None or separator["subject"] == group["export"],
                    "separator",
                )
                parsed.append(
                    {
                        "node": {"kind": "collect", "collect": collect, "group": group},
                        "export": group["export"],
                        "label": group["label"],
                        "helper": False,
                    }
                )
                if self.peek() != "separator":
                    break
                continue
            if self.peek() == "result_carry_scope":
                port = self.lexical[self.cursor][0]["subject"]
                _need(port["kind"] == "stage_port", "nested stage input port")
                group = self.carrier_group(
                    "result_carry_scope",
                    port,
                    final,
                    len(parsed) if final else self.next_place(),
                    count_kinds=("stage_port", "export"),
                )
                _need(
                    separator is None or separator["subject"] == group["export"],
                    "nested separator",
                )
                if group["export"]["kind"] == "export":
                    begin, end = group["count_span"]
                    overlays = [
                        r
                        for r in _records(self.document["ranges"])
                        if r["kind"] == "expression_range"
                        and r["role"] == "reference"
                        and (r["start"], r["end"]) == (begin, end)
                    ]
                    _need(len(overlays) == 1, "one authored nested reference range")
                    reference = overlays[0]["subject"]
                    _reference(reference)
                    _need(
                        reference["kind"] == "expression"
                        and self.within(self.cause(reference), self.cause(block)),
                        "nested reference expression scope",
                    )
                    self.seen_expressions.add(reference["position"])
                    self.expected_ranges.append(("reference", reference, begin, end))
                parsed.append(
                    {
                        "node": {
                            "kind": "group",
                            "port": port,
                            "alias": group["scope"],
                            "carriers": group["carriers"],
                        },
                        "export": group["export"],
                        "label": group["label"],
                        "helper": False,
                    }
                )
                self.row_stage_ports.add(encoded(port).decode())
                if self.peek() != "separator":
                    break
                continue
            shown, hidden = None, self.peek() == "hidden_key_open"
            if hidden or self.peek() == "float_key_open":
                shown, _ = self.take("syntax", self.peek(), "ANY_VALUE(")
            carrier = CARRIER_ROLES.get(self.peek() or "")
            _need(
                shown is None or self.peek() == "group_key_scope", "a shown Float key"
            )
            if carrier is not None:
                kind, scope_role, qualifier_role, column_role = carrier
                port = self.lexical[self.cursor][0]["subject"]
                _need(port["kind"] == "stage_port", "carried port kind")
                _, carry_alias = self.take("identifier", scope_role, subject=port)
                qualifier, _ = self.take("syntax", qualifier_role, ".")
                token, name = self.take("identifier", column_role)
                node = {
                    "kind": kind,
                    "port": port,
                    "name": name,
                    "terminal": token["subject"],
                    "alias": carry_alias,
                    "qualifier": qualifier["subject"],
                }
                if shown is not None:
                    _need(shown["subject"] == node["qualifier"], "a shown Float key")
                    close = "hidden_key_close" if hidden else "float_key_close"
                    self.take("syntax", close, ")", shown["subject"])
                node["shown"], node["hidden"] = shown is not None, hidden
                node["one_zero"] = self.one_zero(node["qualifier"])
                self.row_stage_ports.add(encoded(port).decode())
            elif self.lexical[self.cursor][0]["subject"]["kind"] == "window" and (
                self.peek()
                in (
                    "window_open",
                    "window_result_cast_open",
                    "decimal_recipe_text",
                    "total_guard_open",
                    "decimal_guard_open",
                    "mean_open",
                    "frame_row_open",
                    "window_zero_open",
                )
            ):
                node = {"kind": "window", **self.window_parse(block)}
            elif self.peek() in (
                "aggregate_open",
                "aggregate_quantile",
                "aggregate_result_cast_open",
                "aggregate_root_open",
                "aggregate_zero_open",
                "aggregate_least_open",
                "aggregate_test_open",
                "aggregate_element_open",
                "aggregate_parts_open",
                "decimal_recipe_text",
                "total_guard_open",
                "mean_open",
            ) or (
                self.peek() == "decimal_guard_open"
                and self.lexical[self.cursor][0]["subject"]["kind"] == "aggregate"
            ):
                node = {"kind": "aggregate", **self.aggregate_parse(block)}
            else:
                # A hidden ORDER key keeps its literals under BIND_SAFE.
                self.specialized[0] = (
                    next(
                        token["subject"]["kind"]
                        for token, _ in self.lexical[self.cursor :]
                        if token["role"] == "alias"
                        and token["subject"]["kind"]
                        in {"stage_port", "export", "result_port"}
                    )
                    == "result_port"
                )
                node = {"kind": "value", "value": self.row_parse(block)}
                self.specialized[0] = False
            alias_token, _ = self.take("syntax", "alias", " AS ")
            export = alias_token["subject"]
            # A closed projection stage may end with hidden ORDER helpers: exact
            # carries of pre-projection ports, and computed keys, whose export is
            # a projection-role result port rather than a canonical export.
            helper = export["kind"] == "result_port" and node["kind"] in (
                "carry",
                "value",
            )
            _need(helper or export["kind"] in {"stage_port", "export"}, "export kind")
            _, label = self.take("identifier", "label", None, export)
            _need(separator is None or separator["subject"] == export, "separator")
            _need(
                node["kind"] not in CARRIED_KINDS or node["qualifier"] == export,
                "carried qualifier",
            )
            parsed.append(
                {"node": node, "export": export, "label": label, "helper": helper}
            )
            if node["kind"] == "window":
                windows_seen.append(node)
            if self.peek() != "separator":
                break
        around |= {"parsed": parsed, "items": self.ties_items(windows_seen)}
        from_token, _ = self.take("syntax", "from", " FROM ")
        reads_a_block = any(
            self.lexical[i][0]["role"] in {"exists_open", "scalar_open", "in_open"}
            for i in range(body_start, self.cursor)
        )
        producer = from_token["subject"]
        scan: dict[str, Any] = {}
        name = copied = None
        if self.peek() == "namespace":
            item, scan_index = self.bind_scan(producer)
            self.take(
                "identifier", "namespace", item["relation"]["namespace"], producer
            )
            self.take("syntax", "qualifier", ".", producer)
            self.take("identifier", "relation", item["relation"]["name"], producer)
            _need(self.cause(producer)["path"] == item["selector"]["module"])
            incoming = []
            for field in item["fields"]:
                realization = self.row_field_realization(field)
                incoming.append(
                    {
                        "name": field["column"],
                        "terminal": self.source_port(producer, field),
                        "source_port": self.source_port(producer, field),
                        "realization": realization,
                        "field": field,
                        "literal": None,
                    }
                )
            scan = {"kind": "scan", "description": item, "index": scan_index}
        elif (
            (copy := self.copy_of(producer)) is not None
            and copy.get("join") is True
            or self.peek() == "join_reference"
        ):
            _need(producer["kind"] == "join", "joined tail producer kind")
            name, copied = self.read_cte("join_reference", producer)
            source_body = self.row_ctes.get(name)
            _need(
                source_body is not None
                and source_body.get("join") is True
                and source_body["block"] == producer
                and (
                    source_body is self.row_bodies[-1]
                    or projection_input is not None
                    and source_body is projection_input.get("body")
                ),
                "a joined tail must read its own final JOIN",
            )
            assert source_body is not None
            incoming = source_body["outgoing"]
            scan = {"kind": "join", "body": source_body}
        elif copy is not None and copy["projection"] or self.peek() == "cte_reference":
            _need(
                producer["kind"]
                in {"select_block", "result_boundary", "set_body", "values_body"},
                "named producer kind",
            )
            name, copied = self.read_cte("cte_reference", producer)
            source_body = self.row_ctes.get(name)
            _need(
                source_body is not None
                and source_body["block"] == producer
                and source_body["projection"]
                and producer["kind"]
                == (
                    "set_body"
                    if source_body.get("set")
                    else "values_body"
                    if source_body.get("values")
                    else "result_boundary"
                    if source_body.get("result")
                    else "select_block"
                ),
                "named use must read a complete definition terminal",
            )
            assert source_body is not None
            incoming = source_body["outgoing"]
            scan = {"kind": "named", "body": source_body}
        elif self.peek() == "inline_open":
            _need(inline and producer["kind"] == "select_block", "inline stage use")
            self.take("syntax", "inline_open", "(", producer)
            source_body = self.row_select(producer, False, None, inline=True)
            self.take("syntax", "inline_close", ")", producer)
            _need(
                source_body["block"] == producer and not source_body["projection"],
                "an inline stage reads its own inline predecessor",
            )
            incoming = source_body["outgoing"]
            scan = {"kind": "stage", "body": source_body, "inline": True}
        else:
            _need(producer["kind"] == "select_block", "stage producer kind")
            name, copied = self.read_cte("stage_reference", producer)
            source_body = self.row_ctes.get(name)
            _need(
                source_body is not None
                and (
                    source_body is self.row_bodies[-1]
                    or projection_input is not None
                    and source_body is projection_input.get("body")
                )
                and source_body["block"] == producer
                and not source_body["projection"],
                "stage use must read its immediately preceding stage",
            )
            assert source_body is not None
            incoming = source_body["outgoing"]
            scan = {"kind": "stage", "body": source_body}
        alias_token, _ = self.take("syntax", "alias", " AS ")
        binding = alias_token["subject"]
        if scan["kind"] == "join":
            _need(binding["kind"] == "join_tail", "joined tail scope binding")
            _, alias = self.take("identifier", "join_scope", None, binding)
            expected = f"t{binding['position']}"
            _need(self.scope_named(alias, expected), "joined tail scope spelling")
        elif scan["kind"] == "stage":
            _need(binding == block, "stage scope binding")
            _, alias = self.take("identifier", "stage_scope", None, binding)
            # A stage of a let does not hide the row that its captured fields read.
            number = block["position"]
            hides = inline and self.capture_frames[-1]["alias"] == f"t{number}"
            expected = f"{'b' if hides else 't'}{number}"
            _need(self.scope_named(alias, expected), "stage scope spelling")
        else:
            _need(binding["kind"] == "input_use", "relation scope binding")
            _, alias = self.take("identifier", "relation_scope", None, binding)
            expected = f"s{binding['position']}"
            _need(self.scope_named(alias, expected), "relation scope spelling")
            scan["use"] = binding
        if scan["kind"] != "scan" and not scan.get("inline"):
            self.copy_columns(name, copied)
        _need(self.within(self.cause(binding), self.cause(block)))
        if scan["kind"] == "stage":
            owner = scan["body"]["definition"]
        elif inline:
            _need(bool(self.inline_owners), "an inline let outside its reading body")
            owner = self.inline_owners.pop(0)
        else:
            # The inline lets this body reads are planned before it.
            body_end = next(
                (
                    i
                    for i in range(self.cursor, len(self.lexical))
                    if self.lexical[i][0]["role"] == "cte_body_close"
                ),
                len(self.lexical),
            )
            # Phase71 S08: a Collect read is a read of the selected definition
            # (D-S08-4), which is planned last; each captured let it collects
            # is planned before it, at its first body, wherever it is read.
            collect_end = (
                body_end if body_start != self.root_first_body() else len(self.lexical)
            )
            self.inline_owners.extend(
                self.next_row_definition()
                for i in range(self.cursor, len(self.lexical) - 1)
                if self.lexical[i + 1][0]["role"] == "inline_open"
                and (
                    i < body_end - 1
                    and self.lexical[i][0]["role"]
                    in ("exists_from", "scalar_from", "in_from")
                    or i < collect_end - 1
                    and self.lexical[i][0]["role"] == "from"
                    and self.lexical[i][0]["subject"]["kind"] == "collect"
                )
            )
            owner = self.next_row_definition()
        self.row_block[0] = block
        laterals = []
        while self.peek() == "collect_lateral_open":
            _need(not inline, "a Collect read's parent row")
            laterals.append(self.collect_lateral(alias, incoming))
            self.row_block[0] = block
        groups = [item["node"] for item in parsed if item["node"]["kind"] == "collect"]
        _need(
            [node["collect"] for node in groups]
            == [lateral["collect"] for lateral in laterals],
            "each nested group reads its own lateral, in order",
        )
        for node, lateral in zip(groups, laterals, strict=True):
            carriers = node["group"]["carriers"]
            _need(
                node["group"]["scope"] == f"g{lateral['use']['position']}"
                and [c["name"] for c in carriers]
                == ["n", *(f"a{j}" for j in range(len(lateral["arrays"])))]
                and [c["subject"] for c in carriers[1:]]
                == [a["child"] for a in lateral["arrays"]],
                "a nested group reads exactly its lateral's count and arrays",
            )
            node["lateral"] = lateral
            lateral["export"] = node["group"]["export"]
        determinants = []
        if self.peek() == "group_by":
            _need(not laterals, "a Collect read is never grouped")
            token, _ = self.take("syntax", "group_by", " GROUP BY ")
            _need(token["subject"]["kind"] == "aggregation", "grouping owner kind")
            while True:
                if determinants:
                    self.take("syntax", "group_separator", ", ")
                start = self.lexical[self.cursor][0]["start"]
                opened = None
                if self.peek() == "lookup_key_open":
                    _need(self.family == "mysql", "a hidden key")
                    opened, _ = self.take("syntax", "lookup_key_open", "COALESCE(")
                port = self.lexical[self.cursor][0]["subject"]
                _need(port["kind"] == "stage_port", "grouping input port kind")
                self.take("identifier", "grouping_scope", alias, port)
                qualifier, _ = self.take("syntax", "grouping_qualifier", ".")
                key = qualifier["subject"]
                _need(key["kind"] == "group_key", "grouping determinant kind")
                column_token, name = self.take("identifier", "grouping_column")
                end = column_token["end"]
                if opened is not None:
                    _need(opened["subject"] == key, "a hidden key")
                    end = self.take("syntax", "lookup_key_close", ")", key)[0]["end"]
                zero = self.peek() == "float_key_zero"
                if zero:
                    end = self.take("syntax", "float_key_zero", " + 0e0", key)[0]["end"]
                self.expected_ranges.append(("grouping", key, start, end))
                determinants.append(
                    {
                        "key": key,
                        "port": port,
                        "name": name,
                        "terminal": column_token["subject"],
                        "zero": zero,
                        "hidden": opened is not None,
                    }
                )
                if self.peek() != "group_separator":
                    break
            if self.peek() == "group_having":
                _need(
                    self.family == "mysql"
                    and all(item["node"]["kind"] != "aggregate" for item in parsed),
                    "MySQL counts the rows of groups without a value",
                )
                self.take(
                    "syntax", "group_having", " HAVING COUNT(*) > 0", token["subject"]
                )
        if scan["kind"] == "scan":
            index = scan["index"]
            self.row_generated.append(
                ("qualified_scan", None, "R01", ("scan", index), None)
            )
            for field in scan["description"]["fields"]:
                self.row_generated.append(
                    (
                        "source_representation",
                        None,
                        "R02",
                        ("field", index, field["ordinal"]),
                        None,
                    )
                )
        elif scan["kind"] == "join":
            self.row_generated.append(("join_use", binding, "R07", "naming", None))
            for column in scan["body"]["header"]:
                self.row_generated.append(
                    ("join_terminal", column, "R07", "naming", None)
                )
        elif scan["kind"] == "named":
            self.row_generated.append(("named_use", binding, "R03", "naming", None))
            for column in incoming:
                self.row_generated.append(
                    ("immediate_terminal", column["terminal"], "R03", "naming", None)
                )
        elif scan.get("inline"):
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
            self.row_generated.append(("stage_use", block, "R03", "naming", None))
            for column in scan["body"]["header"]:
                self.row_generated.append(
                    ("stage_terminal", column, "R03", "naming", None)
                )
        for item in parsed:
            node = item["node"]
            if node["kind"] != "group":
                continue
            matches = [
                column
                for column in incoming
                if column.get("group") is not None
                and [c["name"] for c in column["group"]["carriers"]]
                == [c["name"] for c in node["carriers"]]
                and [c["subject"] for c in column["group"]["carriers"][1:]]
                == [c["subject"] for c in node["carriers"][1:]]
            ]
            _need(
                len(matches) == 1 and node["alias"] == alias, "nested immediate group"
            )
            read = matches[0]
            _need(
                self.row_port_reads.setdefault(encoded(node["port"]).decode(), read)
                is read,
                "nested stage port binding drift",
            )
            item["source_group"] = read["group"]
            item["source_nulled"] = bool(read.get("nulled", False))

        def is_carry(item):
            return item["node"]["kind"] == "carry" or (
                item["node"]["kind"] == "group"
                and item["export"]["kind"] == "stage_port"
            )

        helpers = sum(1 for item in parsed if item["helper"])
        _need(
            all(item["helper"] for item in parsed[len(parsed) - helpers :])
            and (helpers == 0 or not final),
            "hidden ORDER helpers trail the visible columns of a closed stage",
        )
        visible_items = parsed[: len(parsed) - helpers]
        carries = sum(is_carry(item) for item in visible_items)
        _need(
            all(is_carry(item) for item in visible_items[:carries]),
            "carried columns precede computed ones",
        )
        kinds = [
            "carry" if is_carry(item) else item["node"]["kind"]
            for item in visible_items
        ]
        aggregate_body = "group_key" in kinds or "aggregate" in kinds
        result_body = "result" in kinds
        _need(
            not (aggregate_body and result_body)
            and not (aggregate_body and carries)
            and not (result_body and carries)
            and (not result_body or set(kinds) <= {"result", "value"})
            and (not aggregate_body or set(kinds) <= {"group_key", "aggregate"})
            and kinds.count("group_key") <= len(determinants)
            and (aggregate_body or not determinants),
            "one aggregation stage publishes only its determinants and results",
        )
        if aggregate_body:
            _need(
                kinds == sorted(kinds, reverse=True), "determinants precede occurrences"
            )
        mode = "grouped" if determinants else "global"
        empty_input = "no_groups" if determinants else "one_global_row"
        # A stage whose carried columns are all left out publishes its own ports alone.
        stage_body = self.columns_left_out and all(
            item["export"]["kind"] == "stage_port" for item in parsed
        )
        projection_body = carries == 0 and not aggregate_body and not stage_body
        window_definitions = self.window_clause_parse()
        window_declared = {
            item["symbol"]: item["specification"] for item in window_definitions
        }
        around |= {"declared": window_declared, "alias": alias}
        # The windows that the SQL holds: with so many a MIN or MAX can keep the query's own.
        many = 2 < len(
            {
                over.get("reference") or over["text"]
                for node in windows_seen
                for over in (node["specification"], *node.get("whole", ()))
            }
        )
        referenced = {
            over["reference"]
            for node in windows_seen
            for over in (node["specification"], *node.get("whole", ()))
            if "reference" in over
        }
        # A named use may only read a definition this body actually declared, and
        # a declaration that nothing uses is never emitted.
        _need(referenced <= set(window_declared), "window reference outside its clause")
        _need(set(window_declared) <= referenced, "unused generated window definition")
        if self.family == "mysql":
            self.shared_windows_check(windows_seen, window_definitions)
        outgoing, columns, deferred = [], [], []
        if aggregate_body:
            self.row_generated.append(
                (
                    "aggregation",
                    None,
                    "R12",
                    [
                        i
                        for i in self.statements
                        if self.premises[i]["key"] == "operator_environment"
                    ],
                    None,
                )
            )
        places = [
            slot if final else self.place(item["label"])
            for slot, item in enumerate(parsed)
        ]
        _need(places == sorted(set(places)), "stage column labels")
        projection_terminals: list[Any] = []
        width = 0
        if projection_body:
            width = self.widths.get(parsed[0]["export"]["position"] - places[0], 0)
            width += helpers
            _need(places[-1] < width, "stage column label")
            projection_terminals = self.result_ports(
                block,
                "projection",
                width,
                cte_terminals
                and [
                    self.ref(
                        "result_port", cte_terminals[0]["position"] + i - places[0]
                    )
                    for i in range(width)
                ],
            )
        carriers_header = {}
        left = -1
        for slot, (position, item) in enumerate(zip(places, parsed, strict=True)):
            node, export, label = item["node"], item["export"], item["label"]
            if projection_body:
                terminal = projection_terminals[position]
                self.row_counts["left_out"] += position - left - 1
                left = position
            else:
                terminal = export
            if node["kind"] == "group":
                carriers = node["carriers"]
                group = item["source_group"]
                _need(
                    (export["kind"] == "export") is projection_body,
                    "nested stage output kind",
                )
                _need(
                    cte_terminals is None or cte_terminals[slot] == terminal,
                    "declared nested stage terminal",
                )
                self.row_generated.append(("carry_projection", export, "R05", [], None))
                if final:
                    self.collect_output(
                        position,
                        {"export": export, "carriers": carriers},
                        group["lateral"],
                        container_nullable=item["source_nulled"],
                    )
                else:
                    carriers_header[position] = [c["subject"] for c in carriers[1:]]
                renamed = {
                    **group,
                    "carriers": [
                        {"subject": c["subject"], "name": c["label"]} for c in carriers
                    ],
                }
                outgoing.append(
                    {
                        "name": f"c{position}",
                        "terminal": terminal,
                        "source_port": None,
                        "realization": None,
                        "field": None,
                        "literal": None,
                        "origin": None,
                        "helper": False,
                        "strict": False,
                        "proof": False,
                        "nulled": item["source_nulled"],
                        "group": renamed,
                    }
                )
                columns.append(
                    {
                        "label": label,
                        "export": export,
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
                if projection_body:
                    _need(
                        encoded(group["collect"]).decode() in self.collect_bindings,
                        "carried collection has no actual lateral",
                    )
                    self.carried_collection_exports.append((group["collect"], export))
                    self.row_counts["projection"] += 1
                continue
            if node["kind"] == "collect":
                _need(projection_body, "a nested group is a projection column")
                lateral = node["lateral"]
                requirements = list(lateral["requirements"])
                requirements[1] = ("collect_count", export, "R27", [], None)
                self.row_generated.extend(requirements)
                if cte_terminals is not None:
                    _need(cte_terminals[slot] == terminal, "declared terminal")
                carriers = node["group"]["carriers"]
                if final:
                    self.collect_output(
                        position, {"export": export, "carriers": carriers}, lateral
                    )
                else:
                    carriers_header[position] = [c["subject"] for c in carriers[1:]]
                    deferred.append(("collect", position, lateral))
                group = {
                    "collect": node["collect"],
                    "lateral": lateral,
                    "carriers": [
                        {"subject": c["subject"], "name": c["label"]} for c in carriers
                    ],
                }
                # A nested group is no scalar projection of its body.
                outgoing.append(
                    {
                        "name": f"c{position}",
                        "terminal": terminal,
                        "source_port": None,
                        "realization": None,
                        "field": None,
                        "literal": None,
                        "origin": None,
                        "helper": False,
                        "strict": False,
                        "proof": False,
                        "group": group,
                    }
                )
                columns.append(
                    {
                        "label": label,
                        "export": export,
                        "terminal": terminal,
                        "realization": None,
                        "field": None,
                        "literal": None,
                        "root": None,
                        "position": position,
                        "origin": None,
                        "group": group,
                    }
                )
                continue
            origin = None
            # Whether an extreme or a row of a window hands on a value without its type.
            handed = False
            if node["kind"] in CARRIED_KINDS:
                if node["kind"] == "carry" and not item["helper"]:
                    beside = [
                        c
                        for i, c in enumerate(incoming)
                        if i == position
                        and (final or scan["kind"] == "scan")
                        or c["name"] == f"c{position}"
                        and not (final or scan["kind"] == "scan")
                    ]
                    _need(len(beside) == 1, "carried column beyond the scan")
                    read = beside[0]
                else:
                    matches = [
                        c
                        for c in incoming
                        if c["name"] == node["name"]
                        and c["terminal"] == node["terminal"]
                    ]
                    _need(len(matches) == 1, "carried column outside the stage scope")
                    read = matches[0]
                _need(
                    node["alias"] == alias
                    and node["name"] == read["name"]
                    and node["terminal"] == read["terminal"],
                    "carried column is not the immediate pass-through",
                )
                key = encoded(node["port"]).decode()
                _need(
                    self.row_port_reads.setdefault(key, read) is read,
                    "carried port binding drift",
                )
                realization, field = read["realization"], read["field"]
                literal = read.get("literal")
                origin = read.get("origin")
                root = None
                _need(
                    node.get("one_zero", False)
                    == (node["kind"] == "group_key" and _float_key(realization)),
                    "a Float key shows one zero",
                )
                if node["kind"] == "carry":
                    self.row_generated.append(
                        ("carry_projection", export, "R05", [], None)
                    )
                elif node["kind"] == "group_key":
                    bound = determinants[position]
                    _need(
                        bound["port"] == node["port"]
                        and bound["name"] == node["name"]
                        and bound["terminal"] == node["terminal"],
                        "GROUP BY must bind this determinant's own input value",
                    )
                    _need(
                        bound["hidden"] == node["hidden"]
                        and (not bound["hidden"] or realization["tag"] in HIDDEN_KEYS),
                        "a statement shows a hidden key by ANY_VALUE",
                    )
                    _need(
                        bound["zero"]
                        == (node["shown"] and not node["hidden"])
                        == _mysql_float_key(realization),
                        "a MySQL Float key has one zero",
                    )
                    _need(
                        realization["tag"] in GROUPING_TAGS
                        and (
                            realization["tag"] != "Bool"
                            or realization["domain"]["kind"] == "bool01"
                        )
                        and (
                            realization["tag"] != "Text"
                            or all(
                                realization["domain"].get(k) is not None
                                for k in ("encoding", "collation", "padding")
                            )
                        )
                        and (
                            realization["tag"] != "Decimal"
                            or all(
                                realization["domain"].get(k) is not None
                                for k in ("precision", "scale")
                            )
                        )
                        and (realization["tag"] != "Float" or _float_key(realization)),
                        "group determinant comparison domain",
                    )
                    origin = {
                        "role": "group_key",
                        "mode": mode,
                        "empty_input": empty_input,
                        "stage": block,
                        "function": None,
                        "determinant": bound["key"],
                        "aggregate": None,
                        "arguments": [],
                        "inputs": [read["terminal"]],
                        "result": export,
                    }
                    self.row_generated.append(
                        (
                            "group_key",
                            bound["key"],
                            "R12",
                            [
                                i
                                for i in self.statements
                                if self.premises[i]["key"] == "operator_environment"
                            ],
                            None,
                        )
                    )
                elif node["kind"] == "window_result":
                    self.row_window_projection_count[0] += 1
                    _need(
                        origin is not None and origin["role"] == "window_result",
                        "a window projection reads an established window result",
                    )
                    self.row_generated.append(
                        ("window_result_projection", None, "R17", [], None)
                    )
                else:
                    _need(origin is not None, "a result column reads a result port")
                    self.row_generated.append(
                        (
                            "result_projection",
                            self.counted(
                                "aggregate_projection",
                                self.row_counts,
                                next(self.result_projections, None),
                            ),
                            "R12",
                            [],
                            None,
                        )
                    )
            elif node["kind"] == "aggregate":
                requirement = len(self.row_generated)
                self.row_generated.append(
                    (
                        "aggregate",
                        node["aggregate"],
                        "R13",
                        [
                            i
                            for i in self.statements
                            if self.premises[i]["key"] == "operator_environment"
                        ],
                        # A MySQL extreme's SIGNED cast widens, never narrows.
                        None
                        if node["result_cast"] is None
                        or node["function"] in {"min", "max"}
                        else [{"overflow": TARGET_CHECKED}],
                    )
                )
                argument = None
                if node["argument"] is not None:
                    argument = self.row_resolve(
                        node["argument"], incoming, alias, node["aggregate"]
                    )
                    if self.family == "mysql" and node["function"] == "sum":
                        _need(
                            node.get("native_mysql_sum", False)
                            == (argument["tag"] == "Decimal"),
                            "unguarded MySQL SUM",
                        )
                    _need(
                        node.get("total", False)
                        == (
                            node["function"] in {"sum", "avg"}
                            and argument["tag"] == "Float"
                        ),
                        "a Float total in its own form",
                    )
                    _need(
                        ("mean" in node)
                        == (node["function"] == "avg" and argument["tag"] == "Decimal"),
                        "a Decimal average in its own form",
                    )
                    if node["function"] == "string_agg":
                        _need(
                            "read" in argument and argument["tag"] == "Text",
                            "string_agg value carrier",
                        )
                    elif node["function"] in {"first", "last"}:
                        _need("read" in argument, "first or last value carrier")
                    else:
                        # One established field, or one row expression that
                        # reads a row, lowered as a LET would be.
                        _need(
                            "read" in argument
                            or bool(self.parsed_terminals(node["argument"])),
                            "an aggregate argument is one direct established field",
                        )
                        _need(
                            argument["tag"] == "Int"
                            or (
                                node["function"] == "sum"
                                and argument["tag"] == "Decimal"
                            )
                            or "mean" in node
                            or (
                                node["function"]
                                in {"sum", "avg", *SPREAD_FUNCTIONS.values()}
                                and argument["tag"] == "Float"
                            )
                            or (
                                node["function"]
                                in {"count", "count_distinct", "count_distinct_tuple"}
                                and argument["tag"] in {"Timestamp", "Date", "UUID"}
                            )
                            or (
                                node["function"] in {"min", "max"}
                                and argument["tag"] in {"Timestamp", "Date"}
                            )
                            or (
                                node["function"]
                                in {
                                    "count",
                                    "count_distinct",
                                    "count_distinct_tuple",
                                    "min",
                                    "max",
                                }
                                and argument["tag"] == "Decimal"
                            )
                            or (
                                # MySQL deduplicates a finite DOUBLE alone.
                                # Signed zeros can split beside a wide key.
                                node["function"]
                                in {
                                    "count",
                                    "count_distinct",
                                    "count_distinct_tuple",
                                    "min",
                                    "max",
                                }
                                and argument["tag"] == "Float"
                                and (
                                    self.family == "postgres"
                                    or node["function"] != "count_distinct_tuple"
                                    and argument["storage"] == {"kind": "my_double"}
                                    and argument["domain"] == FINITE_FLOAT
                                )
                            )
                            or (
                                node["function"] in {"median", "quantile"}
                                and self.family == "postgres"
                                and (
                                    argument["tag"] == "Decimal"
                                    or argument["tag"] == "Float"
                                    and argument["domain"] == FINITE_FLOAT
                                )
                            )
                            or (
                                node["function"]
                                in {"count", "count_distinct", "count_distinct_tuple"}
                                and argument["tag"] in {"Text", "Bool"}
                            )
                            or (
                                node["function"]
                                in {"filtered_count", "group_any", "group_all"}
                                and argument["tag"] == "Bool"
                            ),
                            "aggregate argument carrier",
                        )
                delimiter = (
                    None
                    if node["delimiter"] is None
                    else self.row_resolve(
                        node["delimiter"], incoming, alias, node["aggregate"]
                    )
                )
                extras = [
                    self.row_resolve(value, incoming, alias, node["aggregate"])
                    for value in node["extra_arguments"]
                ]
                self.counted_values.update(
                    text
                    for text, member in zip(node.get("texts", ()), [argument, *extras])
                    if member is not None and member["nullable"] is False
                )
                if node["function"] == "count_distinct_tuple":
                    for member in [argument, *extras]:
                        _need(
                            "read" in member
                            and (
                                member["tag"] in {"Int", "Bool"}
                                or self.family == "postgres"
                                and member["tag"]
                                in {
                                    "Timestamp",
                                    "Date",
                                    "UUID",
                                    "Float",
                                    "Decimal",
                                    "Text",
                                }
                                or self.family == "mysql"
                                and member["tag"] == "Text"
                                and member["storage"]["kind"] == "my_varchar"
                                and member["domain"]["collation"] == "utf8mb4_0900_bin"
                                and member["domain"]["padding"] == "NO PAD"
                            ),
                            "count_distinct_tuple field carrier",
                        )
                order_by = []
                for value, direction, written in node["order_by"]:
                    key = self.row_resolve(value, incoming, alias, node["aggregate"])
                    self.null_place(
                        written, direction, key.get("proof", key["nullable"] is False)
                    )
                    order_by.append(key)
                realization = self.aggregate_realization(
                    node["function"],
                    argument,
                    node["argument_cast"],
                    delimiter,
                    order_by,
                    node["result_cast"],
                    grouped=mode == "grouped",
                    mean=node.get("mean"),
                    guarded=node.get("guarded", False),
                    or_zero=node.get("or_zero", False),
                    never=argument is not None
                    and never_none({**argument, "realization": argument}),
                )
                handed = node["function"] in {"min", "max", "first", "last"}
                handed = handed and bool((argument or {}).get("untyped"))
                _need(
                    node.get("one_zero", False)
                    == (
                        node["function"] in {"min", "max"}
                        and realization["tag"] == "Float"
                    ),
                    "a Float extreme shows one zero",
                )
                if "checked_decimal" in realization:
                    self.row_generated[requirement] = (
                        *self.row_generated[requirement][:4],
                        [{"overflow": "target_checked_decimal_overflow"}]
                        if realization.pop("checked_decimal")
                        else None,
                    )
                elif (
                    node["function"] in {"median", "quantile"}
                    and self.family == "postgres"
                    and argument is not None
                    and argument["tag"] == "Float"
                ):
                    self.row_generated[requirement] = (
                        *self.row_generated[requirement][:4],
                        [{"underflow": "target_checked_binary64_underflow"}],
                    )
                elif node["function"] in {"sum", "avg", *SPREAD_FUNCTIONS.values()}:
                    # Evidence follows the function and argument tag: only a
                    # Float sum, average, variance or deviation rests on the
                    # target's overflow check.
                    assert argument is not None
                    if argument["tag"] == "Float":
                        self.row_generated[requirement] = (
                            *self.row_generated[requirement][:4],
                            self.float_failures(node["function"]),
                        )
                    elif node["function"] == "sum" and argument["tag"] == "Decimal":
                        self.row_generated[requirement] = (
                            *self.row_generated[requirement][:4],
                            self.decimal_failures(argument),
                        )
                    elif node["function"] == "sum" and self.family == "mysql":
                        # S02: the guard's checked BIGINT arithmetic, uncast.
                        self.row_generated[requirement] = (
                            *self.row_generated[requirement][:4],
                            [{"overflow": TARGET_CHECKED}],
                        )
                    elif node["function"] in SPREAD_FUNCTIONS.values():
                        self.row_generated[requirement] = (
                            *self.row_generated[requirement][:4],
                            None,
                        )
                if node["function"] == "filtered_sum" and self.family == "mysql":
                    # S03: the guard's checked BIGINT arithmetic, uncast.
                    self.row_generated[requirement] = (
                        *self.row_generated[requirement][:4],
                        [{"overflow": TARGET_CHECKED}],
                    )
                read, field, literal, root = None, None, None, None
                origin = {
                    "role": "aggregate_result",
                    "mode": mode,
                    "empty_input": empty_input,
                    "stage": block,
                    "function": node["function"],
                    "determinant": None,
                    "aggregate": node["aggregate"],
                    "arguments": [
                        value["root"]
                        for value in (argument, delimiter, *extras)
                        if value is not None
                    ],
                    # Every read of each input value tree, in source order.
                    "inputs": [
                        terminal
                        for value in (
                            node["argument"],
                            node["delimiter"],
                            *node["extra_arguments"],
                            *(item for item, _, _ in node["order_by"]),
                        )
                        if value is not None
                        for terminal in self.parsed_terminals(value)
                    ]
                    or [column["terminal"] for column in incoming],
                    "result": export,
                }
            elif node["kind"] == "window":
                function = WINDOW_SPELLINGS[node["spelling"]]
                specification = node["specification"]
                if "reference" in specification:
                    resolved = window_declared.get(specification["reference"])
                    _need(
                        resolved is not None,
                        "a named window use reads its own declaration",
                    )
                    assert resolved is not None
                    specification = resolved
                _need(
                    node["guard"] == self.frame_guard(function, specification["frame"]),
                    "MySQL asks for a row before a frame without the current row",
                )
                hidden = (
                    "extreme" in node
                    and not specification["orders"]
                    and specification["frame"] is None
                )
                if hidden:
                    # The SQL reads the partition alone: the requirements say how many keys
                    # and which offsets the window has.
                    specification = specification | self.hidden_window()
                elif "extreme" in node:
                    specification = self.authored_keys(node, specification)
                _need(not node["coalesced"], "only a MySQL extreme reads a COALESCE")
                # `aggregate_realization` checks the cast of an aggregate's argument.
                _need(
                    function in WINDOW_NUMERIC_AGGREGATES
                    or all(item.get("cast") is None for item in node["arguments"]),
                    "only an aggregate casts its window argument",
                )
                operators = [
                    i
                    for i in self.statements
                    if self.premises[i]["key"] == "operator_environment"
                ]
                # R14 owns the computation and its comparison domains, R15 owns the
                # realized specification, so each structure keeps its own cause.
                window_requirement = len(self.row_generated)
                self.row_generated.append(
                    ("window_computation", None, "R14", operators, None)
                )
                self.row_generated.append(
                    ("window_specification", None, "R15", [], None)
                )
                # R15-INT-OFFSET-V1: a finite offset is an exact signed64 count or
                # distance, and a RANGE one also owns its threshold arithmetic.
                offsets = list(specification.get("offsets", ()))
                frame = specification["frame"]
                for bound in () if frame is None else (frame["start"], frame["end"]):
                    head, _, tail = bound.partition(" ")
                    if head.isdigit():
                        _need(
                            re.fullmatch(r"0|[1-9][0-9]*", head) is not None
                            and tail in {"PRECEDING", "FOLLOWING"}
                            and int(head) <= I64_MAX,
                            "a finite frame offset stays inside signed64",
                        )
                        offsets.append((tail, int(head)))
                if offsets:
                    self.row_generated.append(
                        ("window_frame_offset_domain", None, "R15", [], None)
                    )
                    if frame is not None and frame["unit"] == "range":
                        self.row_generated.append(
                            ("window_range_arithmetic", None, "R15", operators, None)
                        )
                for _binding in specification["partitions"]:
                    self.row_generated.append(
                        ("window_partition_comparison", None, "R14", [], None)
                    )
                for _item in specification["orders"]:
                    self.row_generated.append(
                        ("window_order_comparison", None, "R14", [], None)
                    )

                def window_input(binding):
                    """The one established input column this component reads."""
                    _need(binding["alias"] == alias, "window component scope")
                    matched = [
                        column
                        for column in incoming
                        if column["name"] == binding["name"]
                    ]
                    _need(
                        len(matched) == 1,
                        "a window component reads one established input column",
                    )
                    return matched[0]

                for key in () if hidden else specification["orders"]:
                    self.null_place(
                        key["written"], key["direction"], never_none(window_input(key))
                    )
                if "extreme" in node:
                    self.extreme_check(node, specification, window_input, many)
                for binding in specification["partitions"]:
                    _need(
                        binding["zero"]
                        == _mysql_float_key(window_input(binding)["realization"]),
                        "a MySQL Float partition key has one zero",
                    )
                if offsets and frame is not None and frame["unit"] == "range":
                    _need(
                        len(specification["orders"]) == 1,
                        "an offset RANGE keeps one ORDER key",
                    )
                    key = specification["orders"][0]
                    _need(
                        range_thresholds_exact(
                            window_input(key)["realization"], key["direction"], offsets
                        ),
                        "every RANGE threshold of the key domain stays inside signed64",
                    )
                ports = [
                    window_input(item)
                    for item in node["arguments"]
                    if item["kind"] == "port"
                ]
                value = ports[0] if ports else None
                # Whether a row that is not there makes the result NULL, and the
                # columns whose own nullability the result has.
                missing, literal = True, None
                deciding: list[Any] = [value]
                if function in WINDOW_NAVIGATION_FUNCTIONS:
                    navigated = node["arguments"][1:]
                    if len(navigated) == 2:
                        if navigated[1]["kind"] == "port":
                            deciding.append(window_input(navigated[1]))
                            missing = False
                        else:
                            # A NULL default is itself returned for a missing row.
                            literal = navigated[1]["value"]
                            missing = literal == "NULL"
                    if navigated and navigated[0].get("value") == "0":
                        # The row at offset 0 is always there.
                        missing, deciding = False, [value]
                if function in WINDOW_NUMERIC_AGGREGATES:
                    rows = node.get("rows", False)
                    _need(
                        (value is None and not node["arguments"])
                        if rows
                        else (value is not None and len(node["arguments"]) == 1),
                        "one window aggregate field",
                    )
                    field_value = None if value is None else value["realization"]
                    tag = None if field_value is None else field_value["tag"]
                    _need(
                        rows
                        or function == "count"
                        and tag in {"Int", "Text", "Bool"}
                        or tag == "Int"
                        and (function != "sum" or self.family == "postgres")
                        or tag in {"Decimal", "Float"}
                        and (
                            function in {"count", "min", "max", "sum", "avg"}
                            or tag == "Float"
                        ),
                        "window numeric carrier",
                    )
                    _need(
                        ("mean" in node) == (function == "avg" and tag == "Decimal"),
                        "a Decimal average in its own form",
                    )
                    _need(
                        node.get("total", False)
                        == (function in {"sum", "avg"} and tag == "Float"),
                        "a Float total in its own form",
                    )
                    realization = self.aggregate_realization(
                        function,
                        field_value,
                        None if rows else node["arguments"][0]["cast"],
                        result_cast=node["result_cast"],
                        grouped=holds_its_row(specification["frame"]),
                        mean=node.get("mean"),
                        guarded=node.get("guarded", False),
                        or_zero=node.get("or_zero", False),
                        never=value is not None and never_none(value),
                    )
                    if function in {"sum", "avg"}:
                        checked = realization.pop("checked_decimal", tag == "Decimal")
                        self.row_generated[window_requirement] = (
                            *self.row_generated[window_requirement][:4],
                            self.float_failures(function)
                            if tag == "Float"
                            else self.decimal_failures(field_value)
                            if function == "sum" and tag == "Decimal"
                            else [{"overflow": "target_checked_decimal_overflow"}]
                            if tag == "Decimal" and checked
                            else [{"overflow": TARGET_CHECKED}]
                            if function == "sum" and tag == "Int"
                            else None,
                        )
                else:
                    realization = self.window_realization(
                        function, value, literal, missing, deciding
                    )
                handed = realization["tag"] == "Decimal"
                handed = handed and function not in {"sum", "avg"}
                handed = handed and any(item.get("untyped") for item in ports)
                _need(
                    node.get("one_zero", False)
                    == (function in {"min", "max"} and realization["tag"] == "Float"),
                    "a Float extreme shows one zero",
                )
                read, field, literal, root = None, None, None, None
                if realization["nullable"] is None:
                    # Non-null only where the computed values it reads are proved so.
                    proved = all(
                        item["realization"]["nullable"] is False
                        or item.get("proof", False)
                        for item in deciding
                    )
                    root = {
                        "strict": proved,
                        "proof": proved,
                        "derived": self.widest(
                            item.get("derived")
                            if item["realization"]["nullable"] is None
                            else item["realization"]["nullable"]
                            for item in deciding
                        ),
                    }
                origin = {
                    "role": "window_result",
                    "function": function,
                    "selected": True,
                    "window": node["window"],
                    "stage": block,
                    "definition": owner,
                    # The port of each input column that the stage keeps, by its place.
                    "inputs": {
                        place: item["node"]["port"]
                        for place, item in zip(places, parsed, strict=True)
                        if item["node"]["kind"] in CARRIED_KINDS
                    },
                    "result": export,
                }
                window_key = encoded(node["window"]).decode()
                _need(
                    window_key not in self.row_window_shape,
                    "duplicate window occurrence",
                )
                argument_base = sum(
                    len(items) for items in self.row_window_arguments.values()
                )
                self.row_window_arguments[window_key] = [
                    self.ref("window_argument", argument_base + i)
                    for i in range(len(node["arguments"]))
                ]
                # Ranking/distribution calls without a scalar read retain one
                # relation-input dependency; value calls retain their read(s).
                use_count = (
                    max(1, len(ports))
                    + len(specification["partitions"])
                    + len(specification["orders"])
                )
                use_base = sum(len(items) for items in self.row_window_uses.values())
                self.row_window_uses[window_key] = [
                    self.ref("window_use", use_base + i) for i in range(use_count)
                ]
                self.row_window_shape[window_key] = (
                    len(node["arguments"]),
                    use_count,
                )
            else:
                self.row_generated.append(
                    ("computed_projection", export, "R05", [], None)
                )
                resolved = self.row_resolve(node["value"], incoming, alias, export)
                realization = {
                    k: resolved[k] for k in ("tag", "storage", "nullable", "domain")
                }
                if "proven_int_range" in resolved:
                    realization["proven_int_range"] = resolved["proven_int_range"]
                    if resolved.get("varies"):
                        realization["varies"] = True
                read = resolved.get("read")
                field = None if read is None else read["field"]
                origin = None if read is None else read.get("origin")
                if "value" in resolved:
                    literal = {
                        **resolved["value"],
                        "origin": self.literal_origin(
                            resolved["value"], export, terminal
                        ),
                    }
                else:
                    # A reference keeps whatever its own carrier holds, so a literal
                    # stays a literal and a field read stays a field read.
                    literal = None if read is None else read.get("literal")
                root = resolved
            untyped = handed or bool((root or read or {}).get("untyped"))
            _need(not (final and untyped), "a result without its type")
            if cte_terminals is not None:
                _need(cte_terminals[slot] == terminal, "declared stage terminal")
            if final:
                realization = self.row_output(
                    position,
                    label,
                    node,
                    root,
                    read,
                    realization,
                    block,
                    terminal,
                    export,
                    scan,
                    alias,
                    origin,
                )
            elif projection_body and not item["helper"]:
                deferred.append(
                    (
                        position,
                        node,
                        root,
                        read,
                        realization,
                        block,
                        terminal,
                        export,
                        scan,
                        alias,
                        origin,
                        dict(self.row_counts),
                    )
                )
            if projection_body and not item["helper"]:
                counter = {
                    "window_result": "window_projection",
                    "result": "aggregate_projection",
                }.get(node["kind"], "projection")
                self.row_counts[counter] += 1
            outgoing.append(
                {
                    "name": f"c{position}",
                    "terminal": terminal,
                    "source_port": None if read is None else read.get("source_port"),
                    "realization": realization,
                    "field": field,
                    "literal": literal,
                    "origin": origin,
                    "helper": item["helper"],
                    "strict": (
                        realization["nullable"] is False
                        if root is None
                        else root.get("strict", realization["nullable"] is False)
                    ),
                    # A carried computed value keeps its producer's own non-null
                    # proof; only a later NON_NULL claim may consume it.
                    "proof": (
                        root.get("proof", False)
                        if root is not None
                        else read is not None
                        and node["kind"] in CARRIED_KINDS
                        and read.get("proof", False)
                    ),
                    # An unpublished computed value's semantic nullability.
                    "derived": (root if root is not None else read or {}).get(
                        "derived"
                    ),
                    # MySQL computes a value where it is read once it merges its body.
                    "value": not aggregate_body
                    and not windows_seen
                    and (
                        node["kind"] == "value"
                        if read is None
                        else read.get("value", False)
                    ),
                    "limited": (read or {}).get("limited", False),
                    "left_out": (root or read or {}).get("left_out"),
                    "raises": (root or read or {}).get("raises", False),
                    **(
                        {"never_none": root["never_none"]}
                        if root is not None and "never_none" in root
                        else {"never_none": self.never_none(read)}
                        if read is not None
                        else {}
                    ),
                    "untyped": untyped,
                }
            )
            columns.append(
                {
                    "label": label,
                    "export": export,
                    "terminal": terminal,
                    "realization": realization,
                    "field": field,
                    "literal": literal,
                    "root": root,
                    "position": position,
                    "origin": origin,
                }
            )
        self.row_counts["left_out"] += max(width - left - 1, 0)
        parsed_predicate = None
        condition_at = self.cursor
        satisfying = False
        if self.peek() in {"where", "satisfying"}:
            satisfying = self.peek() == "satisfying"
            where_token, _ = self.take("syntax", self.peek(), " WHERE ")
            predicate = where_token["subject"]
            _need(predicate["kind"] == "filter", "filter root kind")
            _need(projection_body is False, "a filter body carries its rows")
            _need(not aggregate_body, "a filter is its own stage, not the grouping")
            self.row_generated.append(
                (
                    "satisfying_root" if satisfying else "predicate_root",
                    predicate,
                    "R12" if satisfying else "R06",
                    [
                        i
                        for i in self.statements
                        if self.premises[i]["key"] == "operator_environment"
                    ],
                    None,
                )
            )
            self.specialized[0] = satisfying
            if not inline:
                self.capture_frames.append({"alias": alias, "incoming": incoming})
            outer_having = self.having_context[0]
            self.having_context[0] = (predicate, owner) if satisfying else None
            predicate_start = self.lexical[self.cursor][0]["start"]
            parsed_predicate = self.condition_parse(
                block, place="rerun" if inline else "once"
            )
            if satisfying:
                root_reference = self.node_expression(parsed_predicate)
                if root_reference is not None and not self.within(
                    self.cause(root_reference), self.cause(predicate)
                ):
                    self.having_uses.append(
                        (root_reference, (predicate, owner), predicate, 0, ())
                    )
                self.having_ranges.append(
                    (
                        predicate_start,
                        self.lexical[self.cursor - 1][0]["end"],
                        predicate,
                        owner,
                    )
                )
            # An inline let's own filters are planned before its reader's.
            if predicate not in self.row_filters:
                self.row_filters.append(predicate)
            root = self.row_resolve(parsed_predicate, incoming, alias, predicate)
            self.having_context[0] = outer_having
            if not inline:
                self.capture_frames.pop()
            self.specialized[0] = False
            _need(
                root["tag"] == "Bool" and root["domain"]["kind"] == "bool01",
                "predicate root is not a Boolean value",
            )
            _need(carries == len(visible_items), "a filter body carries its rows alone")
            if satisfying:
                # Only an already-computed aggregate stage value can be filtered
                # after grouping; a raw input or row LET value cannot reach here.
                _need(
                    all(column.get("origin") is not None for column in incoming),
                    "satisfying reads only established aggregate stage results",
                )
        self.row_generated.append(("read_only_select_bytes", None, "R23", [], None))
        body = {
            "block": block,
            "columns": columns,
            "outgoing": outgoing,
            "projection": projection_body,
            "definition": owner,
            "final": final,
            "scan": scan,
            "header": cte_terminals,
            "deferred": deferred,
            "helpers": helpers,
            "width": width,
            "carriers": carriers_header,
            # MySQL stores the body (more than one row: True) instead of merging it.
            "stored": bool(determinants)
            if aggregate_body
            else True
            if windows_seen or reads_a_block
            else None,
        }
        if self.family == "postgres" and determinants:
            parent = scan.get("body") or {}
            body["filtered_groups"] = (
                parent.get("test") is not None
                and parent["scan"]["kind"] == "scan"
                and all(
                    node["kind"] == "group_key"
                    or node["function"] in {"count", "min", "max"}
                    and (
                        node["argument"] is None
                        or node["argument"]["kind"] == "reference"
                    )
                    for node in (item["node"] for item in visible_items)
                )
            )
        if (
            self.family == "postgres"
            and self.guarded
            and not (aggregate_body or windows_seen)
        ):
            body["test"] = parsed_predicate
            body["having"] = satisfying
            if parsed_predicate is not None:
                body["tested_ctes"] = {
                    text
                    for token, text in self.lexical[condition_at : self.cursor]
                    if token["role"]
                    in {"exists_reference", "scalar_reference", "in_reference"}
                }
            body["passed"] = [item["node"] for item in parsed]
        self.row_bodies.append(body)
        _need(
            sum(len(c["group"]["carriers"]) if c.get("group") else 1 for c in columns)
            <= self.limits["columns"],
            "physical body width",
        )
        return body
