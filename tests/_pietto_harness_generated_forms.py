"""Bounded, seeded generation of opened forms with an independent oracle.

The generator writes, for one integer seed and profile, a shape ``Row`` with
an ``id`` key and up to four other fields, two sources ``t`` and ``u`` of it,
and one query ``q`` in one of three forms: a row form over ``t`` (``let``
values, ``where``, ``select``, ``order by``, ``limit``); an aggregate form
over ``t`` (``where``, ``group by``, ``select``, ``order by``, ``limit``); or
a JOIN form that joins ``u`` to ``t`` as ``r`` (INNER, LEFT, RIGHT, CROSS and,
in the broad profile, FULL on ``Int`` equalities) and reads qualified fields
(``where``, ``select``, ``order by``, ``limit``). Expressions are built by the
type they must have, from fields, literals, unary ``-``, ``+ - *``, ``abs``,
``coalesce``, ``lower``, ``upper``, comparisons, ``is None``, ``and`` and
``or``, with ``count``, ``min``, ``max``, ``sum`` and ``avg`` in the aggregate
form. ``BOUNDS`` bounds every size, and a seed always yields the same case.
Its ``depth`` is a recursion budget: under it an expression nests at most
three operators, and a ``where`` four.

Each case renders as a single file for PostgreSQL and for MySQL, and as an
explicit-module project with an emission contract. The broad profile uses
every production above; the forms it writes are opened in both single-file
targets and in PostgreSQL projects. The narrow profile keeps to field
reads, renaming lets, ``is None`` tests, comparisons of non-``Float`` field
reads in ``where`` and JOIN ``on``, ``and`` and ``or`` of those tests,
``count``, ``min`` and ``max`` of ``Int`` or ``Date`` fields, ``avg`` of
``Int`` fields and no FULL JOIN; its forms are also opened in MySQL projects
(docs/capabilities.md). In both, a WHERE after a JOIN holds no built-in call
(docs/language.md), and a JOIN ``on`` equality compares no ``Bool`` or
``Float`` pair; the broad profile compares ``Float`` values in an ``on`` only
inside an ``or`` operand, which PostgreSQL projects admit.

The decimal profile, with its own seeds and digest, holds the exact numbers:
``Decimal`` fields beside ``Int`` ones, whose ``+ - *``, unary ``-``, ``abs``,
``round``, ``coalesce``, ``nullif``, conditional and two-argument ``max`` and
``min`` mix Decimals of several types with Int fields and literals, with
comparisons and ``in`` lists of the same operands. No JOIN form of it computes
a value. Its forms are opened in both single-file targets and in PostgreSQL,
MySQL and DuckDB projects, and its rows keep every value inside its type.

The time profile, with its own seeds and digest too, holds ``Timestamp``,
``Instant`` and ``Date`` fields and the ``Duration`` values between them:
``+ - * /``, unary ``-``, ``abs``, ``seconds`` to ``days``, ``total_seconds``,
``local`` and ``instant`` in UTC, ``coalesce``, ``nullif``, conditionals,
comparisons and ``in`` lists of them, and ``count``, ``min``, ``max``, ``sum``
and ``avg``. No JOIN form of it computes a value. Its forms are opened in both
single-file targets and in projects of all four, and no value leaves its range.
Python itself answers its cases (tests/_pietto_harness_engine_oracle.py).

The oracle restates the result types and nullability of
docs/spec/nullability-propagation-contract-v1.md (WHERE never narrows), of the
JOIN rules of docs/language.md (Single-file JOINs) and of the Decimal types of
docs/language.md (Decimal results). It reads only the case and never imports
pietto; the test owner compares the product's public outputs with it.
"""

from __future__ import annotations

from dataclasses import dataclass
import json
import random
from typing import Any

