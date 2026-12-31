"""The replay's reading of the window that finds an asof JOIN's latest rows."""

from __future__ import annotations

from _pietto_sql_emission import _need, encoded
from _pietto_sql_emission_state import _State

TIME_TYPES = {"Date": "DATE", "Timestamp": "DATETIME(6)"}
MYSQL_COLLATE = " COLLATE utf8mb4_0900_bin"
# What opens a test of one field with constants.
TESTS = ("comparison_open", "between_open", "membership_open")
# What ends a PostgreSQL INNER asof JOIN: the window is on the left of a LEFT JOIN there too.
MATCHED = [
    ("asof_match_open", " AND CASE WHEN "),
    ("asof_match_close", " IS NULL THEN 0 ELSE 1 END <> 0"),
]


def spelled_token(token):
    interval, text = token
    return interval["kind"], interval["role"], text, encoded(interval["subject"])


def reads_again(tokens, scope):
    """The tokens of an input as those of its further read, as `scope`."""
    found, copy = [], None
    for token, text in tokens:
        role = token["role"]
        if role == "copy_open":
            copy = token["subject"]
        if copy is None:
            text = scope if role == "join_scope" else text
            role = role.replace("join_", "asof_")
        elif role == "copy_close" and token["subject"] == copy:
            copy = None
        found.append((token["kind"], role, text, encoded(token["subject"])))
    return found


def own_tokens(tokens):
    """The tokens outside each copy of a CTE's SQL, and of a copy the one that opens it."""
    copy = None
    for token in tokens:
        role, subject = token[0]["role"], token[0]["subject"]
        if copy is not None:
            copy = None if role == "copy_close" and subject == copy else copy
            continue
        copy = subject if role == "copy_open" else None
        yield token


def matching_page(own, rest):
    """Resolve the final ordering through its projection to the earlier table."""
    source = {
        own[i + 2][1]: own[i - 2 : i + 1]
        for i, (token, _) in enumerate(own)
        if token["role"] == "join_column"
    }
    projection = {
        rest[i + 2][1]: name
        for i, (token, name) in enumerate(rest)
        if token["role"] in {"carry_column", "value_column"}
    }
    expected = []
    for i, (token, name) in enumerate(rest):
        if token["role"] == "order_column":
            direction, text = rest[i + 1]
            _need(direction["role"] == "order_direction")
            expected.append((direction["subject"], source[projection[name]], text))
    count, value = rest[-1]
    _need(expected and count["role"] == "limit_value" and 1 <= int(value) <= 1000)
    return expected, count["subject"], value


def conjuncts(tokens):
    """The parts of the `and` tree that `tokens` start with."""
    first, _ = tokens[0]
    if not first["role"].endswith("_open"):
        return []
    closes = first["role"].removesuffix("open") + "close", first["subject"]
    end = next(
        i
        for i, (token, _) in enumerate(tokens)
        if (token["role"], token["subject"]) == closes
    )
    operators = {
        text
        for token, text in tokens[:end]
        if token["role"] == "logical_operator" and token["subject"] == first["subject"]
    }
    if first["role"] != "binary_open" or operators != {" AND "}:
        return [tokens[: end + 1]]
    parts = [
        i
        for i, (token, _) in enumerate(tokens[:end])
        if token["role"] == "logical_operator" and token["subject"] == first["subject"]
    ]
    return [part for at in [0, *parts] for part in conjuncts(tokens[at + 1 : end])]


