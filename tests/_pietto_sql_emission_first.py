"""The replay's reading of the tests that a statement makes earlier than its query: the stage of the
rows before an asof JOIN, and on MySQL the tests that every branch of an `or` holds."""

from __future__ import annotations

import re

from _pietto_sql_emission import _need, encoded
from _pietto_sql_emission_pushed import one_equality
from _pietto_sql_emission_state import _State


class _First(_State):
    def is_first(self, name):
        """Whether a CTE holds tests of a later stage, whose block and filter its SQL names. Its
        columns are those of the relation that it reads, by their names."""
        return re.fullmatch(r"f(0|[1-9][0-9]*)", name) is not None

    def first_select(self, name, block):
        """`f<n>`: the rows of the left input of the asof JOIN after it that pass some of the
        tests of a filter. The JOIN reads it in place of that input."""
        _need(name not in self.row_ctes, "the names of the stages of first tests")
        _need(block["kind"] == "expression", "a stage has the name of its first test")
        ports = self.cte_terminals[encoded(block)]
        _need(
            bool(ports) and {port["kind"] for port in ports} == {"join_port"},
            "the columns of the first tests",
        )
        self.take("syntax", "cte_body_open", " AS (", block)
        start, range_start = self.cursor, len(self.expected_ranges)
        self.row_scopes.append(("cte_definition", block, "R03", "naming", None))
        self.row_scopes.extend(
            ("terminal_column", port, "R03", "naming", None) for port in ports
        )
        select, _ = self.take("syntax", "select", "SELECT ")
        stage = select["subject"]
        _need(stage["kind"] == "select_block", "the stage of the filter")
        shown = []
        for position, port in enumerate(ports):
            if position:
                self.take("syntax", "separator", ", ", port)
            _, scope = self.take("identifier", "carry_scope")
            self.take("syntax", "carry_qualifier", ".", port)
            _, column = self.take("identifier", "carry_column")
            self.take("syntax", "alias", " AS ", port)
            self.take("identifier", "label", column, port)
            shown.append((scope, column))
        self.take("syntax", "from", " FROM ")
        left = self.join_relation("left")
        self.join_aliases.discard(left["alias"])
        columns = {column["name"]: column for column in left["columns"]}
        _need(
            all(scope == left["alias"] and name in columns for scope, name in shown)
            and len(set(shown)) == len(shown),
            "a stage of first tests shows columns of its relation",
        )
        self.row_generated.append(("stage_use", stage, "R03", "naming", None))
        if left["kind"] == "scan":
            index = left["index"]
            self.row_generated.append(
                ("qualified_scan", None, "R01", ("scan", index), None)
            )
            self.row_generated.extend(
                ("source_representation", None, "R02", ("field", index, at), None)
                for at in (f["ordinal"] for f in left["description"]["fields"])
            )
        self.row_generated.extend(
            ("carry_projection", port, "R05", [], None) for port in ports
        )
        self.row_block[0] = stage
        self.filter_condition(stage, block, left["columns"], left["alias"])
        self.row_generated.append(("read_only_select_bytes", None, "R23", [], None))
        body = {
            "block": block,
            "projection": True,
            "outgoing": [columns[name] for _, name in shown],
            "places": [
                None if column is None else column["name"]
                for column in self.all_columns(left)
            ],
        }
        self.every_row(block, body)
        self.cte_copies.append(
            (
                block,
                name,
                self.lexical[start : self.cursor],
                self.expected_ranges[range_start:],
                [],
            )
        )
        self.take("syntax", "cte_body_close", ")", block)
        return body

    def filter_condition(self, block, first, incoming, alias):
        """The tests of a filter that stand in this stage; the others stand in another one."""
        token, _ = self.take("syntax", "where", " WHERE ")
        predicate = token["subject"]
        _need(predicate["kind"] == "filter", "filter root kind")
        environment = [
            i
            for i in self.statements
            if self.premises[i]["key"] == "operator_environment"
        ]
        self.row_generated.append(
            ("predicate_root", predicate, "R06", environment, None)
        )
        self.capture_frames.append({"alias": alias, "incoming": incoming})
        # The ports are those of the filter's own stage, which reads them from the JOIN.
        reads, self.row_port_reads = self.row_port_reads, {}
        parsed = self.condition_parse(block, place="once")
        if predicate not in self.row_filters:
            self.row_filters.append(predicate)
        root = self.row_resolve(parsed, incoming, alias, predicate)
        test = parsed
        while test["kind"] == "logical" and test["expression"] != first:
            test = test["operands"][0]
        _need(test["expression"] == first, "a stage has the name of its first test")
        self.row_port_reads = reads
        self.capture_frames.pop()
        _need(
            root["tag"] == "Bool" and root["domain"]["kind"] == "bool01",
            "predicate root is not a Boolean value",
        )

    def shares_tests(self):
        """Whether an `or` begins here under an `and` with tests that its branches share. The
        `and` is one of a branch."""
        if self.family != "mysql" or self.peek() != "binary_open":
            return False
        own = self.lexical[self.cursor][0]["subject"]
        depth = self.shared_depth(own)
        for i in range(self.cursor, len(self.lexical) - 1):
            token, following = self.lexical[i][0], self.lexical[i + 1][0]
            if token["role"] == "logical_operator" and token["subject"] == own:
                depth -= 1
            if not depth:
                whole = following["subject"]
                # The parts of an `any(...)` have its place, and an operation comes before its parts.
                return (
                    following["role"] == "binary_open"
                    and whole["kind"] == own["kind"]
                    and whole["position"] < own["position"]
                    and self.within(self.cause(own), self.cause(whole))
                )
        return False

    def shared_depth(self, own):
        depth = 0
        while (
            self.lexical[self.cursor + depth][0]["role"] == "binary_open"
            and self.lexical[self.cursor + depth][0]["subject"] == own
        ):
            depth += 1
        return depth

    def shared_tests(self, block, port_kind):
        """`((a AND b) AND (... OR ...))`: a and b stand in each branch, word for word, so the
        first branch writes the same expressions again."""
        own = self.lexical[self.cursor][0]["subject"]
        starts = [
            self.take("syntax", "binary_open", "(", own)[0]["start"]
            for _ in range(self.shared_depth(own))
        ]
        node, words, again = None, [], self.rereader()

        def under(node, operand):
            closed, _ = self.take("syntax", "binary_close", ")", own)
            self.expected_ranges.append(("binary", own, starts.pop(), closed["end"]))
            return {
                "kind": "logical",
                "expression": own,
                "operator": " AND ",
                "operands": [node, operand],
                "widened": False,
                "null_casts": [False, False],
                "casts": [None, None],
                "shared": True,
            }

        for _ in list(starts):
            begin = self.lexical[self.cursor][0]["start"]
            operand = again(lambda: self.row_parse(block, port_kind))
            words.append(self.sql[begin : self.lexical[self.cursor - 1][0]["end"]])
            node = operand if node is None else under(node, operand)
            self.take("syntax", "logical_operator", " AND ", own)
        begin = self.lexical[self.cursor][0]["start"]
        whole = self.row_parse(block, port_kind)
        text = one_equality(
            self.sql[begin : self.lexical[self.cursor - 1][0]["end"]].decode()
        )
        branches = 1 + self.branches(whole)
        _need(
            branches > 1
            and all(
                text.count(one_equality(word.decode())) >= branches for word in words
            ),
            "each branch holds the tests beside its `or`",
        )
        return under(node, whole)

    def branches(self, node):
        """How often ` OR ` joins the operands of a chain."""
        if node["kind"] != "logical" or node["operator"] != " OR ":
            return 0
        return 1 + sum(self.branches(operand) for operand in node["operands"])