PROFILES = ("broad", "narrow")
# The registered campaign: these seeds of both profiles, and the digest of
# their cases, which every owner of the generated forms reads from here. A
# generator change registers a new campaign: rerun the oracle rule census of
# tests/test_harness_generated_forms.py and record the new digest with it.
SEEDS = range(40)
CORPUS_SHA256 = "b843282bc9d706bacea67cfcbb9535d9684b84e72d1605bf417739262476ce03"
DECIMAL = "decimal"
DECIMAL_SEEDS = range(120)
DECIMAL_SHA256 = "5dc8973d872f4009b5edd75a0e653f1d9a501a1e1a12ae173fcfd52e6677885d"
TIME = "time"
TIME_SEEDS = range(120)
TIME_SHA256 = "3c12a094fc82e175968b22eea9dc524a7d899d0306a80486a1b51efe55453c46"
FORMS = ("row", "aggregate", "join")
TYPES = ("Int", "Float", "Text", "Bool", "Date")
DECIMALS = ("Decimal(6, 2)", "Decimal(9, 4)", "Decimal(12, 0)")
TIMES = ("Timestamp", "Instant", "Date")
_UTC = ("lit", "Text", '"UTC"')
_LASTING = ("seconds", "minutes", "hours", "days")
# The type of a call that does not have its operands'.
_RETURNS = {
    **dict.fromkeys(_LASTING, "Duration"),
    "total_seconds": "Decimal(18, 6)",
    "local": "Timestamp",
    "instant": "Instant",
}
# Campaign bounds: fields besides id, lets, select items, expression budget,
# GROUP BY keys, aggregates, JOIN `on` conjuncts and the largest LIMIT.
BOUNDS = {
    "fields": 4,
    "lets": 2,
    "items": 4,
    "depth": 2,
    "keys": 2,
    "aggregates": 3,
    "conjuncts": 2,
    "limit": 5,
}
NON_NULL, NULLABLE, UNKNOWN = "non_null", "nullable", "unknown"
_LITERALS = {"Int": ("0", "1", "7"), "Float": ("0.5", "2.0"), "Text": ('"a"', '"Zz"')}
_ORDERED = ("Int", "Float", "Text", "Date", *DECIMALS, "Timestamp", "Instant")
_MIN_MAX = {
    "broad": ("Int", "Float", "Date"),
    "narrow": ("Int", "Date"),
    DECIMAL: ("Int", *DECIMALS),
}
_AVERAGED = {"broad": ("Int", "Float"), "narrow": ("Int",), DECIMAL: ()}
_KEY_TYPES = ("Int", "Text", "Bool", "Date", *DECIMALS, "Timestamp", "Instant")
_JOINS = {
    "broad": ("inner", "left", "right", "full", "cross"),
    "narrow": ("inner", "left", "right", "cross"),
    DECIMAL: ("inner", "left", "right", "cross"),
    TIME: ("inner", "left", "right", "cross"),
}
# PostgreSQL and MySQL (storage, domain) per logical type (docs/project-package.md).
_TEXT_DOMAIN = {"kind": "text", "max_characters": 16, "padding": "NO PAD"}
_INT_DOMAIN = {"kind": "int_range", "min": "-1000", "max": "1000"}
_FLOAT_DOMAIN = {"kind": "finite_float", "format": "binary64"}
_REPRESENTATION = {
    "postgres": {
        "Int": ({"kind": "pg_int8"}, _INT_DOMAIN),
        "Float": ({"kind": "pg_float8"}, _FLOAT_DOMAIN),
        "Text": (
            {"kind": "pg_text"},
            {**_TEXT_DOMAIN, "encoding": "UTF8", "collation": "C"},
        ),
        "Bool": ({"kind": "pg_bool"}, {"kind": "bool01"}),
        "Date": ({"kind": "pg_date"}, {"kind": "date"}),
        "Timestamp": (
            {"kind": "pg_timestamp", "fractional_seconds": 6},
            {"kind": "timestamp"},
        ),
        "Instant": (
            {"kind": "pg_timestamptz", "fractional_seconds": 6},
            {"kind": "instant"},
        ),
        **{
            f"Decimal({p}, {s})": (
                {"kind": "pg_numeric", "precision": p, "scale": s},
                {"kind": "decimal", "precision": p, "scale": s},
            )
            for p, s in ((9, 2), (12, 3))
        },
    },
    "mysql": {
        "Int": ({"kind": "my_bigint"}, _INT_DOMAIN),
        "Float": ({"kind": "my_double"}, _FLOAT_DOMAIN),
        "Text": (
            {"kind": "my_varchar", "length": 16},
            {**_TEXT_DOMAIN, "encoding": "utf8mb4", "collation": "utf8mb4_0900_bin"},
        ),
        "Bool": ({"kind": "my_bool01"}, {"kind": "bool01"}),
        "Date": ({"kind": "my_date"}, {"kind": "date"}),
        "Timestamp": (
            {"kind": "my_datetime", "fractional_seconds": 6},
            {"kind": "timestamp"},
        ),
        "Instant": (
            {"kind": "my_datetime", "fractional_seconds": 6},
            {"kind": "instant"},
        ),
        **{
            f"Decimal({p}, {s})": (
                {"kind": "my_decimal", "precision": p, "scale": s},
                {"kind": "decimal", "precision": p, "scale": s},
            )
            for p, s in ((9, 2), (12, 3))
        },
    },
}
_ENVIRONMENT = {
    "postgres": (("client_encoding", "UTF8"), ("identifier_case", "quoted_exact")),
    "mysql": (
        ("client_encoding", "utf8mb4"),
        ("identifier_case", "lower_case_table_names=0"),
    ),
}
_RELEASE = {"postgres": "18.7", "mysql": "8.4.13"}
CONFIGURATION = 'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n'


@dataclass(frozen=True, slots=True)
class Case:
    seed: int
    profile: str
    form: str
    fields: tuple[tuple[str, str, bool], ...]  # (name, type, nullable), id first
    join: tuple[str, tuple | None] | None  # (kind, on) of the JOIN form
    lets: tuple[tuple[str, tuple], ...]
    where: tuple | None
    keys: tuple[str, ...]  # GROUP BY fields
    items: tuple[tuple[str, tuple], ...]  # (output name, expression)
    order: tuple[tuple[str, bool], ...]  # (key, descending)
    limit: int | None


