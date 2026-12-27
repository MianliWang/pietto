"""The select path: named SQL without values (`_decode_named_sql`) and the fixed decoder's SELECT."""

from __future__ import annotations

import re
from collections import Counter

from _pietto_sql_emission import _need, encoded
from _pietto_sql_emission_document import (
    _cause_location,
    _identifier_token,
    _keys,
    _public_premises,
    _range_provenance,
    _records,
)
from _pietto_sql_emission_state import _State


def column_place(label):
    """The place of a column among those of its relation."""
    match = re.fullmatch(r"c(0|[1-9][0-9]*)", label)
    _need(match is not None, "stage column label")
    assert match is not None
    return int(match[1])


def projection_widths(document, tokens):
    """The number of columns of each projection, by the position of its first export.

    A column that nothing reads is left out. The place of a column stands in its label, and that
    of the next projection says how many there are.
    """
    count = sum(
        r["denominator"] == "original"
        and r["subject"]["kind"] == "export"
        and r["kind"] in {"export_representation", "collection"}
        for r in document["requirements"]
    )
    tokens = list(tokens)
    firsts, depth, collects, seen, array = {count}, 0, 0, 0, False
    final = not tokens or tokens[0][0] != "with"
    for role, text, subject in tokens:
        depth += (role == "inline_open") - (role == "inline_close")
        collects += (role == "collect_lateral_open") - (role == "collect_lateral_close")
        final |= role == "with_body"
        if role.endswith("column"):
            array = role == "collect_carrier_column" and not re.fullmatch(
                r"n|c[0-9]+", text
            )
        # The arrays of a collected column stand after its count and have no place of their own.
        if role != "label" or array or collects and not re.match(r"c[0-9]", text):
            continue
        # The ports of a JOIN are no exports, and in a stage of first tests have other labels.
        if subject["kind"] == "join_port":
            continue
        if final and not depth and not collects:
            # Each operand of a set has the labels of the first again.
            place, seen = seen, seen + 1
            if place:
                continue
        else:
            place = column_place(text)
        if subject["kind"] == "export":
            firsts.add(subject["position"] - place)
    ordered = sorted(firsts)
    return {a: b - a for a, b in zip(ordered, ordered[1:])}


