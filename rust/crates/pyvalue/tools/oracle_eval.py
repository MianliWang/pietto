"""Evaluate parity cases on the oracle CPython (the reference side of the A/B).

    python -I oracle_eval.py cases <cases.txt> <out.txt>
    python -I oracle_eval.py unicode <out.txt>

Stdlib only, no network, no subprocess. Every result is one tab-separated
field: ``=<payload>`` for a value, ``!<ExceptionName>:<hex of str(exc)>`` for
an exception. Strings and bytes travel as hex of their
``encode("utf-8", "surrogatepass")`` bytes, so lone surrogates survive.
"""

from __future__ import annotations

import dataclasses
import datetime
import decimal
import enum
import hashlib
import json
import re
import struct
import sys
import uuid
from pathlib import PurePosixPath

SP = "surrogatepass"
RE_WORD = re.compile(r"[^\W\d]\w*")
RE_DIGITS = re.compile(r"\d+")
RE_SPACES = re.compile(r"\s+")


def hx(s: str) -> str:
    return s.encode("utf-8", SP).hex()


def unhx(p: str) -> str:
    return bytes.fromhex(p).decode("utf-8", SP)


def bits(x: float) -> str:
    return struct.pack(">d", x).hex()


def unbits(p: str) -> float:
    return struct.unpack(">d", bytes.fromhex(p))[0]


def enc(v: object) -> str:
    if isinstance(v, bool):
        return "=1" if v else "=0"
    if isinstance(v, str):
        return "=" + hx(v)
    if isinstance(v, bytes):
        return "=" + v.hex()
    if isinstance(v, int):
        return f"={v}"
    if isinstance(v, float):
        return "=" + bits(v)
    if isinstance(v, list):
        return "=" + ",".join(hx(x) for x in v)
    raise TypeError(type(v))


def run(fn) -> str:
    try:
        return enc(fn())
    except Exception as exc:  # the exception is the result under test
        return f"!{type(exc).__name__}:{hx(str(exc))}"


def parse_tree(text: str):
    """The prefix tree format of tests/differential.rs, without recursion."""
    stack: list[list] = []  # [container, kind, pending_key]
    i = 0
    root = None
    sentinel = object()

    def scalar() -> tuple[object, int]:
        nonlocal i
        c = text[i]
        if c == "n":
            i += 1
            return None, i
        if c == "t":
            i += 1
            return True, i
        if c == "f":
            i += 1
            return False, i
        if c == "i":
            end = text.index(";", i)
            v = int(text[i + 1 : end])
            i = end + 1
            return v, i
        if c == "d":
            v = unbits(text[i + 1 : i + 17])
            i += 17
            return v, i
        if c == "s":
            end = text.index(";", i)
            v = unhx(text[i + 1 : end])
            i = end + 1
            return v, i
        raise ValueError(f"bad tree at {i}")

    def attach(v: object) -> None:
        nonlocal root
        if not stack:
            root = v
            return
        top = stack[-1]
        if top[1] == "[":
            top[0].append(v)
        elif top[2] is sentinel:
            top[2] = v
        else:
            top[0][top[2]] = v
            top[2] = sentinel

    while i < len(text):
        c = text[i]
        if c in "[{":
            container = [] if c == "[" else {}
            stack.append([container, c, sentinel])
            i += 1
        elif c in "]}":
            container = stack.pop()[0]
            i += 1
            attach(container)
        else:
            v, _ = scalar()
            attach(v)
    return root


COMBOS = [
    dict(ensure_ascii=a, sort_keys=s, allow_nan=n, separators=(",", ":") if c else None)
    for a in (True, False)
    for s in (False, True)
    for n in (True, False)
    for c in (False, True)
]