def generate(seed: int, profile: str) -> Case:
    """The case of ``seed`` in ``profile``: deterministic and bounded."""
    if profile not in (*PROFILES, DECIMAL, TIME):
        raise ValueError(profile)
    rng = random.Random(f"{profile}:{seed}")
    fields = [("id", "Int", False)]
    for i in range(rng.randint(1, BOUNDS["fields"])):
        kinds = TYPES
        if profile == DECIMAL:
            kinds = ("Int", "Bool", *DECIMALS) if i else DECIMALS
        if profile == TIME:
            kinds = ("Int", "Bool", *TIMES) if i else TIMES[:2]
        fields.append((f"f{i}", rng.choice(kinds), rng.random() < 0.5))
    form = rng.choice(FORMS)
    bindings = ("t", "r") if form == "join" else ("",)
    columns = [
        (f"{b}.{name}" if b else name, kind)
        for b in bindings
        for name, kind, _ in fields
    ]
    gen = _Generator(rng, profile, columns)
    join = gen.join() if form == "join" else None
    gen.focus = _reads(join[1]) if join and join[1] else []
    limit = rng.randint(1, BOUNDS["limit"]) if rng.random() < 0.4 else None
    keys: tuple[str, ...] = ()
    lets: tuple[tuple[str, tuple], ...] = ()
    if form == "aggregate":
        candidates = [name for name, kind, _ in fields if kind in _KEY_TYPES]
        keys = tuple(
            rng.sample(candidates, rng.randint(0, min(BOUNDS["keys"], len(candidates))))
        )
        items = [(key, ("field", key)) for key in keys]
        items += [
            (f"a{i}", gen.aggregate())
            for i in range(rng.randint(1, BOUNDS["aggregates"]))
        ]
        order = tuple((key, rng.random() < 0.3) for key in keys if rng.random() < 0.7)
        limit = limit if keys else None
    else:
        if form == "row":
            lets = tuple(
                (f"l{i}", gen.value()) for i in range(rng.randint(0, BOUNDS["lets"]))
            )
            gen.lets = lets
        items, used = [], set()
        for i in range(rng.randint(1, BOUNDS["items"])):
            name, expression = gen.item(i, qualified=form == "join")
            if name not in used:
                used.add(name)
                items.append((name, expression))
        ordered = [
            name
            for name, kind in columns
            if kind in _ORDERED and not name.endswith("id")
        ]
        order = (
            ((rng.choice(ordered), rng.random() < 0.5),)
            if ordered and rng.random() < 0.5
            else ()
        )
        order += ((columns[0][0], rng.random() < 0.3),)
    # A WHERE after a JOIN admits no built-in call yet (docs/language.md).
    where = (
        gen.predicate(BOUNDS["depth"], plain=form == "join")
        if rng.random() < 0.6
        else None
    )
    read = [name for _, expression in items for name in _reads(expression)]
    # Bias toward the rule that WHERE never narrows: test a field the query reads.
    if read and rng.random() < 0.3:
        test = ("isnone", ("field", rng.choice(read)), True)
        where = test if where is None else ("bool", "and", test, where)
    return Case(
        seed,
        profile,
        form,
        tuple(fields),
        join,
        lets,
        where,
        keys,
        tuple(items),
        order,
        limit,
    )


def _reads(expression: tuple) -> list[str]:
    """The fields ``expression`` reads, with repeats, in reading order."""
    if expression[0] == "field":
        return [expression[1]]
    return [
        name
        for part in expression[1:]
        if isinstance(part, tuple)
        for name in _reads(part)
    ]


