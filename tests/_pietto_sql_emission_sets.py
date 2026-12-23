"""The fixed decoder's set family: set operations and their realizations."""

from __future__ import annotations

from _pietto_sql_emission import _need, _pg_float_key, encoded
from _pietto_sql_emission_state import _State


class _Sets(_State):
    def set_states(self, reads):
        """Each operand's nullability at one SET position."""
        # An unpublished computed operand's is its semantic one, never a guess.
        states = tuple(
            r.get("derived")
            if r["realization"]["nullable"] is None
            else r["realization"]["nullable"]
            for r in reads
        )
        _need(None not in states, "SET operand nullability")
        return states

    def set_realization(self, kind, quantifier, reads):
        """Independently derive one SET output's realization from operand reads."""
        tags = {read["realization"]["tag"] for read in reads}
        _need(len(tags) == 1, "SET column logical tags")
        (tag,) = tags
        union_all = (kind, quantifier) == ("union", "all")
        _need(
            tag in {"Int", "Bool", "Text", "Decimal"}
            or (union_all and tag == "Float")
            or (tag == "Float" and all(_pg_float_key(r["realization"]) for r in reads))
            or (kind == "union" and tag == "Timestamp"),
            "SET comparison domain",
        )
        first = reads[0]["realization"]
        storage = first["storage"]
        domain = dict(first["domain"])
        proofs = []
        widths = {
            "pg_int2": 16,
            "pg_int4": 32,
            "pg_int8": 64,
            "my_smallint": 16,
            "my_int": 32,
            "my_bigint": 64,
            "my_signed_int": 64,
        }
        if tag == "Int":
            kinds = {r["realization"]["storage"]["kind"] for r in reads}
            # A MySQL my_signed_int joins SMALLINT, INT or BIGINT operands of
            # one width as itself, whatever the order: MySQL types it BIGINT.
            if "my_signed_int" in kinds and kinds <= {
                "my_signed_int",
                "my_smallint",
                "my_int",
                "my_bigint",
            }:
                kinds.discard("my_signed_int")
                storage = {"kind": "my_signed_int"}
            _need(
                len({widths.get(kind) for kind in kinds}) <= 1
                and all(
                    r["realization"]["domain"]["kind"] == "int_range" for r in reads
                ),
                "SET Int width",
            )
            domain = {
                "kind": "int_range",
                "min": str(min(int(r["realization"]["domain"]["min"]) for r in reads)),
                "max": str(max(int(r["realization"]["domain"]["max"]) for r in reads)),
            }
            proofs = [r["realization"].get("proven_int_range") for r in reads]
        else:
            _need(
                all(r["realization"]["storage"] == storage for r in reads),
                "SET storage",
            )
            if tag == "Text":
                keys = ("encoding", "collation", "padding")
                _need(
                    len(
                        {
                            tuple(r["realization"]["domain"].get(k) for k in keys)
                            for r in reads
                        }
                    )
                    == 1,
                    "SET text domain",
                )
                widths = [
                    r["realization"]["domain"].get("max_characters", 0) for r in reads
                ]
                domain["max_characters"] = (
                    None if None in widths else max(map(int, widths))
                )
            elif tag == "Decimal":
                _need(
                    len(
                        {
                            (
                                r["realization"]["domain"].get("precision"),
                                r["realization"]["domain"].get("scale"),
                            )
                            for r in reads
                        }
                    )
                    == 1,
                    "SET decimal parameters",
                )
            else:
                _need(
                    all(r["realization"]["domain"] == first["domain"] for r in reads),
                    "SET domain",
                )
        states = self.set_states(reads)
        if kind == "except":
            nullable = states[0]
        elif kind == "intersect" and False in states:
            nullable = False
        elif all(state is False for state in states):
            nullable = False
        elif "unknown" in states:
            nullable = "unknown"
        else:
            nullable = True
        result = {
            "tag": tag,
            "storage": storage,
            "nullable": nullable,
            "domain": domain,
        }
        if tag == "Int" and all(type(proof) is tuple for proof in proofs):
            bounds = [
                self.row_interval({"tag": "Int", "proven_int_range": proof})
                for proof in proofs
            ]
            result["proven_int_range"] = (
                min(low for low, _ in bounds),
                max(high for _, high in bounds),
            )
        return result

    def set_select(self, block, final, cte_terminals):
        """One SET unit: explicitly grouped operand SELECTs over complete terminals.

        The operator, quantifier, explicit left-fold grouping, every operand's
        immediate terminal read, the positional column map and the SET-owned
        labels are re-derived from the token order alone; an operand body is
        never inlined and no column is compared independently of its tuple.
        """
        _need(block["kind"] == "set_body", "SET body scope")
        own_table = f"u{len(self.row_ctes)}"

        def derived_columns():
            """The columns of a SELECT from a derived table of the SET."""
            self.take("syntax", "select", "SELECT ", block)
            if self.peek() == "distinct":
                self.take("syntax", "distinct", "DISTINCT ", block)
                distinct[0] = True
            found = []
            while True:
                separator = None
                if found:
                    separator, _ = self.take("syntax", "separator", ", ")
                token, _ = self.take("identifier", "set_derived_scope", own_table)
                subject = token["subject"]
                _need(
                    separator is None or separator["subject"] == subject,
                    "SET derived separator",
                )
                self.take("syntax", "set_derived_qualifier", ".", subject)
                _, name = self.take("identifier", "set_derived_column", None, subject)
                self.take("syntax", "alias", " AS ", subject)
                token, label = self.take("identifier", "label")
                found.append((subject, name, label, token["subject"]))
                if self.peek() != "separator":
                    return found

        def numbered_by(reference):
            """The columns that make rows equal for the number of each, if it has one."""
            if self.peek() != "set_number_open":
                return None
            opening = ", ROW_NUMBER() OVER (PARTITION BY "
            self.take("syntax", "set_number_open", opening, reference)
            found = []
            while True:
                separator = None
                if found:
                    separator, _ = self.take("syntax", "separator", ", ")
                token, scope = self.take("identifier", "set_number_scope")
                subject = token["subject"]
                _need(
                    separator is None or separator["subject"] == subject,
                    "SET number separator",
                )
                self.take("syntax", "set_number_qualifier", ".", subject)
                token, name = self.take("identifier", "set_number_column")
                found.append((subject, scope, name, token["subject"]))
                if self.peek() != "separator":
                    break
            self.take("syntax", "set_number_close", ")", reference)
            return found

        derived, distinct = [], [False]
        if self.peek() == "select":
            derived = derived_columns()
            self.take("syntax", "set_derived_open", " FROM (", block)
        opened = 0
        while self.peek() == "set_fold_open":
            token, _ = self.take("syntax", "set_fold_open", "(")
            _need(token["subject"] == block, "SET fold subject")
            opened += 1
        operands = []
        operator = None

        def operand_select():
            open_token, _ = self.take("syntax", "set_operand_open", "(")
            reference = open_token["subject"]
            _need(reference["kind"] == "set_operand", "SET operand subject kind")
            self.take("syntax", "select", "SELECT ", reference)
            parsed = []
            while True:
                separator = None
                if parsed:
                    separator, _ = self.take("syntax", "separator", ", ")
                subject = self.lexical[self.cursor][0]["subject"]
                as_nullable = self.peek() == "set_nullable_open"
                if as_nullable:
                    self.take("syntax", "set_nullable_open", "IF(TRUE, ", subject)
                _, alias = self.take("identifier", "set_input_scope", None, subject)
                _need(subject["kind"] == "set_input", "SET input subject kind")
                _need(
                    separator is None or separator["subject"] == subject,
                    "SET separator",
                )
                self.take("syntax", "set_input_qualifier", ".", subject)
                column_token, name = self.take("identifier", "set_input_column")
                if as_nullable:
                    self.take("syntax", "set_nullable_close", ", NULL)", subject)
                self.take("syntax", "alias", " AS ", subject)
                label_token, label = self.take("identifier", "label")
                export = label_token["subject"]
                _need(export["kind"] == "export", "SET label export kind")
                parsed.append(
                    {
                        "input": subject,
                        "alias": alias,
                        "name": name,
                        "terminal": column_token["subject"],
                        "export": export,
                        "label": label,
                        "as_nullable": as_nullable,
                    }
                )
                if self.peek() != "separator":
                    break
            numbers = numbered_by(reference)
            self.take("syntax", "from", " FROM ", reference)
            reads = []
            copied = None
            if self.peek() == "set_namespace":
                relation = self.lexical[self.cursor][0]["subject"]
                item, index = self.bind_scan(relation)
                self.take(
                    "identifier",
                    "set_namespace",
                    item["relation"]["namespace"],
                    relation,
                )
                self.take("syntax", "set_qualifier", ".", relation)
                self.take(
                    "identifier", "set_relation", item["relation"]["name"], relation
                )
                _need(self.cause(relation)["path"] == item["selector"]["module"])
                for field in item["fields"]:
                    reads.append(
                        {
                            "name": field["column"],
                            "terminal": self.source_port(relation, field),
                            "source_port": self.source_port(relation, field),
                            "realization": self.row_field_realization(field),
                            "field": field,
                            "literal": None,
                        }
                    )
                scan = {"kind": "scan", "description": item, "index": index}
            else:
                producer = self.lexical[self.cursor][0]["subject"]
                name, copied = self.read_cte("set_reference")
                body = self.row_ctes.get(name)
                _need(
                    body is not None
                    and body["block"] == producer
                    and body["projection"]
                    and not body["final"],
                    "a SET operand reads a complete definition terminal",
                )
                assert body is not None
                reads = list(body["outgoing"])
                scan = {"kind": "named", "body": body}
            alias_token, _ = self.take("syntax", "set_alias", " AS ")
            _need(alias_token["subject"] == reference, "SET alias subject")
            _, alias = self.take("identifier", "set_scope", None, reference)
            _need(alias == f"o{reference['position']}", "SET operand alias spelling")
            if scan["kind"] == "named":
                self.copy_columns(name, copied)
            _need(
                len(parsed) == len(reads)
                and all(
                    item["alias"] == alias
                    and item["name"] == read["name"]
                    and item["terminal"] == read["terminal"]
                    for item, read in zip(parsed, reads, strict=True)
                ),
                "a SET operand carries exactly its producer's terminal columns",
            )
            _need(
                numbers
                in (
                    None,
                    [
                        (item["input"], alias, item["name"], item["terminal"])
                        for item in parsed
                    ],
                ),
                "a SET row number counts the rows equal in every column",
            )
            self.take("syntax", "set_operand_close", ")", reference)
            return {
                "operand": reference,
                "columns": parsed,
                "reads": reads,
                "scan": scan,
                "numbered": numbers is not None,
            }

        operands.append(operand_select())
        closed = 0
        union = None
        while self.peek() == "set_operator":
            token, text = self.take("syntax", "set_operator")
            _need(token["subject"] == block, "SET operator subject")
            _need(operator is None or text == operator, "one operator per SET body")
            operator = text
            if self.peek() == "set_union_open":
                # One number runs through the rows of every operand that is taken away.
                _need(len(operands) == 1, "SET union place")
                self.take("syntax", "set_union_open", "(", block)
                held, distinct[0] = distinct[0], False
                union = derived_columns(), numbered_by(block)
                _need(not distinct[0], "SET numbered union without DISTINCT")
                distinct[0] = held
                self.take("syntax", "set_derived_open", " FROM (", block)
                operands.append(operand_select())
                while self.peek() == "set_union_operator":
                    self.take("syntax", "set_union_operator", " UNION ALL ", block)
                    operands.append(operand_select())
                self.take("syntax", "set_derived_close", ") AS ", block)
                self.take("identifier", "set_derived_alias", own_table, block)
                self.take("syntax", "set_union_close", ")", block)
                break
            operands.append(operand_select())
            if self.peek() == "set_fold_close":
                token, _ = self.take("syntax", "set_fold_close", ")")
                _need(token["subject"] == block, "SET fold close subject")
                closed += 1
        count = len(operands)
        _need(count >= 2 and operator is not None, "a SET body has two operands")
        assert operator is not None
        folds = count - 2 if union is None else 0
        _need(opened == folds and closed == folds, "explicit left-fold grouping")
        limited = False
        if derived:
            self.take("syntax", "set_derived_close", ") AS ", block)
            self.take("identifier", "set_derived_alias", own_table, block)
            limited = self.peek() == "set_derived_limit"
            if limited:
                every_row = " LIMIT 18446744073709551615"
                self.take("syntax", "set_derived_limit", every_row, block)
        spelled = operator.strip().split(" ")
        _need(
            len(spelled) == 2
            and spelled[0] in {"UNION", "INTERSECT", "EXCEPT"}
            and spelled[1] in {"ALL", "DISTINCT"},
            "SET operator spelling",
        )
        kind, quantifier = spelled[0].lower(), spelled[1].lower()
        removing = self.family == "mysql" and kind != "union"
        # MySQL loses duplicates of an INTERSECT ALL or EXCEPT ALL that outgrows its
        # buffer, so DISTINCT compares rows that a number tells from their equals. What
        # several operands take away adds up, so EXCEPT numbers them as one.
        numbered = [item["numbered"] for item in operands]
        if any(numbered):
            _need(removing and quantifier == "distinct", "SET numbered family")
            quantifier = "all"
            alone = kind == "except" and count > 2
            _need(
                (union is not None) == alone
                and numbered == [True] + [not alone] * (count - 1),
                "SET numbered operands",
            )
        else:
            _need(union is None, "SET union without numbers")
            _need(not removing or quantifier == "distinct", "SET ALL without numbers")
        width = len(operands[0]["columns"])
        _need(
            width > 0 and all(len(item["columns"]) == width for item in operands),
            "SET positional arity",
        )
        # A key lookup in MySQL's table of a UNION DISTINCT finds no NULL, so a CTE that may
        # hold one takes the rows of a UNION ALL with SELECT DISTINCT.
        unique = (
            self.family == "mysql"
            and kind == "union"
            and not final
            and any(
                set(self.set_states([item["reads"][i] for item in operands])) != {False}
                for i in range(width)
            )
        )
        if distinct[0]:
            _need(unique and quantifier == "all", "SET DISTINCT of a UNION ALL")
            quantifier = "distinct"
        else:
            _need(not unique or quantifier == "all", "SET UNION DISTINCT with a NULL")
        inner = [item["label"] for item in operands[0]["columns"]]
        exports = [item["export"] for item in operands[0]["columns"]]
        _need(
            all(
                [c["label"] for c in item["columns"]] == inner
                and [c["export"] for c in item["columns"]] == exports
                for item in operands
            ),
            "every operand carries the SET-owned labels",
        )
        positions = [f"c{i}" for i in range(width)]
        _need(final or inner == positions, "SET column labels")
        # The operands of a final numbered set name its columns by position, as its
        # derived table does (MySQL takes labels that differ in case for one name), and
        # the SELECT from that table gives the labels.
        labels = inner
        if final and any(numbered):
            _need(inner == positions, "SET derived positions")
            if len(derived) == width:
                labels = [label for _, _, label, _ in derived]
        terminals = self.result_ports(block, "set", width, cte_terminals)
        column_base = self.row_counts["set_column"]
        self.row_counts["set_column"] += width
        # MySQL keeps the rows that an INTERSECT or EXCEPT removed in its table, where
        # only a full scan skips them: such a CTE copies the kept rows from a derived
        # table, and LIMIT keeps MySQL from merging it into its readers. Numbered rows
        # leave their number there, in a final body too.
        own = [
            (self.ref("set_column", column_base + i), inner[i], labels[i], exports[i])
            for i in range(width)
        ]
        copied = removing and (any(numbered) or not final)
        _need(derived == (own if copied or distinct[0] else []), "SET derived table")
        _need(limited == copied, "SET derived LIMIT")
        _need(
            union
            in (
                None,
                (
                    [(c, name, name, e) for c, name, _, e in own],
                    [(c, own_table, name, c) for c, name, _, _ in own],
                ),
            ),
            "SET numbered union",
        )
        if cte_terminals is not None:
            _need(cte_terminals == terminals, "declared SET terminals")
        naming_key = "naming"
        self.row_generated.append(
            (
                "set_operation",
                block,
                "R22",
                naming_key,
                {
                    "kind": kind,
                    "quantifier": quantifier,
                    "operands": count,
                    "fold": "source_order_left_fold",
                },
            )
        )
        for item in operands:
            self.row_generated.append(
                ("set_operand", item["operand"], "R22", naming_key, None)
            )
            scan = item["scan"]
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
        encoding = [
            i for i in self.statements if self.premises[i]["key"] == "client_encoding"
        ]
        outgoing, columns = [], []
        for position in range(width):
            reads = [item["reads"][position] for item in operands]
            realization = self.set_realization(kind, quantifier, reads)
            # Such a table reads a NULL as 0 or '' where MySQL takes another operand's
            # column for NOT NULL, so each operand's column is nullable or none is.
            needed = removing and set(self.set_states(reads)) != {False}
            _need(
                all(
                    item["columns"][position]["as_nullable"] == needed
                    for item in operands
                ),
                "SET operand nullable read",
            )
            self.row_generated.append(
                (
                    "set_column",
                    self.ref("set_column", column_base + position),
                    "R22",
                    encoding if realization["tag"] == "Text" else [],
                    {
                        "position": position,
                        "tag": realization["tag"],
                        "nullable": realization["nullable"],
                    },
                )
            )
            terminal = terminals[position]
            if final:
                _need(position < len(self.document["columns"]), "published SET columns")
                published = self.document["columns"][position]
                expected = {
                    "ordinal": position,
                    "label": labels[position],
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
                    "correspondence": {
                        "set_origin": {
                            "body": block,
                            "column": self.ref("set_column", column_base + position),
                            "kind": kind,
                            "quantifier": quantifier,
                            "fold": "source_order_left_fold",
                            "operands": [
                                {
                                    "operand": item["operand"],
                                    "input": item["columns"][position]["input"],
                                    "terminal": item["columns"][position]["terminal"],
                                }
                                for item in operands
                            ],
                            "terminal": terminal,
                        },
                        "export": exports[position],
                        "sql_symbol": position + 1,
                    },
                }
                _need(encoded(published) == encoded(expected), "SET output published")
            outgoing.append(
                {
                    "name": f"c{position}",
                    "terminal": terminal,
                    "source_port": None,
                    "realization": realization,
                    "field": None,
                    "literal": None,
                    "origin": None,
                    "helper": False,
                }
            )
            columns.append(
                {
                    "label": labels[position],
                    "export": exports[position],
                    "terminal": terminal,
                    "realization": realization,
                    "field": None,
                    "literal": None,
                    "root": None,
                    "position": position,
                    "origin": None,
                }
            )
        if final:
            _need(len(self.document["columns"]) == width, "published SET columns")
        if (kind, quantifier) != ("union", "all"):
            self.row_generated.append(
                (
                    "set_row_equivalence",
                    block,
                    "R22",
                    [],
                    {
                        "kind": kind,
                        "quantifier": quantifier,
                        "operands": count,
                        "fold": "source_order_left_fold",
                    },
                )
            )
        self.row_generated.append(("read_only_select_bytes", None, "R23", [], None))
        self.result_nodes[0] += 3 + count * (2 + width)
        body = {
            "block": block,
            "columns": columns,
            "outgoing": outgoing,
            "projection": True,
            "final": final,
            "definition": self.next_row_definition(),
            "scan": {"kind": "set"},
            "header": cte_terminals,
            "deferred": [],
            "helpers": 0,
            "set": True,
            "stored": True,
            "union": kind == "union",
        }
        self.row_bodies.append(body)
        return body