def case(tag: str, payload: str) -> list[str]:
    if tag == "F":
        x = unbits(payload)
        return [
            run(lambda: repr(x)),
            run(lambda: x.hex()),
            run(lambda: json.dumps(x)),
            run(lambda: json.dumps(x, allow_nan=False)),
            run(lambda: float.fromhex(x.hex())),
        ]
    if tag == "X":
        s = unhx(payload)
        return [run(lambda: float.fromhex(s))]
    if tag == "S":
        s = unhx(payload)
        return [
            run(lambda: repr(s)),
            run(lambda: ascii(s)),
            run(lambda: json.dumps(s)),
            run(lambda: json.dumps(s, ensure_ascii=False)),
            run(lambda: s.encode("utf-8")),
            run(lambda: s.encode("utf-8", "surrogateescape")),
            run(lambda: s.encode("utf-8", "backslashreplace")),
            run(lambda: s.encode("utf-8", SP)),
            run(lambda: len(s.encode("utf-16-le")) // 2),
            run(lambda: s.lower()),
            run(lambda: s.upper()),
            run(lambda: s.casefold()),
            run(lambda: s.isidentifier()),
            run(lambda: s.isprintable()),
            run(lambda: s.isspace()),
            run(lambda: s.split()),
            run(lambda: s.strip()),
            run(lambda: s.splitlines()),
            run(lambda: RE_WORD.findall(s)),
            run(lambda: RE_DIGITS.findall(s)),
            run(lambda: RE_SPACES.findall(s)),
        ]
    if tag == "B":
        b = bytes.fromhex(payload)
        return [
            run(lambda: b.decode("utf-8")),
            run(lambda: b.decode("utf-8", "surrogateescape")),
            run(lambda: b.decode("utf-8", SP)),
        ]
    if tag == "I":
        sys.set_int_max_str_digits(0)
        n = int(payload)
        sys.set_int_max_str_digits(4300)
        return [
            run(lambda: repr(n)),
            run(lambda: json.dumps([n])),
            run(lambda: json.dumps({n: 1})),
        ]
    if tag == "J":
        sys.set_int_max_str_digits(0)
        tree = parse_tree(payload)
        sys.set_int_max_str_digits(4300)
        return [run(lambda kw=kw: json.dumps(tree, **kw)) for kw in COMBOS]
    if tag == "R":
        s = unhx(payload)
        return [
            run(lambda: tree_text(json.loads(s))),
            run(lambda: tree_text(json.loads(s, object_pairs_hook=Pairs))),
        ]
    if tag in ("D", "L"):
        if tag == "D":
            sign, digits, exp = payload.split(":")
            d = decimal.Decimal((int(sign), tuple(int(c) for c in digits), int(exp)))
        else:
            d = decimal.Decimal(payload)

        def normalized() -> str:
            with decimal.localcontext() as ctx:
                ctx.prec = 66
                n = d.normalize()
            return format(n, "f") + " " + tup(n)

        return [
            run(lambda: format(d, "f")),
            run(lambda: str(d)),
            run(lambda: tup(d)),
            run(normalized),
            run(lambda: float(d)),
        ]
    if tag == "RB":
        b = bytes.fromhex(payload)
        return [run(lambda: tree_text(json.loads(b)))]
    if tag == "H":
        b = bytes.fromhex(payload)
        return [run(lambda: hashlib.sha256(b).hexdigest())]
    if tag == "P":
        s = unhx(payload)
        return [run(lambda: str(int(s)))]
    if tag == "M":
        n, spec = payload.split(" ")
        return [run(lambda: format(int(n), spec))]
    if tag == "O":
        sys.set_int_max_str_digits(0)
        obj = build(json.loads(payload))
        sys.set_int_max_str_digits(4300)
        return [run(lambda: repr(obj))]
    if tag == "Q":
        text, other, exps = payload.split(" ")
        return decimal_case(unhx(text), unhx(other), [int(e) for e in exps.split(",")])
    if tag == "FS":
        codec, data, text = payload.split(" ")
        return [
            run(lambda: bytes.fromhex(data).decode(codec, "surrogateescape")),
            run(lambda: unhx(text).encode(codec, "surrogateescape")),
        ]
    if tag == "T":
        s = unhx(payload)
        return [
            run(lambda: datetime.date.fromisoformat(s).isoformat()),
            run(lambda: datetime.datetime.fromisoformat(s).isoformat()),
            run(
                lambda: datetime.datetime.fromisoformat(s).isoformat(
                    sep=" ", timespec="microseconds"
                )
            ),
        ]
    if tag == "U":
        s = unhx(payload)
        return [run(lambda: str(uuid.UUID(s)))]
    if tag == "WP":
        import ntpath
        from pathlib import PureWindowsPath

        a, b = (unhx(x) for x in payload.split(" "))
        pa, pb = PureWindowsPath(a), PureWindowsPath(b)
        return [
            run(lambda: str(pa)),
            run(lambda: list(pa.parts)),
            run(lambda: pa.is_absolute()),
            run(lambda: pa == pb),
            run(lambda: str((pa > pb) - (pa < pb))),
            run(lambda: str(pa / b)),
            run(lambda: pa.is_relative_to(pb)),
            run(lambda: relative(pa, pb)),
            run(lambda: uri(pa, any(0xD800 <= ord(c) < 0xE000 for c in str(pa)))),
            run(lambda: ntpath.isabs(a)),
            run(lambda: ntpath.normpath(a)),
            run(lambda: ntpath.join(a, b)),
            run(lambda: list(ntpath.split(a))),
        ]
    if tag == "W":
        a, b = (unhx(x) for x in payload.split(" "))
        pa, pb = PurePosixPath(a), PurePosixPath(b)
        return [
            run(lambda: str(pa)),
            run(lambda: list(pa.parts)),
            run(lambda: pa.is_absolute()),
            run(lambda: str((pa > pb) - (pa < pb))),
            run(lambda: str((a > b) - (a < b))),
            run(lambda: a.title() if a.isascii() else "-"),
            run(lambda: str(pa / b)),
            run(lambda: pa.is_relative_to(pb)),
            run(lambda: relative(pa, pb)),
            run(
                lambda: uri(
                    pa,
                    any(
                        0xD800 <= ord(c) < 0xE000 and not 0xDC80 <= ord(c) < 0xDD00
                        for c in str(pa)
                    ),
                )
            ),
        ]
    raise ValueError(f"unknown case tag {tag!r}")


def relative(path, other) -> str:
    try:
        return str(path.relative_to(other))
    except ValueError:
        return "-"


def uri(path, skip: bool) -> str:
    try:
        return "-" if skip else path.as_uri()
    except ValueError:
        return "-"


def build(node):
    """A ``repr`` test object from its tagged JSON tree (tests/differential.rs)."""
    tag = node[0]
    if tag == "N":
        return None
    if tag == "B":
        return bool(node[1])
    if tag == "I":
        return int(node[1])
    if tag == "F":
        return unbits(node[1])
    if tag == "S":
        return unhx(node[1])
    if tag == "T":
        return tuple(build(x) for x in node[1])
    if tag == "L":
        return [build(x) for x in node[1]]
    if tag == "D":
        return {build(k): build(v) for k, v in node[1]}
    if tag == "C":
        cls = dataclasses.make_dataclass(node[1], [name for name, _ in node[2]])
        return cls(*(build(v) for _, v in node[2]))
    if tag == "E":
        return enum.Enum(node[1], [(node[2], build(node[3]))])[node[2]]
    raise ValueError(tag)


def dec_tuple(d) -> str:
    sign, digits, exp = d.as_tuple()
    return f"{sign}:{''.join(map(str, digits))}:{exp}"


def decimal_case(text: str, other: str, exps: list[int]) -> list[str]:
    def parsed() -> str:
        d = decimal.Decimal(text)
        return f"{d} {dec_tuple(d)}"

    def quantized(e: int) -> str:
        d = decimal.Decimal(text)
        if not d.is_finite():
            return "-"
        with decimal.localcontext() as ctx:
            ctx.prec = 66
            q = d.quantize(decimal.Decimal((0, (1,), e)))
        return f"{q} {dec_tuple(q)}"

    def compared() -> str:
        a, b = decimal.Decimal(text), decimal.Decimal(other)
        if not (a.is_finite() and b.is_finite()):
            return "-"
        return str((a > b) - (a < b))

    return (
        [run(parsed)] + [run(lambda e=e: quantized(e)) for e in exps] + [run(compared)]
    )


class Pairs(list):
    """What ``object_pairs_hook=Pairs`` builds: the pairs in document order."""


class _KV:
    __slots__ = ("k", "v")

    def __init__(self, k, v) -> None:
        self.k, self.v = k, v


def scalar_text(x) -> str:
    if x is None:
        return "n"
    if x is True:
        return "t"
    if x is False:
        return "f"
    if isinstance(x, int):
        return f"i{x};"
    if isinstance(x, float):
        return "d" + bits(x)
    if isinstance(x, str):
        return "s" + hx(x) + ";"
    raise TypeError(type(x))


def tree_text(root) -> str:
    """The prefix tree format, written without recursion."""
    sys.set_int_max_str_digits(0)
    out: list[str] = []
    stack = [iter((root,))]
    ends = [""]
    end = object()
    while stack:
        item = next(stack[-1], end)
        if item is end:
            stack.pop()
            out.append(ends.pop())
            continue
        if isinstance(item, _KV):
            out.append(scalar_text(item.k))
            item = item.v
        if isinstance(item, (dict, Pairs)):
            pairs = item.items() if isinstance(item, dict) else item
            out.append("{")
            stack.append(iter([_KV(k, v) for k, v in pairs]))
            ends.append("}")
        elif isinstance(item, list):
            out.append("[")
            stack.append(iter(item))
            ends.append("]")
        else:
            out.append(scalar_text(item))
    sys.set_int_max_str_digits(4300)
    return "".join(out)


def tup(d) -> str:
    sign, digits, exp = d.as_tuple()
    return f"{sign}:{''.join(map(str, digits))}:{exp}"


def unicode_dump(out) -> None:
    w_one = re.compile(r"\w")
    d_one = re.compile(r"\d")
    s_one = re.compile(r"\s")
    import unicodedata

    for cp in range(0x110000):
        c = chr(cp)
        flags = [
            c.isprintable(),
            c.isidentifier(),
            ("a" + c).isidentifier(),
            c.isspace(),
            c.isdecimal(),
            c.isdigit(),
            c.isnumeric(),
            c.isalpha(),
            c.isalnum(),
            len(("a" + c + "b").splitlines()) == 2,
            w_one.fullmatch(c) is not None,
            d_one.fullmatch(c) is not None,
            s_one.fullmatch(c) is not None,
        ]
        mask = sum(1 << k for k, f in enumerate(flags) if f)
        maps = []
        for m in (c.lower(), c.upper(), c.casefold()):
            maps.append("-" if m == c else ".".join(f"{ord(x):x}" for x in m))
        out.write(f"{unicodedata.category(c)}\t{mask:x}\t" + "\t".join(maps) + "\n")


def main(argv: list[str]) -> int:
    if sys.implementation.name != "cpython" or sys.version_info[:3] != (3, 13, 13):
        raise SystemExit(f"oracle_eval.py needs CPython 3.13.13, not {sys.version}")
    if argv[1] == "unicode":
        with open(argv[2], "w", encoding="ascii", newline="\n") as out:
            unicode_dump(out)
        return 0
    with (
        open(argv[2], encoding="ascii") as src,
        open(argv[3], "w", encoding="ascii", newline="\n") as out,
    ):
        for line in src:
            tag, _, payload = line.rstrip("\n").partition(" ")
            out.write("\t".join(case(tag, payload)) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
