"""The fixed decoder's exact Decimal fractions: the types and the SQL of a quotient, a remainder,
an average and a `round` that takes one with it, restated here for PostgreSQL and MySQL."""

from __future__ import annotations

import re
from typing import Any

from _pietto_sql_emission import _need, encoded
from _pietto_sql_emission_parameters import _fixed_payload
from _pietto_sql_emission_state import _State

HALF_AWAY = "half_away_from_zero"
_DIRECTED = {"away_from_zero", "floor", "ceiling"}
_MYSQL_RAISE = "CAST(9223372036854775807 AS SIGNED) + CAST(2 AS SIGNED)"


def _power(exponent):
    """10^exponent as a literal, which no target divides by."""
    return "1" + "0" * exponent if exponent >= 0 else "0." + "0" * (-exponent - 1) + "1"


# An integer that a quotient reads as a decimal.
_CASTS = re.compile(
    "CAST\\((\0[0-9]+\0) AS (?:pg_catalog\\.numeric|DECIMAL\\(19, 0\\))\\)"
)


# The sum of a column that carries an average: after its mark, with the digits that MySQL writes.
_SUM_READ = r"(?:\[1\]|, _utf8mb4'\$\[0\]' RETURNING DECIMAL\(([0-9]+),([0-9]+)\))"


def _written_places(text):
    """The places at which one recipe rounds."""
    text = text.removesuffix(" END")
    if found := re.search(r", (-?[0-9]+)\)$", text):
        return int(found[1])
    if found := re.search(r" \* (?:0\.(0*1)|1(0+))$", text):
        return len(found[1]) if found[1] else -len(found[2])
    return 0