class _Generator:
    def __init__(
        self, rng: random.Random, profile: str, columns: list[tuple[str, str]]
    ) -> None:
        self.rng, self.profile, self.columns = rng, profile, columns
        self.lets: tuple[tuple[str, tuple], ...] = ()
        self.focus: list[str] = []  # fields a JOIN `on` reads, favoured by select items

    def _of(self, kind: str) -> list[str]:
        return [name for name, column_kind in self.columns if column_kind == kind]

    def _read(self) -> tuple:
        return ("field", self.rng.choice(self.columns)[0])

    def value(self) -> tuple:
        """A let value: any expression in broad, a field read in narrow."""
        if self.profile == "narrow":
            return self._read()
        if self.profile == DECIMAL:
            return self.decimal(BOUNDS["depth"])
        if self.profile == TIME:
            return self.timed(BOUNDS["depth"])
        return self.expression(self.rng.choice(TYPES), BOUNDS["depth"])

    def item(self, index: int, *, qualified: bool) -> tuple[str, tuple]:
        roll = self.rng.random()
        if self.lets and roll < 0.3:
            name = self.rng.choice(self.lets)[0]
            return name, ("let", name)
        if roll < 0.6 or self.profile == "narrow" and roll < 0.85:
            read = (
                ("field", self.rng.choice(self.focus))
                if self.focus and roll < 0.45
                else self._read()
            )
            return (f"o{index}" if qualified else read[1]), read
        if self.profile in (DECIMAL, TIME) and qualified:
            return f"o{index}", self._read()
        if self.profile == DECIMAL:
            exact = self.decimal if self.rng.random() < 0.8 else self.exact
            return f"o{index}", exact(BOUNDS["depth"])
        if self.profile == TIME:
            timed = self.timed if self.rng.random() < 0.8 else self.compared
            return f"o{index}", timed(BOUNDS["depth"])
        if self.profile == "narrow":
            return f"o{index}", ("isnone", self._read(), self.rng.random() < 0.5)
        return f"o{index}", self.expression(self.rng.choice(TYPES), BOUNDS["depth"])

    def expression(self, kind: str, depth: int) -> tuple:
        """A broad expression of type ``kind`` within a recursion budget ``depth``."""
        rng = self.rng
        leaves = [("field", name) for name in self._of(kind)]
        leaves += [("lit", kind, text) for text in _LITERALS.get(kind, ())]
        if kind == "Bool":
            leaves += [("lit", "Bool", "True"), ("lit", "Bool", "False")]
        if kind == "Date" and not leaves:
            kind = "Int"  # no Date field and no Date literal: an Int instead
        if depth == 0 or rng.random() < 0.35 or kind == "Date":
            if leaves:
                return rng.choice(leaves)
            return ("field", self.columns[0][0])
        sub = depth - 1
        if kind in ("Int", "Float"):
            choice = rng.choice(("neg", "arith", "abs", "coalesce"))
            if choice == "neg":
                return ("neg", self.expression(kind, sub))
            if choice == "arith":
                return (
                    "arith",
                    rng.choice("+-*"),
                    self.expression(kind, sub),
                    self.expression(kind, sub),
                )
            if choice == "abs":
                return ("call", "abs", self.expression(kind, sub))
            return (
                "call",
                "coalesce",
                self.expression(kind, sub),
                self.expression(kind, sub),
            )
        if kind == "Text":
            choice = rng.choice(("lower", "upper", "coalesce"))
            if choice == "coalesce":
                return (
                    "call",
                    "coalesce",
                    self.expression("Text", sub),
                    self.expression("Text", sub),
                )
            return ("call", choice, self.expression("Text", sub))
        return self.predicate(depth)

    def _decimals(self) -> list[tuple]:
        return [("field", name) for name, kind in self.columns if kind in DECIMALS]

    def number(self, depth: int) -> tuple:
        """An operand beside a Decimal: an Int literal or field, or a Decimal."""
        roll = self.rng.random()
        if roll < 0.3:
            return ("lit", "Int", self.rng.choice(_LITERALS["Int"]))
        if roll < 0.55:
            return ("field", self.rng.choice(self._of("Int")))
        return self.decimal(depth)

    def decimal(self, depth: int) -> tuple:
        """A Decimal expression within a recursion budget ``depth``."""
        rng = self.rng
        if depth == 0 or rng.random() < 0.15:
            return rng.choice(self._decimals())
        sub = depth - 1
        choice = rng.choice(
            ("neg", "abs", "round", "arith", "arith", "arith", "branch")
        )
        if choice == "neg":
            return ("neg", self.decimal(sub))
        if choice == "abs":
            return ("call", "abs", self.decimal(sub))
        if choice == "round":
            return ("round", self.decimal(sub), rng.choice((0, 1, 5)))
        operands = [self.decimal(sub), self.number(sub)]
        if rng.random() < 0.5:
            operands.reverse()
        if choice == "arith":
            return ("arith", rng.choice("+-*"), *operands)
        choice = rng.choice(("if", "coalesce", "nullif", "max", "min"))
        if choice == "if":
            return ("if", self.exact(0), *operands)
        return ("call", choice, *operands)

    def exact(self, depth: int, *, plain: bool = False) -> tuple:
        """A Bool test of a Decimal beside Ints and other Decimals; ``plain``
        compares field reads only."""
        rng = self.rng
        roll = rng.random()
        if depth > 0 and roll < 0.25:
            tests = (self.exact(depth - 1, plain=plain) for _ in range(2))
            return ("bool", rng.choice(("and", "or")), *tests)
        if roll < 0.4:
            return ("isnone", self._read(), rng.random() < 0.5)
        left = rng.choice(self._decimals())
        operator = rng.choice(("==", "!=", "<", "<=", ">", ">="))
        if plain:
            exact = [("field", name) for name in self._of("Int")] + self._decimals()
            return ("cmp", operator, left, rng.choice(exact))
        if roll < 0.6:
            return ("in", rng.random() < 0.3, left, self.number(0), self.number(0))
        return ("cmp", operator, left, self.number(max(depth - 1, 0)))

    def lasting(self, depth: int) -> tuple:
        """A Duration within a recursion budget ``depth``."""
        rng = self.rng
        roll = rng.random()
        if depth == 0 or roll < 0.2:
            count = ("field", rng.choice(self._of("Int")))
            pairs = [k for k in TIMES if self._of(k)]
            if rng.random() < 0.5:
                name = rng.choice(self._of(rng.choice(pairs)))
                kind = dict(self.columns)[name]
                other = ("field", rng.choice(self._of(kind)))
                return ("arith", "-", ("field", name), other)
            if rng.random() < 0.5:
                count = ("lit", "Int", rng.choice(_LITERALS["Int"]))
            return ("call", rng.choice(_LASTING), count)
        left, sub = self.lasting(depth - 1), depth - 1
        if roll < 0.3:
            return ("neg", left)
        if roll < 0.4:
            return ("call", "abs", left)
        if roll < 0.6:
            return ("arith", rng.choice("+-"), left, self.lasting(sub))
        if roll < 0.8:
            number = ("lit", "Int", rng.choice(("2", "7")))
            return ("arith", rng.choice("*/"), left, number)
        return self._either(left, self.lasting(sub))

    def _either(self, left: tuple, right: tuple) -> tuple:
        """One of two values of a type."""
        choice = self.rng.choice(("if", "coalesce", "nullif"))
        if choice == "if":
            return ("if", self.compared(0), left, right)
        return ("call", choice, left, right)

    def time(self, kind: str, depth: int) -> tuple:
        """A time of type ``kind`` within a recursion budget ``depth``. A Date
        moves by whole days alone."""
        rng = self.rng
        roll, sub = rng.random(), max(depth - 1, 0)
        fields = [("field", name) for name in self._of(kind)]
        if fields and (depth == 0 or roll < 0.3):
            return rng.choice(fields)
        if kind != "Date" and (roll < 0.45 or not fields and depth == 0):
            if kind == "Timestamp":
                source, name = "Instant", "local"
            else:
                source, name = "Timestamp", "instant"
            if self._of(source) or depth:
                return ("call", name, self.time(source, sub), _UTC)
        left = self.time(kind, sub)
        if roll > 0.8:
            return self._either(left, self.time(kind, sub))
        by = ("call", "days", ("lit", "Int", rng.choice(_LITERALS["Int"])))
        by = by if kind == "Date" else self.lasting(0)
        return ("arith", rng.choice("+-"), left, by)

    def timed(self, depth: int) -> tuple:
        """A Duration, its seconds or a time."""
        roll = self.rng.random()
        if roll < 0.35:
            return self.lasting(depth)
        if roll < 0.45:
            return ("call", "total_seconds", self.lasting(depth - 1))
        return self.time(self.rng.choice([k for k in TIMES if self._of(k)]), depth)

    def compared(self, depth: int, *, plain: bool = False) -> tuple:
        """A Bool test of two Durations or two times; ``plain`` compares field
        reads only."""
        rng = self.rng
        roll = rng.random()
        if depth > 0 and roll < 0.25:
            tests = (self.compared(depth - 1, plain=plain) for _ in range(2))
            return ("bool", rng.choice(("and", "or")), *tests)
        if roll < 0.35:
            return ("isnone", self._read(), rng.random() < 0.5)
        kind = rng.choice([k for k in TIMES if self._of(k)])
        operator = rng.choice(("==", "!=", "<", "<=", ">", ">="))
        if plain:
            left, right = (("field", rng.choice(self._of(kind))) for _ in range(2))
            return ("cmp", operator, left, right)
        sub = max(depth - 1, 0)
        if roll < 0.5:
            options = (self.lasting(0) for _ in range(2))
            return ("in", rng.random() < 0.3, self.lasting(sub), *options)
        if roll < 0.75:
            return ("cmp", operator, self.lasting(sub), self.lasting(sub))
        return ("cmp", operator, self.time(kind, sub), self.time(kind, sub))

    def predicate(self, depth: int, *, plain: bool = False) -> tuple:
        """A Bool expression; narrow, or ``plain``, compares field reads only."""
        if self.profile == DECIMAL:
            return self.exact(depth, plain=plain)
        if self.profile == TIME:
            return self.compared(depth, plain=plain)
        rng = self.rng
        roll = rng.random()
        if depth > 0 and roll < 0.25:
            operands = (
                self.predicate(depth - 1, plain=plain),
                self.predicate(depth - 1, plain=plain),
            )
            return ("bool", rng.choice(("and", "or")), *operands)
        if roll < 0.5:
            return ("isnone", self._read(), rng.random() < 0.5)
        kinds = [kind for kind in _ORDERED if self._of(kind)]
        if self.profile == "narrow":
            kinds = [kind for kind in kinds if kind != "Float"]
        kind = rng.choice(kinds)
        left = ("field", rng.choice(self._of(kind)))
        if self.profile == "narrow" or plain:
            right = ("field", rng.choice(self._of(kind)))
        else:
            right = self.expression(kind, max(depth - 1, 0))
        return ("cmp", rng.choice(("==", "!=", "<", "<=", ">", ">=")), left, right)

    def join(self) -> tuple[str, tuple | None]:
        """A JOIN of ``r``: its kind and its ``on`` (None for CROSS)."""
        rng = self.rng
        kind = rng.choice(_JOINS[self.profile])
        if kind == "cross":
            return kind, None
        fields = [
            name.partition(".")[2] for name, _ in self.columns if name.startswith("t.")
        ]
        types = {name.partition(".")[2]: kind for name, kind in self.columns}
        # Project ON equalities: no Bool (docs/language.md) and no Float pair;
        # a FULL JOIN on Int keys only (docs/capabilities.md).
        keyed = ("Int",) if kind == "full" else ("Int", "Text", *DECIMALS, *TIMES)
        equal = [name for name in fields[1:] if types[name] in keyed] or ["id"]
        conjuncts = []
        for _ in range(rng.randint(1, BOUNDS["conjuncts"])):
            roll = rng.random()
            # DuckDB projects join on equalities alone.
            if kind == "full" or roll < 0.6 or self.profile in (DECIMAL, TIME):
                name = rng.choice(equal)
                conjuncts.append(
                    ("cmp", "==", ("field", f"t.{name}"), ("field", f"r.{name}"))
                )
            elif roll < 0.8 or self.profile != "broad":
                conjuncts.append(
                    ("isnone", ("field", f"r.{rng.choice(fields[1:] or fields)}"), True)
                )
            else:
                conjuncts.append(("bool", "or", self.predicate(0), self.predicate(0)))
        on = conjuncts[0]
        for conjunct in conjuncts[1:]:
            on = ("bool", "and", on, conjunct)
        return kind, on

    def aggregate(self) -> tuple:
        if self.profile == TIME:
            # An aggregate takes a field, or fields and numbers under + - *.
            function = self.rng.choice(("count", "min", "max", "sum", "avg"))
            name = self.rng.choice([n for k in TIMES for n in self._of(k)])
            if (
                function == "count"
                or function in ("min", "max")
                and self.rng.random() < 0.5
            ):
                return ("agg", function, ("field", name))
            other = ("field", self.rng.choice(self._of(dict(self.columns)[name])))
            return ("agg", function, ("arith", "-", ("field", name), other))
        names = {kind: self._of(kind) for kind in (*TYPES, *DECIMALS)}
        options: list[tuple] = [("agg", "count", None)]
        options += [("agg", "count", ("field", name)) for name, _ in self.columns]
        for function in ("min", "max"):
            options += [
                ("agg", function, ("field", n))
                for k in _MIN_MAX[self.profile]
                for n in names[k]
            ]
        options += [
            ("agg", "avg", ("field", n))
            for k in _AVERAGED[self.profile]
            for n in names[k]
        ]
        if self.profile == "broad":
            options += [
                ("agg", "sum", ("field", n)) for k in ("Int", "Float") for n in names[k]
            ]
        return self.rng.choice(options)