def _decode_named_sql(document, fields, limits):
    """Read the finite WITH grammar from bytes; never import compiler machinery."""
    sql = document["sql"].encode("utf-8")
    provenance = _range_provenance(document)
    expected_case = (
        "quoted_exact"
        if document["target"]["family"] == "postgres"
        else "lower_case_table_names=0"
    )
    cases = [
        p["value"]
        for p in _public_premises(document["request"]["contract"])
        if p["key"] == "identifier_case" and p["scope"] == "statement"
    ]
    _need(bool(cases) and all(value == expected_case for value in cases))
    tokens = []
    offset = 0
    for interval in _records(document["ranges"]):
        _keys(interval, ("start", "end", "kind", "role", "subject", "origins"))
        _need(type(interval["start"]) is int and type(interval["end"]) is int)
        _need(interval["start"] == offset < interval["end"] <= len(sql))
        text = sql[offset : interval["end"]].decode("utf-8")
        _need(interval["kind"] in {"identifier", "syntax"})
        if interval["kind"] == "identifier":
            text = _identifier_token(
                text, document["target"]["family"], interval["role"]
            )
        tokens.append((interval["kind"], interval["role"], text, interval["subject"]))
        offset = interval["end"]
    _need(offset == len(sql))
    cursor = 0

    def reference(kind, position):
        return {"kind": kind, "position": position}

    def origins(ref):
        return provenance[ref["kind"], ref["position"]]

    def cause(ref):
        locations = [_cause_location(o) for o in origins(ref)]
        _need(
            all(location == locations[0] for location in locations),
            "conflicting subject causes",
        )
        return locations[0]

    def within(child, parent):
        return child["path"] == parent["path"] and (
            parent["line"],
            parent["column"],
        ) <= (child["line"], child["column"]) <= (
            child["end_line"],
            child["end_column"],
        ) <= (parent["end_line"], parent["end_column"])

    def take(kind, role, text=None, subject=None):
        nonlocal cursor
        _need(cursor < len(tokens), "missing SQL token")
        actual_kind, actual_role, actual_text, actual_subject = tokens[cursor]
        cursor += 1
        _need((actual_kind, actual_role) == (kind, role))
        _need(text is None or actual_text == text)
        _need(subject is None or actual_subject == subject)
        return actual_text, actual_subject

    def peek():
        return tokens[cursor][1] if cursor < len(tokens) else None

    widths = projection_widths(
        document, ((role, text, subject) for _, role, text, subject in tokens)
    )
    ctes = {}
    bodies = []
    field_uses = []
    projection_base = 0
    input_base = 0
    physical_count = 0
    description = fields[0][1]
    originals = Counter()

    def select(owner, final=False):
        nonlocal projection_base, input_base, physical_count
        take("syntax", "select", "SELECT ", owner)
        selected = []
        width = widths.get(projection_base, 0)
        last = -1
        while True:
            # A column that nothing reads is left out, and its place stays free.
            i = (
                last + 1
                if final
                else column_place(
                    next(t[2] for t in tokens[cursor:] if t[1] == "label")
                )
            )
            _need(last < i < width, "projection place")
            projection = reference("projection", projection_base + i)
            export = reference("export", projection_base + i)
            if last >= 0:
                take("syntax", "separator", ", ", projection)
            last = i
            alias, input_ref = take("identifier", "column_scope")
            _need(input_ref["kind"] == "input_port")
            take("syntax", "qualifier", ".", projection)
            name, terminal = take("identifier", "column")
            take("syntax", "alias", " AS ", projection)
            label, _ = take("identifier", "label", None if final else f"c{i}", export)
            selected.append(
                (i, alias, input_ref, name, terminal, label, projection, export)
            )
            if peek() != "separator":
                break
        _, producer_ref = take("syntax", "from", " FROM ")
        _need(producer_ref["kind"] == "definition")
        producer_name = None
        if peek() == "namespace":
            _need(producer_ref == reference("definition", 0))
            take(
                "identifier",
                "namespace",
                description["relation"]["namespace"],
                producer_ref,
            )
            take("syntax", "qualifier", ".", producer_ref)
            take(
                "identifier", "relation", description["relation"]["name"], producer_ref
            )
            producer_columns = [
                {
                    "place": i,
                    "name": f["column"],
                    "terminal": reference("source_port", f["ordinal"]),
                    "field": f,
                }
                for i, f in enumerate(description["fields"])
            ]
            producer_width = len(producer_columns)
            physical_count += 1
        else:
            producer_name, _ = take("identifier", "cte_reference", subject=producer_ref)
            _need(producer_name in ctes, "forward or captured CTE reference")
            _need(ctes[producer_name]["definition"] == producer_ref)
            producer_columns = ctes[producer_name]["columns"]
            producer_width = ctes[producer_name]["width"]
        use = reference("input_use", len(bodies))
        take("syntax", "alias", " AS ", use)
        alias, _ = take("identifier", "relation_scope", f"s{len(bodies)}", use)
        consumer_cause, producer_cause, use_cause = (
            cause(owner),
            cause(producer_ref),
            cause(use),
        )
        _need(within(use_cause, consumer_cause), "use outside consumer source scope")
        route = origins(use)[0]["sources"]
        _need(
            any(
                s["kind"] == "referenced_declaration"
                and s["location"] == producer_cause
                for s in route
            ),
            "missing immediate producer declaration",
        )
        hops = [s for s in route if s["kind"] in {"import_item", "export_item"}]
        module = consumer_cause["path"]
        _need(len(hops) % 2 == 0)
        for imported, exported in zip(hops[::2], hops[1::2], strict=True):
            _need(
                imported["kind"] == "import_item"
                and imported["path"] == module
                and exported["kind"] == "export_item",
                "broken import provenance trail",
            )
            module = exported["path"]
        _need(module == producer_cause["path"], "missing import provenance trail")
        names = {
            column["name"]: (column["place"], column) for column in producer_columns
        }
        _need(len(names) == len(producer_columns))
        output = []
        for (
            i,
            qualifier,
            input_ref,
            name,
            terminal,
            label,
            projection,
            export,
        ) in selected:
            _need(qualifier == alias and name in names)
            index, producer_column = names[name]
            _need(input_ref == reference("input_port", input_base + index))
            _need(terminal == producer_column["terminal"], "wrong immediate terminal")
            _need(cause(input_ref) == use_cause, "input port outside its use")
            _need(
                cause(terminal) == producer_cause,
                "terminal outside producer source scope",
            )
            _need(
                cause(export) == cause(projection)
                and within(cause(projection), consumer_cause),
                "projection/export source correspondence",
            )
            field = producer_column["field"]
            if final:
                _need(i < len(fields))
                public = fields[i][0]
                correspondence = public["correspondence"]
                _need(label == public["label"] and field is fields[i][2])
                _need(correspondence["input_port"] == input_ref)
                _need(
                    correspondence["projection"] == projection
                    and correspondence["export"] == export
                )
                _need(
                    correspondence["source_port"]
                    == reference("source_port", field["ordinal"])
                )
            field_uses.append((field["ordinal"], projection["position"], len(bodies)))
            output.append(
                {
                    "place": i,
                    "name": label,
                    "terminal": reference("result_port", projection_base + i),
                    "field": field,
                }
            )
        _need(not final or len(output) == len(fields) == width)
        originals.update(
            {
                "export_representation": width,
                "expression": width,
                "stage_value": producer_width,
                "scope": 1,
                "result": 2 * width,
            }
        )
        bodies.append(
            {
                "producer": producer_name,
                "producer_columns": producer_columns,
                "use": use,
                "columns": output,
                "width": width,
            }
        )
        projection_base += width
        input_base += producer_width
        return output

    take("syntax", "with", "WITH ", reference("selected_plan", 0))
    _need(
        cause(reference("selected_plan", 0))["path"]
        == document["request"]["owner"]["module"]
    )
    _need(
        cause(reference("definition", 0))["path"] == description["selector"]["module"]
    )
    while True:
        index = len(ctes)
        definition = reference("definition", index + 1)
        if index:
            take("syntax", "cte_separator", ", ", definition)
        name, _ = take("identifier", "cte_name", f"p{index}", definition)
        take("syntax", "cte_body_open", " AS (", definition)
        first = projection_base
        output = select(definition)
        _need(
            [c["terminal"] for c in output]
            == [reference("result_port", first + c["place"]) for c in output]
            # A column that nothing reads stands in no range, and so has no origins.
            and all(
                cause(terminal) == cause(definition)
                for terminal in (c["terminal"] for c in output)
                if (terminal["kind"], terminal["position"]) in provenance
            ),
            "CTE columns outside defining source",
        )
        take("syntax", "cte_body_close", ")", definition)
        ctes[name] = {
            "definition": definition,
            "columns": output,
            "width": bodies[-1]["width"],
            "producer": bodies[-1]["producer"],
        }
        if peek() != "cte_separator":
            break
    take("syntax", "with_body", " ", reference("definition", len(ctes) + 1))
    _need(
        cause(reference("definition", len(ctes) + 1))
        == cause(reference("selected_plan", 0))
    )
    select(reference("selected_plan", 0), final=True)
    _need(cursor == len(tokens) and physical_count == 1)
    visited = set()
    producer = bodies[-1]["producer"]
    while producer is not None:
        _need(producer not in visited)
        visited.add(producer)
        producer = ctes[producer]["producer"]
    _need(visited == set(ctes), "unreferenced SQL definition")
    originals["source_realization"] = 1
    generated = []
    for cte in ctes.values():
        generated.append(("cte_definition", "R03", cte["definition"], "naming"))
        generated.extend(
            ("terminal_column", "R03", c["terminal"], "naming") for c in cte["columns"]
        )
    for body in bodies:
        if body["producer"] is None:
            generated.append(("qualified_scan", "R01", None, "scan"))
            generated.extend(
                ("source_representation", "R02", None, ("field", field["ordinal"]))
                for field in description["fields"]
            )
        else:
            generated.append(("named_use", "R03", body["use"], "naming"))
            generated.extend(
                ("immediate_terminal", "R03", c["terminal"], "naming")
                for c in body["producer_columns"]
            )
        generated.extend(
            ("field_projection", "R02", None, ("field", c["field"]["ordinal"]))
            for c in body["columns"]
        )
        generated.append(("read_only_select_bytes", "R23", None, "none"))
    generated.append(("nonrecursive_with_bytes", "R23", None, "none"))
    _need(all(len(body["columns"]) <= limits["columns"] for body in bodies))
    _need(
        3 * len(bodies)
        + 2 * projection_base
        + 2 * len(ctes)
        + sum(len(c["columns"]) for c in ctes.values())
        <= limits["nodes"]
    )
    return originals, generated, field_uses


