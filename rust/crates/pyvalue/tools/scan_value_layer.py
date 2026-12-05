"""Inventory the Python value-layer behaviours that Pietto's byte outputs rely on.

Run with the oracle interpreter in isolated mode:

    python -I scan_value_layer.py <oracle>/src/pietto > inventory.json

It parses every ``.py`` file with ``ast`` (no import, no execution of the
scanned code) and records each call site of a value-layer primitive with its
``file:line`` and, for ``json`` calls, the exact keyword arguments.
"""

from __future__ import annotations

import ast
import json
import sys
from pathlib import Path

JSON_FUNCS = {"dumps", "dump", "loads", "load"}
STR_METHODS_NOARG = {
    "isidentifier": "unicode-identifier",
    "casefold": "unicode-case",
    "lower": "unicode-case",
    "upper": "unicode-case",
    "title": "unicode-case",
    "capitalize": "unicode-case",
    "swapcase": "unicode-case",
    "isdigit": "unicode-class",
    "isdecimal": "unicode-class",
    "isnumeric": "unicode-class",
    "isalpha": "unicode-class",
    "isalnum": "unicode-class",
    "isspace": "unicode-class",
    "isprintable": "unicode-class",
    "isascii": "unicode-class",
    "islower": "unicode-class",
    "isupper": "unicode-class",
    "istitle": "unicode-class",
    "splitlines": "unicode-lines",
    "expandtabs": "unicode-width",
}
WS_DEFAULT = {"strip", "lstrip", "rstrip", "split", "rsplit"}
WIDTH_METHODS = {"ljust", "rjust", "center", "zfill"}
FLOAT_HELPERS = {
    "isnan",
    "isinf",
    "isfinite",
    "copysign",
    "frexp",
    "fsum",
    "nextafter",
    "ulp",
}


def _kw(call: ast.Call) -> dict[str, str]:
    out: dict[str, str] = {}
    for kw in call.keywords:
        out[kw.arg if kw.arg is not None else "**"] = ast.unparse(kw.value)
    return out


class Scanner(ast.NodeVisitor):
    def __init__(self, rel: str) -> None:
        self.rel = rel
        self.hits: list[dict[str, object]] = []

    def add(self, cat: str, node: ast.AST, **extra: object) -> None:
        self.hits.append({"cat": cat, "at": f"{self.rel}:{node.lineno}", **extra})

    def visit_Call(self, node: ast.Call) -> None:
        f = node.func
        if isinstance(f, ast.Attribute):
            base = f.value
            bname = base.id if isinstance(base, ast.Name) else None
            if bname == "json" and f.attr in JSON_FUNCS:
                self.add(f"json.{f.attr}", node, nargs=len(node.args), kwargs=_kw(node))
            elif bname == "json":
                self.add(f"json.{f.attr}", node, kwargs=_kw(node))
            elif bname == "unicodedata":
                self.add("unicodedata", node, fn=f.attr, kwargs=_kw(node))
            elif bname == "math" and f.attr in FLOAT_HELPERS:
                self.add("math-float", node, fn=f.attr)
            elif bname in {"decimal", "Decimal"} or f.attr in {
                "quantize",
                "as_tuple",
                "normalize",
            }:
                self.add("decimal", node, fn=f.attr)
            elif bname == "float" and f.attr in {"hex", "fromhex"}:
                self.add("float.hex", node, fn=f.attr)
            elif bname == "re":
                self.add(
                    "re",
                    node,
                    fn=f.attr,
                    nargs=len(node.args),
                    kwargs=_kw(node),
                    pattern=ast.unparse(node.args[0]) if node.args else "",
                )
            elif bname == "hashlib" or f.attr in {"hexdigest", "digest"}:
                self.add("hashlib", node, fn=f.attr)
            elif bname in {"base64", "binascii"}:
                self.add("base64", node, fn=f.attr)
            elif bname == "sys" and f.attr in {
                "set_int_max_str_digits",
                "get_int_max_str_digits",
            }:
                self.add("int-max-str-digits", node, fn=f.attr)
            elif f.attr == "hex" and not node.args:
                self.add("x.hex()", node, recv=ast.unparse(base))
            elif f.attr in STR_METHODS_NOARG:
                self.add(
                    STR_METHODS_NOARG[f.attr], node, fn=f.attr, nargs=len(node.args)
                )
            elif f.attr in WS_DEFAULT and not node.args and not node.keywords:
                self.add("unicode-whitespace", node, fn=f.attr)
            elif f.attr in WIDTH_METHODS:
                self.add("unicode-width", node, fn=f.attr)
            elif f.attr in {"encode", "decode"}:
                self.add(
                    "codec",
                    node,
                    fn=f.attr,
                    args=[ast.unparse(a) for a in node.args],
                    kwargs=_kw(node),
                )
            elif (
                f.attr == "format"
                and isinstance(base, ast.Constant)
                and isinstance(base.value, str)
            ):
                if ":" in base.value:
                    self.add("str.format-spec", node, fmt=base.value)
            elif f.attr == "sort":
                self.add("ordering", node, fn="list.sort", kwargs=_kw(node))
            elif f.attr in {"normalize", "is_normalized"}:
                self.add("unicodedata", node, fn=f.attr)
        elif isinstance(f, ast.Name):
            n = f.id
            if n == "repr":
                self.add(
                    "repr", node, arg=ast.unparse(node.args[0]) if node.args else ""
                )
            elif n == "ascii":
                self.add("ascii", node)
            elif n == "float":
                self.add(
                    "float()", node, arg=ast.unparse(node.args[0]) if node.args else ""
                )
            elif n == "Decimal":
                self.add("decimal", node, fn="Decimal")
            elif n == "int" and node.args:
                self.add(
                    "int()", node, nargs=len(node.args), arg=ast.unparse(node.args[0])
                )
            elif n == "format":
                self.add(
                    "format()",
                    node,
                    spec=ast.unparse(node.args[1]) if len(node.args) > 1 else "",
                )
            elif n == "round":
                self.add("round", node, nargs=len(node.args))
            elif n in {"sorted", "min", "max"}:
                self.add("ordering", node, fn=n, kwargs=_kw(node))
            elif n == "hash":
                self.add("hash", node)
            elif n in {"ord", "chr"}:
                self.add("ord/chr", node, fn=n)
            elif n in {"divmod"}:
                self.add("int-arith", node, fn=n)
        self.generic_visit(node)

    def visit_JoinedStr(self, node: ast.JoinedStr) -> None:
        for v in node.values:
            if isinstance(v, ast.FormattedValue):
                if v.conversion == ord("r"):
                    self.add("fstring!r", v, expr=ast.unparse(v.value))
                elif v.conversion == ord("a"):
                    self.add("fstring!a", v, expr=ast.unparse(v.value))
                if v.format_spec is not None:
                    self.add(
                        "fstring-spec",
                        v,
                        expr=ast.unparse(v.value),
                        spec=ast.unparse(v.format_spec),
                    )
        self.generic_visit(node)

    def visit_BinOp(self, node: ast.BinOp) -> None:
        if (
            isinstance(node.op, ast.Mod)
            and isinstance(node.left, ast.Constant)
            and isinstance(node.left.value, str)
            and "%" in node.left.value
        ):
            self.add("percent-format", node, fmt=node.left.value)
        self.generic_visit(node)

    def visit_Import(self, node: ast.Import) -> None:
        for a in node.names:
            if a.name in {
                "unicodedata",
                "decimal",
                "fractions",
                "locale",
                "textwrap",
                "struct",
                "tomllib",
                "hashlib",
                "math",
                "json",
            }:
                self.add("import", node, mod=a.name)
        self.generic_visit(node)

    def visit_ImportFrom(self, node: ast.ImportFrom) -> None:
        if node.module in {
            "unicodedata",
            "decimal",
            "fractions",
            "locale",
            "textwrap",
            "struct",
            "tomllib",
            "hashlib",
            "math",
            "json",
        }:
            self.add(
                "import", node, mod=node.module, names=[a.name for a in node.names]
            )
        self.generic_visit(node)