# ---- the oracle: types and nullability from the case alone ----


def _proved(on: tuple | None) -> set[str]:
    """Fields an INNER JOIN's ``on`` proves non-null: the direct field leaves
    of its top-level ``and`` operands (a Bool field, a comparison's field
    operand, ``field is not None``); ``or`` proves nothing."""
    if on is None:
        return set()
    if on[0] == "bool":
        return _proved(on[2]) | _proved(on[3]) if on[1] == "and" else set()
    if on[0] == "field":
        return {on[1]}
    if on[0] == "cmp":
        return {operand[1] for operand in on[2:] if operand[0] == "field"}
    if on[0] == "isnone" and on[2] and on[1][0] == "field":
        return {on[1][1]}
    return set()


def _column(case: Case, name: str) -> tuple[str, str]:
    binding, _, field = name.rpartition(".")
    _, kind, nullable = next(f for f in case.fields if f[0] == field)
    state = NULLABLE if nullable else NON_NULL
    if case.join is not None:
        join, on = case.join
        extended = {"left": ("r",), "right": ("t",), "full": ("t", "r")}.get(join, ())
        if binding in extended:
            state = NULLABLE
        elif join == "inner" and name in _proved(on):
            state = NON_NULL
    return kind, state


def _digits(case: Case, expression: tuple) -> tuple[int, int]:
    """(integer digits, decimal places) of an exact number: an Int literal has
    the digits it is written with, any other Int 19."""
    kind = typed(case, expression)[0]
    if kind == "Int":
        return (len(expression[2]) if expression[0] == "lit" else 19), 0
    precision, scale = map(int, kind[8:-1].split(","))
    return precision - scale, scale