class _Asof(_State):
    def asof_scanned(self, join_ref):
        """Whether only plain scans read an asof JOIN of a PostgreSQL statement: the text after
        its CTE has one SELECT for each later unit and no JOIN. Then OFFSET 0 ends its body, and
        each other one is stored, so that PostgreSQL computes its window once."""
        end = next(
            i
            for i in range(self.cursor, len(self.lexical))
            if self.lexical[i][0]["role"] == "cte_body_close"
            and self.lexical[i][0]["subject"] == join_ref
        )
        rest = self.sql[self.lexical[end][0]["end"] :]
        later = sum(token["role"] == "cte_name" for token, _ in self.lexical[end:])
        return rest.count(b"SELECT ") == later + 1 and b" JOIN " not in rest

    def asof_stored(self, block):
        """Whether AS MATERIALIZED opens the CTE of this block."""
        return (
            self.family == "postgres"
            and any(
                token["role"] == "asof_open" and token["subject"] == block
                for token, _ in self.lexical[self.cursor :]
            )
            and not self.asof_scanned(block)
        )

    def asof_chained(self, name):
        """Whether a CTE reads an asof JOIN, at once or through others. The replay has left the
        latest-row test in the place of each window."""
        bodies = {name: (block, body) for block, name, body, *_ in self.cte_copies}
        pending = [name]
        while pending:
            block, body = bodies[pending.pop()]
            roles = [token["role"] for token, _ in body]
            if block["kind"] == "join" and "exists_open" in roles:
                return True
            pending += [
                text
                for role, (_, text) in zip(roles, body, strict=True)
                if role.endswith("_reference") and text in bodies
            ]
        return False

    def asof_level(self, relation, names):
        """The CTE that `relation` reads: its block, its tokens, its reads of the columns of these
        names, and the side and the relation that they come from. None where it computes one of
        them, takes them from two inputs, is a set or has a limit."""
        bodies = {name: (block, body) for block, name, body, *_ in self.cte_copies}
        copies = {encoded(block): name for name, (block, _) in bodies.items()}
        # A stored relation is `(SELECT * FROM <name> LIMIT ...)`.
        token, name = relation[relation[0][0]["role"] == "shared_open"]
        if token["role"] == "copy_open":
            name = copies[encoded(token["subject"])]
        if token["role"].endswith("namespace"):
            return None
        block, body = bodies[name]
        if block["kind"] not in {"select_block", "join"} and not self.is_first(name):
            return None
        tokens = list(own_tokens(body))
        roles = [token["role"] for token, _ in tokens]
        start = roles.index("from")
        columns = {
            tokens[i][1]: tokens[i - 4 : i - 1]
            for i in range(5, start)
            if roles[i] == "label"
            and roles[i - 5] in {"select", "separator"}
            and [role.rpartition("_")[2] for role in roles[i - 4 : i]]
            == ["scope", "qualifier", "column", "alias"]
        }
        if not columns.keys() >= set(names):
            return None
        reads = [columns[name] for name in names]
        if block["kind"] != "join":
            return block, tokens, reads, 0, tokens[start + 1 :]
        sides = [start + 1, roles.index("join_kind") + 1]
        ends = [roles.index("join_scope", at) for at in sides]
        scopes = {read[0][1] for read in reads}
        if len(scopes) > 1:
            return None
        side = [tokens[end][1] for end in ends].index(*scopes)
        scope = tokens[ends[side]]
        at = next(i for i, token in enumerate(body) if token is scope)
        first = next(i for i, token in enumerate(body) if token is tokens[sides[side]])
        return block, tokens, reads, side, body[first : at + 1]

    def asof_first(self, relation, reads):
        """The first earlier relation of a chain of asof JOINs, and its columns that these reads
        of `relation` carry: the queries and JOINs between copy each of them. The walk ends where
        `asof_level` does, or at the joined source of an asof JOIN."""
        names, found = [read[2][1] for read in reads], None
        while (level := self.asof_level(relation, names)) is not None:
            block, tokens, reads, side, relation = level
            if block["kind"] == "join" and any(
                token["role"] == "exists_open" for token, _ in tokens
            ):
                if side == 1:
                    return found
                found = relation, reads
            names = [read[2][1] for read in reads]
        return found

    def asof_key_tests(self, relation, keys):
        """The comparisons of these reads of `relation` with constants, each with its tokens as
        one of its further read: in a WHERE, or in the ON of an INNER JOIN, that the key comes up
        through."""
        found = []
        for key in keys:
            read, below = key, relation
            while level := self.asof_level(below, [read[2][1]]):
                _, tokens, [read], _, below = level
                roles = [token["role"] for token, _ in tokens]
                inner = (0, " INNER JOIN ") in [
                    (i - roles.index("join_kind"), text)
                    for i, (token, text) in enumerate(tokens)
                    if token["role"] == "join_kind"
                ]
                start = "join_on" if inner else "where"
                if start not in roles:
                    continue
                for test in conjuncts(tokens[roles.index(start) + 1 :]):
                    names = [
                        text for token, text in test if token["kind"] == "identifier"
                    ]
                    kinds = {token["kind"] for token, _ in test}
                    opens = {
                        token["role"] for token, _ in test if "_open" in token["role"]
                    }
                    if (
                        names == [read[0][1], read[2][1]]
                        and kinds == {"identifier", "syntax", "literal"}
                        and opens <= {"anchor_open", *TESTS}
                    ):
                        moved = {
                            f"value_{name}": ({**token, "role": f"value_{name}"}, text)
                            for name, (token, text) in (
                                ("scope", (key[0][0], "e")),
                                ("column", key[2]),
                            )
                        }
                        spelled = []
                        for token, text in test:
                            token, text = moved.get(token["role"], (token, text))
                            spelled.append(spelled_token((token, text)))
                        found.append((test, spelled))
        return found

    def asof_window(self, join_ref):
        """Check the window form token for token, then leave in its place the JOIN with the
        latest-row test that it stands for, which the JOIN and condition grammars read: the
        window's own tokens name every column, scope and expression of that JOIN. The returned
        check compares the types of the earlier relation, once the JOIN has read it."""

        def after(role, at):
            return next(
                i
                for i in range(at, len(self.lexical))
                if self.lexical[i][0]["role"] == role
                and self.lexical[i][0]["subject"] == join_ref
            )

        start = self.cursor
        opened = after("from", start) + 1
        if self.lexical[opened][0]["role"] != "asof_open":
            return None
        at = after("join_kind", opened)
        window, relation = self.lexical[opened:at], self.lexical[at : at + 7]
        kinds = {" LEFT JOIN "} | (
            {" INNER JOIN "} if self.family == "mysql" else set()
        )
        _need(relation[0][1] in kinds, "asof JOIN kind")
        _need(
            [token["role"] for token, _ in relation]
            == ["join_kind", "join_namespace", "join_qualifier", "join_relation"]
            + ["join_alias", "join_scope", "join_on"],
            "the joined relation of an asof JOIN is a source",
        )
        end = at + 7
        right = relation[5][1]
        # PostgreSQL reads the earlier relation's own keys there.
        letter = "e" if self.family == "postgres" else "k"
        # Each authored test, read from the window's row: the keys, then the time.
        tests = []
        while True:
            test = self.lexical[end : end + 9]
            collated = test[3][0]["role"] == "collate_binary"
            if collated:
                _need({test[3][1], test[8][1]} == {MYSQL_COLLATE}, "asof JOIN key mark")
                end += 2
                del test[8], test[3]
            del test[7:]
            time = test[2][0]["role"] == "asof_time"
            role = "asof_time" if time else "asof_key"
            _need(
                [(token["role"], text) for token, text in test]
                == [("asof_scope", right), ("asof_qualifier", "."), (role, test[2][1])]
                + [("asof_operator", " = "), ("asof_scope", "w")]
                + [
                    ("asof_qualifier", "."),
                    (role, "best" if time else f"{letter}{len(tests)}"),
                ],
                "the JOIN back to an asof JOIN's latest rows",
            )
            tests.append((test[3][0]["subject"], test[:3], collated))
            end += 7
            if time:
                break
            _need(self.lexical[end][1] == " AND ", "asof JOIN key")
            # Beside a test with the COLLATE stands the same one without.
            end += 9 if collated else 1
        end += 10
        inner = self.lexical[end][0]["role"] == "asof_match_open"
        end += 5 * inner
        fenced = self.family == "postgres" and self.asof_scanned(join_ref)
        end += fenced
        # The rows of the earlier relation: its columns, then its keys and time as the window
        # reads them, then the relation.
        rows = after("asof_rows", opened) + 1
        keyed = after("asof_separator", rows)
        source = after("asof_from", rows) + 1
        union = after("asof_union", source)
        own, named = self.lexical[rows:keyed], self.lexical[source:union]
        page = None
        if any(token["role"] == "asof_page_open" for token, _ in named):
            _need(self.family == "mysql" and relation[0][1] == " INNER JOIN ")
            _need(named[0][0]["role"] == "join_namespace")
            page = matching_page(own, self.lexical[end:])
            named = named[:5]
        # On PostgreSQL each of these is in a COALESCE, as is the side, which reads no input.
        before = (
            ("asof_either", "COALESCE(")
            if self.family == "postgres"
            else ("asof_separator", ", ")
        )
        reads = [
            self.lexical[i + 1 : i + 4]
            for i in range(keyed, source)
            if (self.lexical[i][0]["role"], self.lexical[i][1]) == before
            and self.lexical[i + 1][1] != "j"
        ]
        _need(len(reads) == len(tests), "asof JOIN keys")
        *keys, (time, earlier, joined, _) = [
            (subject, read, other, collated)
            for (subject, other, collated), read in zip(tests, reads, strict=True)
        ]
        use = next(
            token["subject"]
            for token, text in window
            if token["subject"]["kind"] == "expression_block_use"
        )
        bounded = any(
            token["role"] == "asof_bound_open" and token["subject"] == join_ref
            for token, _ in window
        )
        _need(
            bounded or self.family == "mysql", "a PostgreSQL asof window has its bound"
        )
        # The bound of MySQL's window reads the first relation of a chain of asof JOINs, where
        # MySQL does not store the earlier relation of this one, which it then ends in a LIMIT.
        bound = named, [*(read for _, read, *_ in keys), earlier]
        if named[0][0]["role"] == "shared_open":
            if self.asof_chained(named[1][1]):
                self.row_ctes[named[1][1]]["every_row"] = None
        elif self.family == "mysql":
            bound = self.asof_first(named, bound[1]) or bound
        held = []
        if self.family == "postgres":
            held = self.asof_key_tests(named, [read for _, read, *_ in keys])
        # The further read has the ranges of each such test too, which stand for no value of their
        # own.
        at = next(
            (
                i
                for i in range(opened, end)
                if self.lexical[i][0]["role"] == "asof_where"
            ),
            end,
        )
        for test, _ in held:
            again = self.lexical[at + 1 : at + 1 + len(test)]
            ranges, copied = (
                [
                    item
                    for item in self.enclosures
                    if tokens[0][0]["start"] <= item["start"]
                    and item["end"] <= tokens[-1][0]["end"]
                ]
                for tokens in (test, again)
            )
            _need(
                [(item["role"], item["subject"]) for item in ranges]
                == [(item["role"], item["subject"]) for item in copied],
                "the ranges of a test that a further read has too",
            )
            self.enclosures = [item for item in self.enclosures if item not in copied]
            at += len(test) + 1
        coalesced = "MAX(COALESCE(" in (text for _, text in window)
        bound = (
            (*bound, [spelled for _, spelled in held], coalesced) if bounded else None
        )
        # The JOIN publishes each of those columns under the label that it has in the window.
        labels = [text for token, text in own if token["role"] == "label"]
        moved = {
            "join_column_scope": (1, "asof_scope", "w"),
            "join_column_qualifier": (0, "asof_qualifier", "."),
            "join_column": (-1, "asof_column", None),
        }
        published, names = [], iter(labels)
        for i, (token, text) in enumerate(own):
            role, subject = token["role"], token["subject"]
            if role in moved:
                # Every token of a published field has the subject of the field's port.
                step, role, text = moved[role]
                text, subject = text or next(names), own[i + step][0]["subject"]
            published.append((token["kind"], role, text, encoded(subject)))
        last = start + 1 + len(published)
        _need(
            [spelled_token(token) for token in self.lexical[start + 1 : last]]
            == published,
            "the published columns of an asof JOIN's earlier relation",
        )
        spelled = [spelled_token(token) for token in self.lexical[opened:end]]

        def check(left):
            columns = {
                (c["name"], encoded(c["terminal"])): c["realization"]
                for c in left["columns"]
                if c["realization"] is not None
            }

            def realization(read):
                return columns[read[2][1], encoded(read[2][0]["subject"])]

            def another(read):
                """Whether MySQL compares this Text by another collation than the binary one."""
                key = realization(read)
                return self.family == "mysql" and (
                    key["tag"] == "Text"
                    and key["domain"]["collation"] != "utf8mb4_0900_bin"
                )

            _need(
                all(collated == another(read) for _, read, _, collated in keys),
                "asof JOIN key collation",
            )
            # The rows that MySQL sorts by their position, as they can be larger than its buffer.
            sizes = {"Json": 4 * 65_536, "Bytes": 65_536, "Text": 65_536}
            read = {
                (text, encoded(token["subject"]))
                for token, text in own
                if token["role"] == "join_column"
            }
            carried = [
                c["realization"]
                for c in left["columns"]
                if (c["name"], encoded(c["terminal"])) in read and c["realization"]
            ]
            wide = self.family == "mysql" and 3 * 65_536 < sum(
                sizes.get(value["tag"], 0)
                if value["tag"] == "Json" or "length" not in value["storage"]
                else value["storage"]["length"] * {"Text": 4, "Bytes": 1}[value["tag"]]
                for value in carried
            )
            expected = self.asof_tokens(
                join_ref,
                left["alias"],
                TIME_TYPES[realization(earlier)["tag"]],
                (labels, own, named),
                relation,
                use,
                bound,
                keys,
                (time, earlier, joined),
                wide,
                page,
            )
            if inner:
                _need(self.family == "postgres", "the match test of an asof JOIN")
                port = joined[0][0]["subject"], joined[2][0]["subject"]
                (opened, before), (closed, behind) = MATCHED
                expected += [
                    ("syntax", opened, before, encoded(join_ref)),
                    ("identifier", "asof_scope", right, encoded(port[0])),
                    ("syntax", "asof_qualifier", ".", encoded(join_ref)),
                    ("identifier", "asof_time", joined[2][1], encoded(port[1])),
                    ("syntax", closed, behind, encoded(join_ref)),
                ]
            if fenced:
                expected.append(
                    ("syntax", "asof_fence", " OFFSET 0", encoded(join_ref))
                )
            _need(spelled == expected, "asof JOIN window form")

        tree = self.asof_condition(
            join_ref,
            time,
            keys,
            earlier,
            joined,
            relation[1:4],
            use,
        )
        # Each copy of the relation's SQL holds the same window.
        form = [spelled_token(token) for token in self.lexical[start:end]]
        width, at_kind = end - start, opened - start + len(window)
        for at in range(len(self.lexical) - width, start - 1, -1):
            found = self.lexical[at : at + width]
            if found[0][0]["subject"] == join_ref and form == [
                spelled_token(token) for token in found
            ]:
                self.lexical[at : at + width] = [
                    found[0],
                    *found[rows - start : keyed - start],
                    *found[last - start : opened - start],
                    *found[source - start : source - start + len(named)],
                    (found[at_kind][0], " INNER JOIN " if inner else relation[0][1]),
                    *found[at_kind + 1 : at_kind + 7],
                    *tree,
                ]
        return check

    def asof_tokens(
        self, on, outer, time_type, left, joined, use, bound, keys, time, wide, page
    ):
        """The tokens of the FROM."""
        found = []
        labels, own, named = left
        subject, *time = time

        def put(role, text, subject=on, token="syntax"):
            found.append((token, role, text, encoded(subject)))

        def name(role, text, subject=on):
            put(role, text, subject, "identifier")

        def field(scope, role, read):
            name("asof_scope", scope, read[0][0]["subject"])
            put("asof_qualifier", ".")
            name(role, read[2][1], read[2][0]["subject"])

        def generated(scope, role, text):
            name("asof_scope", scope)
            put("asof_qualifier", ".")
            name(role, text)

        def collate(collated):
            if collated:
                put("collate_binary", MYSQL_COLLATE)

        postgres = self.family == "postgres"

        def keyed(scope, reads):
            for n, read in enumerate(reads):
                field(scope, "asof_key", read)
                if scope != "x" or postgres:
                    put("asof_alias", " AS ")
                    name("asof_key", f"k{n}")
                put("asof_separator", ", ")

        def either(role, read, text):
            """A value of the earlier relation, or on PostgreSQL else of the joined one."""
            put("asof_separator", ", ")
            put("asof_either", "COALESCE(") if postgres else None
            field(outer, role, read)
            if postgres:
                put("asof_either", ", ")
                generated("j", role, text)
                put("asof_either", ")")
            put("asof_alias", " AS ")
            name(role, text)

        def side(scope, read, numbers):
            """The number of a side, from its time, which is equal to itself."""
            put("asof_side_value", "CASE WHEN ")
            field(scope, "asof_time", read)
            put("asof_operator", " = ")
            field(scope, "asof_time", read)
            put("asof_side_value", numbers)

        put("asof_open", "(")
        put("asof_select", "SELECT ")
        for label in labels:
            generated("u", "asof_column", label)
            put("asof_separator", ", ")
        # PostgreSQL's last JOIN reads the earlier relation's own keys.
        letter = "e" if postgres else "k"
        for n in range(len(keys)):
            generated("u", "asof_key", f"{letter}{n}")
            put("asof_separator", ", ")
        generated("u", "asof_time", "t")
        put("asof_separator", ", ")
        generated("u", "asof_side", "side")
        if wide:
            put("asof_separator", ", ")
            generated("u", "asof_column", "wide")
        put("asof_window", ", MAX(")
        generated("u", "asof_time", "rt")
        put("asof_window", ") OVER (")
        for n in range(len(keys)):
            put("asof_window", ", " if n else "PARTITION BY ")
            generated("u", "asof_key", f"k{n}")
        put("asof_window", " ORDER BY " if keys else "ORDER BY ")
        generated("u", "asof_time", "t")
        put("asof_window", ", ")
        generated("u", "asof_side", "side")
        frame = " ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) AS "
        put("asof_window", frame)
        name("asof_time", "best")
        put("asof_rows", " FROM ((SELECT " if page else " FROM (SELECT ")
        found.extend(spelled_token(token) for token in own)
        for n, (_, read, *_) in enumerate(keys):
            if postgres:
                put("asof_separator", ", ")
                field(outer, "asof_key", read)
                put("asof_alias", " AS ")
                name("asof_key", f"e{n}")
            either("asof_key", read, f"k{n}")
        either("asof_time", time[0], "t")
        if postgres:
            put("asof_separator", ", ")
            generated("j", "asof_time", "t")
            put("asof_alias", " AS ")
            name("asof_time", "rt")
            put("asof_separator", ", ")
            put("asof_either", "COALESCE(")
            generated("j", "asof_side", "side")
            put("asof_either", ", 1)")
            put("asof_alias", " AS ")
        else:
            put("asof_null", f", CAST(NULL AS {time_type}) AS ")
            name("asof_time", "rt")
            put("asof_side_value", ", 1 AS ")
        name("asof_side", "side")
        if wide:
            put("asof_wide", ", CAST(NULL AS CHAR(100000)) AS ")
            name("asof_column", "wide")
        put("asof_from", " FROM ")
        found.extend(spelled_token(token) for token in named)
        if page:
            _need(keys and not any(collated for *_, collated in keys))
            put("asof_page_open", " INNER JOIN (SELECT ")
            keyed("y", [read for _, _, read, _ in keys])
            put("asof_bound", "MIN(")
            field("y", "asof_time", time[1])
            put("asof_bound", ") AS ")
            name("asof_time", "lo")
            put("asof_from", " FROM ")
            found.extend(reads_again(joined[1:6], "y"))
            # Each key that an earlier row has, and no other test.
            put("asof_keyed_open", " WHERE EXISTS (SELECT 1 FROM ")
            found.extend(reads_again(named, "e"))
            for n, (_, own, read, _) in enumerate(keys):
                put("asof_and", " AND ") if n else put("asof_where", " WHERE ")
                field("e", "asof_key", own)
                put("asof_operator", " = ")
                field("y", "asof_key", read)
            put("asof_keyed_close", ")")
            for n, (_, _, read, _) in enumerate(keys):
                put("asof_group", ", " if n else " GROUP BY ")
                field("y", "asof_key", read)
            put("asof_bound_close", ") AS ")
            name("asof_scope", "lb")
            put("asof_on", " ON ")
            for n, (_, read, *_) in enumerate(keys):
                field(outer, "asof_key", read)
                put("asof_operator", " = ")
                generated("lb", "asof_key", f"k{n}")
                put("asof_and", " AND ")
            field(outer, "asof_time", time[0])
            put("asof_operator", " >= ")
            generated("lb", "asof_time", "lo")
            order, limit, count = page
            for n, (item, read, direction) in enumerate(order):
                put("asof_order", ", " if n else " ORDER BY ", item)
                name("asof_scope", outer, read[0][0]["subject"])
                put("asof_qualifier", ".", item)
                name("asof_column", read[2][1], read[2][0]["subject"])
                put("asof_direction", direction, item)
            put("asof_limit", " LIMIT ", limit)
            put("asof_count", count, limit, "literal")
            put("asof_page_close", ")")
        if postgres:
            put("asof_union", " FULL JOIN (SELECT ")
        else:
            put("asof_union", " UNION ALL SELECT ")
            put("asof_null", "NULL, " * len(labels))
        keyed("x", [read for _, _, read, _ in keys])
        field("x", "asof_time", time[1])
        if postgres:
            put("asof_alias", " AS ")
            name("asof_time", "t")
            put("asof_separator", ", ")
            side("x", time[1], " THEN 0 ELSE 1 END")
            put("asof_alias", " AS ")
            name("asof_side", "side")
        else:
            put("asof_separator", ", ")
            field("x", "asof_time", time[1])
            put("asof_side_value", ", 0")
            put("asof_wide", ", NULL") if wide else None
        put("asof_from", " FROM ")
        found.extend(reads_again(joined[1:4], "x"))
        put("asof_alias", " AS ", use)
        name("asof_scope", "x", use)
        if bound:
            first, (*reads, last), held, coalesced = bound
            put("asof_bound_open", " INNER JOIN (SELECT ")
            keyed("e", reads)
            put("asof_bound", "MAX(COALESCE(" if coalesced else "MAX(")
            field("e", "asof_time", last)
            put("asof_bound", ")) AS " if coalesced else ") AS ")
            name("asof_time", "hi")
            put("asof_from", " FROM ")
            found.extend(reads_again(first, "e"))
            for n, test in enumerate(held):
                put("asof_and", " AND ") if n else put("asof_where", " WHERE ")
                found.extend(test)
            for n, read in enumerate(reads):
                put("asof_group", ", " if n else " GROUP BY ")
                field("e", "asof_key", read)
            put("asof_bound_close", ") AS ")
            name("asof_scope", "lb")
            put("asof_on", " ON ")
            for n, (_, _, key, collated) in enumerate(keys):
                field("x", "asof_key", key)
                collate(collated)
                put("asof_operator", " = ")
                generated("lb", "asof_key", f"k{n}")
                collate(collated)
                put("asof_and", " AND ")
            field("x", "asof_time", time[1])
            put("asof_operator", " <= ")
            generated("lb", "asof_time", "hi")
        if postgres:
            put("asof_union_close", ") AS ")
            name("asof_scope", "j")
            put("asof_on", " ON ")
            for n, (_, key, *_) in enumerate(keys):
                field(outer, "asof_key", key)
                put("asof_operator", " = ")
                generated("j", "asof_key", f"k{n}")
                put("asof_and", " AND ")
            field(outer, "asof_time", time[0])
            put("asof_operator", " = ")
            generated("j", "asof_time", "t")
            put("asof_and", " AND ")
            side(outer, time[0], " THEN 1 ELSE 0 END")
            put("asof_operator", " = ")
            generated("j", "asof_side", "side")
        put("asof_rows_close", ") AS ")
        name("asof_scope", "u")
        put("asof_close", ") AS ")
        name("asof_scope", "w")
        found.extend(spelled_token(token) for token in joined)
        right = joined[5][1]
        for n, (test, _, key, collated) in enumerate(keys):
            field(right, "asof_key", key)
            collate(collated)
            put("asof_operator", " = ", test)
            generated("w", "asof_key", f"{letter}{n}")
            collate(collated)
            put("asof_and", " AND ")
            if collated:
                generated("w", "asof_key", f"{letter}{n}")
                put("asof_operator", " = ")
                field(right, "asof_key", key)
                put("asof_and", " AND ")
        field(right, "asof_time", time[1])
        put("asof_operator", " = ", subject)
        generated("w", "asof_time", "best")
        put("asof_and", " AND ")
        generated("w", "asof_time", "t")
        put("asof_present", " IS NOT NULL")
        put("asof_where", " WHERE ")
        generated("w", "asof_side", "side")
        put("asof_side_value", " <> 0")
        return found

    def asof_condition(self, join_ref, time, keys, earlier, joined, source, use):
        """`<tests> AND NOT EXISTS (<a later row that passes them>)`, as the generated
        requirements number its expressions; a token without a place has none in the SQL,
        and an expression without a token has the origins of the time test."""
        origins = self.provenance["expression", time["position"]]
        demands = {}
        for item in self.document["requirements"]:
            if item["denominator"] == "generated" and item["kind"] in {
                *("logical", "comparison", "not", "exists", "match_condition"),
            }:
                demands.setdefault(item["kind"], []).append(item)
        operators = {
            item["subject"]["position"]: item["evidence"][0]["operator"]
            for kind in ("logical", "comparison")
            for item in demands[kind]
        }
        found = []

        def put(role, text, position, kind="syntax"):
            subject = (
                position
                if isinstance(position, dict)
                else self.ref("expression", position)
            )
            if subject["kind"] == "expression":
                self.provenance.setdefault(("expression", subject["position"]), origins)
            place = {"kind": kind, "role": role, "subject": subject}
            found.append(({**place, "start": None, "end": None, "origins": []}, text))

        def reference(position, read, again=False):
            scope, column = read[0], read[2]
            alias, port = scope[1], scope[0]["subject"]
            if again:
                alias, port = f"e{use['position']}", column[0]["subject"]
            put("value_scope", alias, port, "identifier")
            put("value_qualifier", ".", position)
            put("value_column", column[1], column[0]["subject"], "identifier")

        def comparison(position, operator, a, b, *, collated=False):
            put("comparison_open", "(", position)
            reference(position + 1, *a)
            if collated:
                put("collate_binary", MYSQL_COLLATE, position)
            put("comparison_operator", f" {operator} ", position)
            reference(position + 2, *b)
            if collated:
                put("collate_binary", MYSQL_COLLATE, position)
            put("comparison_close", ")", position)

        leaves = iter(())

        def node(position):
            """The next expression's tokens, in the order of the positions."""
            nonlocal leaves
            if operators.get(position) == "and":
                put("binary_open", "(", position)
                after = node(position + 1)
                put("logical_operator", " AND ", position)
                after = node(after)
                put("binary_close", ")", position)
                return after
            if position in operators:
                next(leaves)(position)
                return position + 3
            put("not_open", "(NOT ", position)
            test = position + 1
            put("exists_open", "EXISTS (", test)
            put("exists_select", "SELECT ", test)
            put("exists_sentinel", "1", test, "literal")
            put("exists_from", " FROM ", test)
            for token, text in source:
                role = token["role"].replace("join_", "exists_")
                put(role, text, token["subject"], token["kind"])
            put("exists_alias", " AS ", use)
            put("exists_scope", f"e{use['position']}", use, "identifier")
            put("exists_where", " WHERE ", test)
            after = node(test + 1)
            put("exists_close", ")", test)
            put("not_close", ")", position)
            return after

        def keyed(place, own, other, collated):
            return lambda position: (
                _need(place["position"] == position, "asof JOIN key test"),
                comparison(position, "=", (own,), (other,), collated=collated),
            )

        def again(own, other, collated):
            return lambda position: comparison(
                position, "=", (own,), (other, True), collated=collated
            )

        def timed(position):
            _need(position == time["position"], "asof JOIN time test")
            operator = operators[position]
            _need(operator in {">=", "<="}, "asof JOIN time operator")
            sides = ((earlier,), (joined,))
            comparison(
                position, operator, *(sides if operator == ">=" else sides[::-1])
            )

        leaves = iter(
            [
                *(keyed(*key) for key in keys),
                timed,
                *(again(*key[1:]) for key in keys),
                lambda position: comparison(position, ">=", (earlier,), (joined, True)),
                lambda position: comparison(position, ">", (joined, True), (joined,)),
            ]
        )
        # The root is the match condition that opens before the first test.
        root = max(
            item["subject"]["position"]
            for item in demands["match_condition"]
            if item["subject"]["position"] < time["position"]
        )
        node(root)
        _need(next(leaves, None) is None, "asof JOIN condition")
        return found
