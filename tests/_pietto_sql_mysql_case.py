"""The MySQL SQL of `lower` and `upper` in a single file: the whole text, never cut."""

from __future__ import annotations


def mysql_lower(text: str) -> str:
    whole = text
    for letter in ("X'c8ba'", "X'c8be'"):
        pair = f"RIGHT(LOWER(LPAD(LPAD(LEFT({text}, 0), 1, {letter}), 2, X'c4b0')), 1)"
        whole = f"REPLACE({whole}, {letter}, {pair})"
    return _whole("LOWER", text, f"LOWER({whole})")


def mysql_upper(text: str) -> str:
    padded = f"UPPER(LPAD({text}, CHAR_LENGTH({text}) * 2, X'c4b1'))"
    return _whole("UPPER", text, f"RIGHT({padded}, CHAR_LENGTH({text}))")


def _whole(function: str, text: str, whole: str) -> str:
    message = f"Pietto: {function.lower()}() of a text too long for max_allowed_packet"
    return (
        f"CASE WHEN CHAR_LENGTH({function}({text})) < CHAR_LENGTH({text}) "
        f"THEN COALESCE({whole}, ELT(UUID_TO_BIN(_utf8mb4 '{message}'), {text})) "
        f"ELSE {function}(REVERSE(REVERSE({text}))) END"
    )