def _exact(whole: int, scale: int, operands: list[tuple[int, int]]) -> str:
    """The Decimal of ``whole`` integer digits and ``scale`` decimal places, of
    at most 38 digits or those of its widest operand."""
    most = max(38, *(sum(digits) for digits in operands))
    return f"Decimal({min(whole + scale, most)}, {scale})"


def _combined(case: Case, operator: str, operands: tuple) -> str:
    """The type of an operation over ``operands``, one of which may be a Decimal,
    a time or a Duration."""
    kinds = [typed(case, item)[0] for item in operands]
    if operator and "Duration" in kinds:
        return next((kind for kind in kinds if kind in TIMES), "Duration")
    if operator and kinds[0] in TIMES:
        return "Duration"
    if not any(typed(case, item)[0].startswith("Decimal") for item in operands):
        return typed(case, operands[0])[0]
    digits = [_digits(case, item) for item in operands]
    whole, scale = (max(part) for part in zip(*digits, strict=True))
    if operator == "*":
        whole, scale = (sum(part) for part in zip(*digits, strict=True))
    return _exact(whole + (operator in ("+", "-")), scale, digits)


def _joined(case: Case, operands: tuple) -> str:
    """The nullability of an operator over ``operands``."""
    states = {typed(case, operand)[1] for operand in operands}
    return next(state for state in (NULLABLE, UNKNOWN, NON_NULL) if state in states)