MD_CATS = [
    ("json.dumps", "kwargs"),
    ("json.loads", "kwargs"),
    ("repr", "arg"),
    ("fstring!r", "expr"),
    ("float()", "arg"),
    ("float.hex", "fn"),
    ("x.hex()", "recv"),
    ("math-float", "fn"),
    ("decimal", "fn"),
    ("format()", "spec"),
    ("fstring-spec", "spec"),
    ("percent-format", "fmt"),
    ("unicodedata", "fn"),
    ("unicode-identifier", "fn"),
    ("unicode-class", "fn"),
    ("unicode-case", "fn"),
    ("unicode-whitespace", "fn"),
    ("unicode-lines", "fn"),
    ("unicode-width", "fn"),
    ("codec", "args"),
    ("re", "pattern"),
    ("hashlib", "fn"),
    ("int-max-str-digits", "fn"),
]


def markdown(hits: list[dict[str, object]]) -> str:
    out = [
        "# Value-layer call sites (generated by tools/scan_value_layer.py --markdown)",
        "",
    ]
    for cat, field in MD_CATS:
        rows = [h for h in hits if h["cat"] == cat]
        if not rows:
            continue
        out += [f"## `{cat}` ({len(rows)})", "", "| site | detail |", "|---|---|"]
        for h in rows:
            detail = h.get(field, "")
            if cat in {"json.dumps", "json.loads"}:
                detail = (
                    ", ".join(f"{k}={v}" for k, v in sorted(dict(h["kwargs"]).items()))
                    or "(defaults)"
                )
            elif cat == "codec":
                detail = f"{h['fn']}({', '.join(list(h['args']) + [f'{k}={v}' for k, v in dict(h['kwargs']).items()])})"
            text = str(detail).replace("|", "\\|").replace("\n", " ")
            out.append(f"| `{h['at']}` | `{text[:100]}` |")
        out.append("")
    return "\n".join(out)


def main(argv: list[str]) -> int:
    base = Path(argv[1])
    hits: list[dict[str, object]] = []
    for path in sorted(base.rglob("*.py")):
        rel = path.relative_to(base).as_posix()
        tree = ast.parse(path.read_text(encoding="utf-8"), filename=rel)
        sc = Scanner(rel)
        sc.visit(tree)
        hits.extend(sc.hits)
    hits.sort(
        key=lambda h: (
            str(h["cat"]),
            str(h["at"]).split(":")[0],
            int(str(h["at"]).split(":")[1]),
        )
    )
    if "--markdown" in argv:
        sys.stdout.write(markdown(hits) + "\n")
    else:
        sys.stdout.write(json.dumps(hits, indent=1, ensure_ascii=True) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