class _Select(_State):
    left_columns = 0

    def skip_expressions(self, position):
        """Go on to this expression. A literal that nothing reads has more than its column's one."""
        _need(
            position == self.expression_count
            or self.left_columns > 0
            and position > self.expression_count,
            "a skipped expression",
        )
        self.expression_count = position

    def select(self, owner, final=False):
        self.take("syntax", "select", "SELECT ", owner)
        selected = []
        width = self.widths.get(self.projection_count, 0)
        if final:
            # Every column of the result stands in the text, so the last expressions are its own.
            rest = Counter(token["role"] for token, _ in self.lexical[self.cursor :])
            first = (
                sum(
                    r["denominator"] == "original" and r["kind"] == "expression"
                    for r in self.document["requirements"]
                )
                - rest["label"]
                - rest["unary_open"]
            )
            self.skip_expressions(first)
        last = -1
        while True:
            # A column that nothing reads is left out, and its place stays free.
            i = last + 1 if final else self.next_place()
            _need(last < i < width, "projection place")
            projection = self.ref("projection", self.projection_count + i)
            export = self.ref("export", self.projection_count + i)
            if last >= 0:
                self.take("syntax", "separator", ", ", projection)
            self.left_columns += i - last - 1
            self.expression_count += i - last - 1
            last = i
            if self.peek() in {"unary_open", "anchor_open"}:
                self.skip_expressions(
                    self.lexical[self.cursor][0]["subject"]["position"]
                )
            expression = self.ref("expression", self.expression_count)
            if self.peek() == "column_scope":
                scope, alias = self.take("identifier", "column_scope")
                self.take("syntax", "qualifier", ".", projection)
                token, name = self.take("identifier", "column")
                value = {"reference": (alias, scope["subject"], name, token["subject"])}
                self.expression_count += 1
            else:
                value = {"literal": self.scalar(projection)}
            self.take("syntax", "alias", " AS ", projection)
            _, label = self.take(
                "identifier", "label", None if final else f"c{i}", export
            )
            _need(
                self.cause(export) == self.cause(projection)
                and self.within(self.cause(projection), self.cause(owner))
            )
            selected.append((i, value, label, projection, export, expression))
            if self.peek() != "separator":
                break
        self.left_columns += width - last - 1
        self.expression_count += width - last - 1
        token, _ = self.take("syntax", "from", " FROM ")
        producer_ref = token["subject"]
        producer_name = None
        if self.peek() == "namespace":
            _need(not self.bodies and producer_ref == self.ref("definition", 0))
            self.take(
                "identifier",
                "namespace",
                self.description["relation"]["namespace"],
                producer_ref,
            )
            self.take("syntax", "qualifier", ".", producer_ref)
            self.take(
                "identifier",
                "relation",
                self.description["relation"]["name"],
                producer_ref,
            )
            _need(
                self.cause(producer_ref)["path"]
                == self.description["selector"]["module"]
            )
            incoming = [
                {
                    "place": i,
                    "name": f["column"],
                    "terminal": self.ref("source_port", f["ordinal"]),
                    "canonical": self.ref("source_port", f["ordinal"]),
                    "field": f,
                    "literal": None,
                }
                for i, f in enumerate(self.description["fields"])
            ]
            incoming_width = len(incoming)
            for f in self.description["fields"]:
                self.source_type(f)
        else:
            _, producer_name = self.take(
                "identifier", "cte_reference", subject=producer_ref
            )
            _need(
                producer_name in self.ctes
                and self.ctes[producer_name]["definition"] == producer_ref
            )
            incoming = self.ctes[producer_name]["columns"]
            incoming_width = self.ctes[producer_name]["width"]
        use = self.ref("input_use", len(self.bodies))
        self.take("syntax", "alias", " AS ", use)
        _, alias = self.take(
            "identifier", "relation_scope", f"s{len(self.bodies)}", use
        )
        _need(self.within(self.cause(use), self.cause(owner)))
        route = self.provenance[use["kind"], use["position"]][0]["sources"]
        _need(
            any(
                s["kind"] == "referenced_declaration"
                and s["location"] == self.cause(producer_ref)
                for s in route
            )
        )
        hops = [s for s in route if s["kind"] in {"import_item", "export_item"}]
        module = self.cause(owner)["path"]
        _need(len(hops) % 2 == 0)
        for imported, exported in zip(hops[::2], hops[1::2], strict=True):
            _need(
                imported["kind"] == "import_item"
                and imported["path"] == module
                and exported["kind"] == "export_item"
            )
            module = exported["path"]
        _need(module == self.cause(producer_ref)["path"])
        names = {c["name"]: (c["place"], c) for c in incoming}
        _need(len(names) == len(incoming))
        output = []
        for i, item, label, projection, export, expression in selected:
            terminal = self.ref("result_port", self.projection_count + i)
            link, input_ref = None, None
            if "reference" in item:
                qualifier, input_ref, name, observed_terminal = item["reference"]
                _need(qualifier == alias and name in names)
                index, source = names[name]
                _need(input_ref == self.ref("input_port", self.input_count + index))
                _need(observed_terminal == source["terminal"])
                _need(
                    self.cause(input_ref) == self.cause(use)
                    and self.cause(observed_terminal) == self.cause(producer_ref)
                )
                field, value = source["field"], source["literal"]
                link = {"export": source["canonical"], "terminal": source["terminal"]}
                if field is not None:
                    self.field_uses.append(
                        (field["ordinal"], projection["position"], len(self.bodies))
                    )
            else:
                field, value = None, item["literal"]
                value["origin"] = {
                    k: value[k] for k in ("expression", "leaf", "site", "slot")
                }
                value["origin"].update(export=export, terminal=terminal)
            entry = {
                "place": i,
                "name": label,
                "terminal": terminal,
                "canonical": export,
                "field": field,
                "literal": value,
                "new_value": item.get("literal"),
                "projection": projection,
            }
            output.append(entry)
            if final:
                _need(i < len(self.document["columns"]))
                if field is None:
                    correspondence = {
                        "literal_origin": value["origin"],
                        "expression": expression,
                        "input_port": input_ref,
                        "producer": link,
                        "export": export,
                        "projection": projection,
                        "sql_symbol": i + 1,
                    }
                    logical = {
                        "kind": "builtin",
                        "name": value["tag"],
                        "parameters": value.get("digits"),
                    }
                    representation = self.value_representation(value)
                else:
                    correspondence = {
                        "source": self.description["selector"],
                        "field": field["ordinal"],
                        "source_port": self.ref("source_port", field["ordinal"]),
                        "input_port": input_ref,
                        "export": export,
                        "projection": projection,
                        "sql_symbol": i + 1,
                    }
                    logical, representation = (
                        self.source_type(field),
                        field["representation"],
                    )
                expected = {
                    "ordinal": i,
                    "label": label,
                    "logical_type": logical,
                    "nullable": representation["nullable"],
                    "representation": representation,
                    "correspondence": correspondence,
                }
                # JSON type equality matters: bool is never an ordinal.
                _need(
                    encoded(self.document["columns"][i]) == encoded(expected),
                    "literal/field output correspondence",
                )
        _need(not final or len(output) == len(self.document["columns"]))
        _need(len(output) <= self.limits["columns"])
        self.bodies.append(
            {
                "producer": producer_name,
                "use": use,
                "incoming": incoming,
                "columns": output,
                "width": width,
            }
        )
        self.projection_count += width
        self.input_count += incoming_width
        return output