def typed(case: Case, expression: tuple) -> tuple[str, str]:
    """(type, nullability) of ``expression`` under the propagation rules."""
    tag = expression[0]
    if tag == "field":
        return _column(case, expression[1])
    if tag == "let":
        return typed(case, dict(case.lets)[expression[1]])
    if tag == "lit":
        return expression[1], NON_NULL
    if tag == "neg":
        return typed(case, expression[1])
    if tag == "arith":
        operands = expression[2:]
        return _combined(case, expression[1], operands), _joined(case, operands)
    if tag == "round":
        whole, scale = _digits(case, expression[1])
        kind = _exact(whole + (expression[2] < scale), expression[2], [(whole, scale)])
        return kind, typed(case, expression[1])[1]
    if tag in ("call", "if", "in"):
        operands = expression[2:]
        states = {typed(case, operand)[1] for operand in operands}
        if expression[1] == "coalesce":
            order = (NON_NULL, UNKNOWN, NULLABLE)
        else:
            order = (NULLABLE, UNKNOWN, NON_NULL)
        state = next(state for state in order if state in states)
        if expression[1] == "nullif":
            first = typed(case, operands[0])[1]
            state = NULLABLE if first == NON_NULL else first
        if tag == "in":
            return "Bool", state
        return _RETURNS.get(expression[1]) or _combined(case, "", operands), state
    if tag in ("cmp", "bool"):
        return "Bool", _joined(case, expression[2:])
    if tag == "isnone":
        return "Bool", NON_NULL
    if tag == "agg":
        if expression[1] == "count":
            return "Int", NON_NULL
        kind = typed(case, expression[2])[0]
        averaged = expression[1] == "avg" and kind != "Duration"
        state = NON_NULL if expression[1] == "sum" else NULLABLE
        return ("Float" if averaged else kind), state
    raise ValueError(tag)


def expected_columns(case: Case) -> tuple[tuple[str, str, str], ...]:
    """The query's (name, type, nullability) columns in select order."""
    return tuple((name, *typed(case, expression)) for name, expression in case.items)


# ---- rendering ----


def _text(expression: tuple) -> str:
    tag = expression[0]
    if tag in ("field", "let"):
        return expression[1]
    if tag == "lit":
        # A number with a dot alone is a Decimal.
        kind, text = expression[1:]
        return f"Float({text})" if kind == "Float" else text
    if tag == "neg":
        return f"-({_text(expression[1])})"
    if tag in ("arith", "cmp", "bool"):
        return f"({_text(expression[2])} {expression[1]} {_text(expression[3])})"
    if tag == "call":
        return f"{expression[1]}({', '.join(_text(a) for a in expression[2:])})"
    if tag == "round":
        return f"round({_text(expression[1])}, {expression[2]})"
    if tag == "if":
        condition, when_true, when_false = map(_text, expression[1:])
        return f"({when_true} if {condition} else {when_false})"
    if tag == "in":
        value, *options = map(_text, expression[2:])
        return f"({value} {'not ' if expression[1] else ''}in ({', '.join(options)}))"
    if tag == "isnone":
        return f"({_text(expression[1])} is {'not ' if expression[2] else ''}None)"
    if tag == "agg":
        return f"{expression[1]}({_text(expression[2]) if expression[2] else ''})"
    raise ValueError(tag)


def stated_order(case: Case) -> tuple[tuple[str, bool], ...]:
    """The case's order; under a LIMIT it ends in one row, as the language asks."""
    ends = case.keys if case.form == "aggregate" else ("r.id",) if case.join else ()
    named = [key for key, _ in case.order]
    rest = tuple((key, False) for key in ends if key not in named)
    return case.order + (rest if case.limit is not None else ())


def module_text(case: Case, target: str) -> str:
    """The case's module; ``t`` and ``u`` read ``target``'s ``app.t`` and ``app.u``."""
    lines = ["shape Row:"]
    lines += [
        f"    {name}: {kind}{' | None' if nullable else ''}"
        for name, kind, nullable in case.fields
    ]
    lines += [
        "    row_key = unique(id)",
        "",
        f'source t: Row = {target}.table("app.t")',
        f'source u: Row = {target}.table("app.u")',
    ]
    lines += ["", "query q:", "    from t"]
    if case.join is not None:
        kind, on = case.join
        lines += [
            "    let r = u",
            f"    {kind} join r" + (f" on {_text(on)}" if on else ""),
        ]
    lines += [f"    let {name} = {_text(expression)}" for name, expression in case.lets]
    if case.where is not None:
        lines.append(f"    where {_text(case.where)}")
    if case.keys:
        lines += ["    group by:"] + [f"        {key}" for key in case.keys]
    lines.append("    select:")
    for name, expression in case.items:
        bare = expression[0] in ("field", "let") and expression[1] == name
        lines.append(
            f"        {name}" if bare else f"        {name} = {_text(expression)}"
        )
    order = stated_order(case)
    if order:
        lines += ["    order by:"] + [
            f"        {key}{' desc' if desc else ''}" for key, desc in order
        ]
    if case.limit is not None:
        lines.append(f"    limit {case.limit}")
    return "\n".join(lines) + "\n"