def _words(*digits):
    """The words that MySQL takes for some digits before or after the point."""
    return sum(-(-max(count, 0) // 9) for count in digits)


def can_be_none(value):
    """`+`, `-`, `*` and signs give None only for an operand that is."""
    return value["nullable"] is not False and not value.get("certain")


def _mark(value):
    return f"\0{value}\0"


def _written(value):
    return _mark(value["root"]["position"])


def _carried(family, column, averaged):
    """The sum and the count of averaged values in the one column that holds both."""
    if family == "postgres":
        return f"{column}[1]", f"{column}[2]"
    precision, scale = averaged
    parts = ("$[0]", f"DECIMAL({precision + 19},{scale})"), ("$[1]", "SIGNED")
    return tuple(
        f"JSON_VALUE({column}, _utf8mb4'{path}' RETURNING {carrier} ERROR ON ERROR)"
        for path, carrier in parts
    )


class _Fractions(_State):
    def recipe_parse(self, block, port_kind, original):
        """One recipe: its text with a mark for each value, and its values by expression. A
        value that stands again is seen again."""
        unseen, unsited = set(self.seen_expressions), set(self.seen_sites)
        text, values, sites, seen = "", {}, {}, {}
        while self.peek() not in {
            "decimal_cast_close",
            "decimal_guard_close",
        }:
            # An average that a column carries has a text of its own.
            own = self.lexical[self.cursor][0]["subject"] == original
            if own and self.peek() == "decimal_recipe_text":
                text += self.take("syntax", "decimal_recipe_text")[1]
                continue
            nodes = self.scalar_nodes
            node = self.row_parse(block, port_kind)
            key = self.node_expression(node)["position"]
            _need(
                encoded(values.setdefault(key, node)) == encoded(node), "recipe value"
            )
            self.scalar_nodes = nodes if key in seen else self.scalar_nodes
            seen[key] = self.seen_expressions - unseen
            for site in set(self.seen_sites) - unsited:
                sites[site] = self.seen_sites.pop(site)
            self.seen_expressions.intersection_update(unseen)
            text += _mark(key)
        for positions in seen.values():
            _need(not positions & self.seen_expressions, "shared recipe expression")
            self.seen_expressions.update(positions)
        self.seen_sites.update(sites)
        node = self.recipe_tree(original, text, values, seen)
        self.scalar_nodes += 1
        return {**node, "unwritten": False, "recipe": text}

    def recipe_tree(self, original, text, values, seen):
        """The operation that one recipe writes. An operation or an argument that a `round` takes
        with it has no token, so its evidence and its place among the expressions name it: the
        operands of each operation follow it."""

        def constant(position):
            """A literal argument of `round`."""
            at, signs = position, []
            while at in self.unary_evidence:
                signs.append((self.ref("expression", at), self.unary_evidence[at]))
                at += 1
            evidence = self.literal_evidence.get(at)
            if evidence is None or ("expression", position) in self.provenance:
                return None
            tag, leaf = evidence["tag"], self.ref("expression", at)
            payload: Any = _fixed_payload(tag, evidence["value"])
            for _, sign in signs:
                payload = -payload if sign["operator"] == "-" else payload
            requirements = [("unary", reference, tag) for reference, _ in signs]
            value = {
                "tag": tag,
                "civil": None,
                "value": payload,
                "expression": self.ref("expression", position),
                "leaf": leaf,
                "requirements": [
                    *requirements,
                    ("type_anchor", leaf, tag),
                    ("literal", leaf, tag),
                ],
            }
            return {"kind": "constant", "value": value}, at + 1

        def operations(position):
            """Each reading of the operation at one expression, and the expression after it:
            the evidence of a sign and of a `+` or `-` is the same."""
            if position in values:
                yield values[position], max(seen[position]) + 1
                return
            operator = self.operator_evidence.get(position)
            if operator is None:
                return
            node = {
                "expression": self.ref("expression", position),
                "unwritten": True,
                "null_casts": [False, False],
            }
            for left, after in operations(position + 1):
                for right, end in operations(after):
                    yield (
                        {
                            **node,
                            "kind": "arithmetic",
                            "operator": f" {operator} ",
                            "operands": [left, right],
                        },
                        end,
                    )
                if operator in {"+", "-"}:
                    yield (
                        {
                            **node,
                            "kind": "sign",
                            "operator": operator,
                            "opening": f"({operator}",
                            "operands": [left],
                        },
                        after,
                    )

        def parsed(node):
            """One reading, as far as its SQL needs no type."""
            if node["kind"] in {"arithmetic", "sign"} and node.get("unwritten"):
                operands = [parsed(operand) for operand in node["operands"]]
                return {"fraction": self.fraction_of(node, operands)}
            root = self.node_expression(node)
            carried = re.search(f"{_mark(root['position'])}{_SUM_READ}", text)
            if carried is None:
                return {"root": root}
            digits = int(carried[1] or 19) - 19, int(carried[2] or 0)
            return {"root": root, "averaged": digits}

        def written(node):
            """Whether the dividend and the values of one reading are those of the text."""
            try:
                fraction = self.fraction_of({"kind": "scalar_call"}, [parsed(node)])
            except ValueError:
                return False
            top, bottom = self.dividend(fraction, _written)
            bare = _CASTS.sub(r"\1", text)
            read = set(re.findall("\0([0-9]+)\0", f"{top}{bottom}"))
            return top in bare and read == {str(key) for key in values}

        position = original["position"]
        self.seen_expressions.add(position)
        if position in self.operator_evidence:
            readings = list(operations(position))
            _need(len(readings) == 1, "one reading of a quotient")
            return readings[0][0]
        readings = [item for item in operations(position + 1) if written(item[0])]
        _need(len(readings) == 1, "one reading of a rounded value")
        (value, after), operands = readings[0], []
        places = _written_places(text)
        while (found := constant(after)) is not None and len(operands) < 2:
            if not operands and found[0]["value"]["value"] != places:
                break
            if operands and found[0]["value"]["tag"] != "Text":
                break
            operands.append(found[0])
            after = found[1]
        self.seen_expressions.update(range(position, after))
        return {
            "kind": "scalar_call",
            "name": "round",
            "expression": original,
            "operands": [value, *operands],
        }

    def mean_parse(self, subject, opening, argument, rest):
        """An average of Decimals: the text around its SUM and its COUNT over one argument."""
        text, held = "", []
        while self.peek() in {
            "decimal_recipe_text",
            "aggregate_parts_open",
            "aggregate_parts_close",
            opening,
        }:
            role = self.peek()
            _, spelling = self.take("syntax", role, subject=subject)
            text += spelling if role != opening else _mark(spelling)
            if role != opening:
                continue
            for read in (argument, rest):
                at, ranges = self.cursor, len(self.expected_ranges)
                if len(held) < 2:
                    value = read()
                    held.append(
                        (
                            value,
                            self.lexical[at : self.cursor],
                            self.expected_ranges[ranges:],
                        )
                    )
                else:
                    self.repeated_tokens(*held[read is rest][1:])
        _need(len(held) == 2, "an average without a value")
        return text, held[0][0], held[1][0]

    def decimal_result(self, whole, scale, values, nullable):
        """A Decimal of `whole` integer digits and `scale` places over the digits of
        `values`: 38 digits, or the most that one of them has."""
        most = max([38, *(precision for precision, _ in values)])
        precision = max(whole + scale, 1)
        _need(
            scale <= most and (self.family == "postgres" or scale <= 30),
            "Decimal result scale",
        )
        digits = {"precision": min(precision, most), "scale": scale}
        kind = "pg_numeric" if self.family == "postgres" else "my_decimal"
        return {
            "tag": "Decimal",
            "storage": {"kind": kind, **digits},
            "nullable": nullable,
            "domain": {"kind": "decimal", **digits},
            "checked_decimal": precision > most,
        }

    def decimal_cast(self, result):
        precision, scale = self.decimal_digits(result)
        if self.family == "mysql":
            return f" AS DECIMAL({precision},{scale}))"
        return f" AS pg_catalog.numeric({precision}, {scale}))"

    def fraction_of(self, node, operands):
        """One operation as a quotient or an average and what is done with it: None where it
        holds neither outside the values that are rounded where they stand."""
        if node["kind"] == "scalar_call":
            value = operands[0]
            if value.get("averaged"):
                return ("average", value), []
            return value.get("fraction") or (("value", value), [])
        operator = node["operator"].strip()
        if operator == "/":
            return ("quotient", *operands), []
        held = [
            ((("average", item), []) if item.get("averaged") else item.get("fraction"))
            for item in operands
        ]
        (at, (core, steps)), *more = [
            (at, fraction) for at, fraction in enumerate(held) if fraction is not None
        ]
        _need(not more, "one quotient in a rounded value")
        if node["kind"] == "sign":
            return core, [*steps, ("negated", None)] if operator == "-" else steps
        step = "from" if operator == "-" and at == 1 else operator
        return core, [*steps, (step, operands[1 - at])]

    def fraction_result(self, fraction, places, mode, nullable):
        """T7, T9 and R: the type of one fraction that is rounded once."""
        (kind, *values), steps = fraction
        if kind == "average" and "averaged" in values[0]:
            digits = [values[0]["averaged"]]
        else:
            digits = [self.decimal_digits(value) for value in values]
        whole, finer = digits[0][0] - digits[0][1], digits[0][1]
        if kind == "quotient":
            whole, finer = whole + digits[1][1], finer - digits[1][1]
        if places is None:
            places = max(12, *(scale for _, scale in digits))
        for step, value in steps:
            if value is None:
                continue
            precision, scale = self.decimal_digits(value)
            digits.append((precision, scale))
            if step == "*":
                whole, finer = whole + precision - scale, finer + scale
            else:
                whole, finer = max(whole, precision - scale) + 1, max(finer, scale)
        whole = max(whole, -places) if mode in _DIRECTED else whole
        self.fraction_words(kind, digits, steps, places, mode)
        return self.decimal_result(
            whole + (places < finer), max(places, 0), digits, nullable
        ), places

    def fraction_words(self, kind, digits, steps, places, mode):
        """What MySQL computes exactly: nine words of nine digits and 30 places."""
        cut = mode in {HALF_AWAY, "toward_zero"}
        if self.family != "mysql" or cut and kind == "value":
            return
        most, scales = [0], [places]

        def words(*parts):
            most.append(_words(*parts))

        def product(left, right):
            words(left[0] + 1, right[0] + 1, left[1], right[1])
            scales.append(left[1] + right[1])
            return left[0] + right[0], left[1] + right[1]

        def total(value):
            words(value[0] + 1, value[1])
            scales.append(value[1])

        read = [(precision - scale, scale) for precision, scale in digits]
        n, d = read[0], (1, 0)
        if kind == "quotient":
            d = read[1]
        elif kind == "average":
            n, d = (n[0] + 19, n[1]), (19, 0)
        whole, later = n[0] + d[1], iter(read[2 if kind == "quotient" else 1 :])
        for step, value in steps:
            if value is None:
                continue
            by = next(later)
            if step == "*":
                whole, n = whole + by[0], product(n, by)
                continue
            over = product(by, d)
            whole, n = (
                max(whole, by[0]) + 1,
                (max(n[0], over[0]) + 1, max(n[1], over[1])),
            )
            total(n)
        if cut:
            total(n)
            words(n[0] + 1, max(n[1], places + 1))
            words(whole, places + 1)
        else:
            n = product(n, (max(places, 0) + 1, 0))
            d = product(d, (max(-places, 0) + 1, 0))
            total((max(n[0], d[0]), max(n[1], d[1])))
            product(
                (whole + max(places, 0) + 1, 0), (max(-places, 0) + 1, max(places, 0))
            )
        _need(max(most) <= 9 and max(scales) <= 30, "MySQL Decimal words")

    def zero_divisor(self, fraction):
        """Whether the divisor of one fraction can be zero, as no written number can."""
        (kind, *values), _ = fraction
        literal = values[-1].get("value") or values[-1].get("literal")
        return kind == "quotient" and not (literal and literal.get("value"))

    def dividend(self, fraction, decimal):
        """The dividend of one fraction with its steps taken, and its divisor. MySQL's count of an
        average is an integer, so what multiplies it is none."""
        (kind, *values), steps = fraction
        bottom = None
        factor = decimal if (kind, self.family) == ("average", "mysql") else _written
        if kind == "average":
            top, bottom = (
                _carried(self.family, _written(values[0]), values[0]["averaged"])
                if "averaged" in values[0]
                else (_mark("SUM("), _mark("COUNT("))
            )
        else:
            top = decimal(values[0])
            bottom = decimal(values[1]) if kind == "quotient" else None
        for step, value in steps:
            if step == "negated":
                top = f"(-{top})"
            elif step == "*":
                top = f"({top} * {_written(value)})"
            else:
                over = f"{factor(value)} * {bottom}" if bottom else _written(value)
                top = (
                    f"({over} - {top})" if step == "from" else f"({top} {step} {over})"
                )
        return top, bottom

    def fraction_text(self, fraction, places, mode):
        """The SQL of one fraction that is rounded once at `places`."""
        (_, *values), steps = fraction
        mysql = self.family == "mysql"

        def decimal(value):
            carrier = "DECIMAL(19, 0)" if mysql else "pg_catalog.numeric"
            text = _written(value)
            return f"CAST({text} AS {carrier})" if value["tag"] == "Int" else text

        top, bottom = self.dividend(fraction, decimal)
        cut = {HALF_AWAY: "ROUND", "toward_zero": "TRUNCATE"}.get(mode)
        if cut and not mysql:
            cut = {"ROUND": "round", "TRUNCATE": "trunc"}[cut]
        if cut and (mysql or not bottom):
            if bottom and places >= 0:
                top = f"({top} + 0.{'0' * (places + 1)})"
            text = f"{cut}({top}{f' / {bottom}' if bottom else ''}, {places})"
        else:
            if mysql and fraction[0][0] == "average" and places < -8:
                bottom = f"CAST({bottom} AS DECIMAL(19, 0))"
            text = self.stepped(top, bottom or "1", places, mode)
        if not mysql or not self.zero_divisor(fraction):
            return text
        known = "".join(
            f"{_written(value)} IS NOT NULL AND "
            for value in [values[0], *(value for _, value in steps if value)]
            if can_be_none(value)
        )
        zero = f"{known}{_written(values[1])} = 0"
        return f"CASE WHEN {zero} THEN {_MYSQL_RAISE} ELSE {text} END"

    def stepped(self, top, bottom, places, mode):
        """A fraction rounded from its cut quotient and what remains."""
        mysql = self.family == "mysql"
        kept = places + (mode == HALF_AWAY)
        n = f"({top} * {_power(kept)})" if kept > 0 else top
        d = f"({bottom} * {_power(-kept)})" if kept < 0 else bottom
        rest = f"{'MOD' if mysql else 'mod'}({n}, {d})"
        cut = f"FLOOR(({n} - {rest}) / {d})" if mysql else f"div({n}, {d})"

        def unit(count, at):
            return f"{count} * {_power(-at)}" if at else count

        if mode == HALF_AWAY:
            return f"round({unit(cut, kept)}, {places})"
        size = "ABS" if mysql else "abs"
        same = f"({top} < 0) = ({bottom} < 0)"
        away = f"(CASE WHEN {same} THEN 1 ELSE -1 END)"
        half = f"{size}({rest}) {{}} {size}({d}) - {size}({rest})"
        odd = f"{'MOD' if mysql else 'mod'}({cut}, 2) <> 0"
        when = {
            "toward_zero": None,
            "half_even": (
                f"{half.format('>')} OR ({half.format('=')} AND {odd})",
                away,
            ),
            "away_from_zero": (f"{rest} <> 0", away),
            "floor": (f"{rest} <> 0 AND NOT {same}", "-1"),
            "ceiling": (f"{rest} <> 0 AND {same}", "1"),
        }[mode]
        if when is not None:
            cut = f"{cut} + CASE WHEN {when[0]} THEN {when[1]} ELSE 0 END"
        return unit(f"({cut})", places)

    def average(self, argument, text):
        """T9: the average of one Decimal argument, whose SQL is `text`."""
        value = {key: argument[key] for key in ("tag", "storage", "domain")}
        value["nullable"] = True
        fraction = ("average", value), []
        result, places = self.fraction_result(fraction, None, HALF_AWAY, True)
        parts = f"{_mark('SUM(')}, {_mark('COUNT(')}"
        if text == (
            f"ARRAY[{parts}]" if self.family == "postgres" else f"JSON_ARRAY({parts})"
        ):
            return {**result, "averaged": self.decimal_digits(value)}
        written = self.fraction_text(fraction, places, HALF_AWAY)
        _need(text == f"CAST({written}{self.decimal_cast(result)}", "average SQL")
        return result

    def remainder(self, node, operands, nullable):
        """T8: the remainder of an exact quotient, with the sign of the dividend."""
        digits = [self.decimal_digits(value) for value in operands]
        scale = max(scale for _, scale in digits)
        whole = min(precision - scale for precision, scale in digits)
        result = self.decimal_result(whole, scale, digits, nullable)
        left, right = (_mark(value["root"]["position"]) for value in operands)
        zero = self.zero_divisor((("quotient", *operands), []))
        text = f"mod({left}, {right})"
        if self.family == "mysql":
            widest = max(precision - scale for precision, scale in digits)
            _need(_words(widest + 1, scale) <= 9, "MySQL Decimal words")
            text = f"MOD({left}, {right})"
            if zero:
                known = f"{left} IS NOT NULL AND " if can_be_none(operands[0]) else ""
                raised = f"CASE WHEN {known}{right} = 0 THEN {_MYSQL_RAISE}"
                text = f"{raised} ELSE {text} END"
        _need(node.get("recipe") == text, "Decimal remainder SQL")
        result["checked_division"] = zero
        return result

    def averaged_read(self, node, realization):
        """The average that a column carries as its sum and its count, read outside a
        `round`: rounded where it is read."""
        text = node.get("recipe")
        if "averaged" not in realization:
            _need(text is None, "a recipe over no average")
            return realization
        if node.get("taken"):
            return realization
        fraction = ("average", {**realization, "root": node["expression"]}), []
        result, places = self.fraction_result(fraction, None, HALF_AWAY, True)
        written = self.fraction_text(fraction, places, HALF_AWAY)
        _need(text == f"CAST({written}{self.decimal_cast(result)}", "average SQL")
        return {key: value for key, value in realization.items() if key != "averaged"}