# The other integer types of MySQL: storage, column type, and the least and the greatest
# value of a contract. PostgreSQL's column is a BIGINT.
NARROW_INTS = {
    "Int8": ("my_tinyint", "TINYINT", -128, 127),
    "Int24": ("my_mediumint", "MEDIUMINT", -(2**23), 2**23 - 1),
    "IntU8": ("my_utinyint", "TINYINT UNSIGNED", 0, 255),
    "IntU16": ("my_usmallint", "SMALLINT UNSIGNED", 0, 65535),
    "IntU24": ("my_umediumint", "MEDIUMINT UNSIGNED", 0, 2**24 - 1),
    "IntU32": ("my_uint", "INT UNSIGNED", 0, 2**32 - 1),
    "IntU64": ("my_ubigint", "BIGINT UNSIGNED", 0, 2**63 - 1),
    "IntYear": ("my_year", "YEAR", 0, 2155),
}


def int_range(kind: str) -> tuple[int, int]:
    """The least and the greatest value of an Int kind."""
    if kind in NARROW_INTS:
        return NARROW_INTS[kind][2:]
    largest = 2 ** (int(kind.removeprefix("Int")) - 1)
    return -largest, largest - 1


def representation(kind: str, target: str) -> tuple[dict, dict]:
    """(storage, domain) of a field kind: a type of the generator, or one of the
    full-width kinds of tests/_pietto_harness_generated_forms_plan.py, ``Int32``,
    ``Int64``, those of ``NARROW_INTS``, ``Text(n)``, ``Folded(n)`` (a Text whose MySQL column compares
    letters without their case), ``Decimal(p, s)`` and ``Timestamp(n)``."""
    if kind in _REPRESENTATION[target]:
        return _REPRESENTATION[target][kind]
    postgres = target == "postgres"
    name, _, listed = kind.rstrip(")").partition("(")
    sizes = [int(size) for size in listed.split(",") if size]
    if name in ("Int32", "Int64", *NARROW_INTS):
        wide = {"Int64": ("pg_int8", "my_bigint"), "Int32": ("pg_int4", "my_int")}
        storage = wide.get(name) or ("pg_int8", NARROW_INTS[name][0])
        least, most = int_range(name)
        domain = {"kind": "int_range", "min": f"{least}", "max": f"{most}"}
        return {"kind": storage[not postgres]}, domain
    if name in ("Text", "Folded"):
        length = sizes[0]
        storage, domain = _REPRESENTATION[target]["Text"]
        if name == "Folded" and not postgres:
            domain = {**domain, "collation": "utf8mb4_0900_ai_ci"}
        sized = {} if postgres else {"length": length}
        return {**storage, **sized}, {**domain, "max_characters": length}
    if name == "Decimal":
        pair = {"precision": sizes[0], "scale": sizes[1]}
        storage = {"kind": "pg_numeric" if postgres else "my_decimal"}
        return {**storage, **pair}, {"kind": "decimal", **pair}
    if name == "Timestamp":
        storage, domain = _REPRESENTATION[target][name]
        return {**storage, "fractional_seconds": sizes[0]}, domain
    raise ValueError(kind)


def contract(case: Case, target: str) -> str:
    """The project's emission contract for ``target`` (canonical JSON)."""
    fields = []
    for ordinal, (name, kind, nullable) in enumerate(case.fields):
        storage, domain = representation(kind, target)
        fields.append(
            {
                "ordinal": ordinal,
                "name": name,
                "column": name,
                "representation": {
                    "storage": storage,
                    "domain": domain,
                    "nullable": nullable,
                },
            }
        )
    environment = (("operator_environment", "builtin_only"),) + _ENVIRONMENT[target]
    document: dict[str, Any] = {
        "format": "pietto.emission-contract.v1",
        "target": {"family": target, "release": _RELEASE[target]},
        "sources": [
            {
                "selector": {"module": "main.pietto", "kind": "source", "name": source},
                "relation": {"namespace": "app", "name": source},
                "scan": "relation_rows",
                "fields": fields,
                "premises": [
                    {"key": key, "scope": "source", "value": True}
                    for key in ("row_domain_matches", "read_only_object")
                ],
            }
            for source in ("t", "u")
        ],
        "environment": [
            {"key": k, "scope": "statement", "value": v} for k, v in environment
        ],
    }
    return json.dumps(document, sort_keys=True, separators=(",", ":"))


def project_files(case: Case, target: str) -> dict[str, str]:
    """An explicit-module project's files: configuration, module and contract."""
    return {
        "pietto.toml": CONFIGURATION,
        "main.pietto": module_text(case, target),
        "contract.json": contract(case, target),
    }
