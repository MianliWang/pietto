"""Source formatting: the whitespace between tokens changes, and a few tokens
take their one spelling; the program stays the same."""

from __future__ import annotations

from collections.abc import Mapping
from dataclasses import dataclass, replace
from pathlib import Path
from typing import Any

from antlr4 import InputStream, ParserRuleContext
from antlr4.Token import Token
from antlr4.tree.Tree import TerminalNodeImpl

from pietto import parser_api
from pietto.errors import Diagnostic, DiagnosticErrorListener, Severity
from pietto.generated.PiettoLexer import PiettoLexer
from pietto.generated.PiettoParser import PiettoParser
from pietto.indentation import (
    IndentationResult,
    _trailing_indentation,
    find_leading_tab_diagnostics,
    inject_indentation,
    join_parenthesized_lines,
)
from pietto.source_migration import _line_ending

_LAYOUT = frozenset({PiettoLexer.NEWLINE, PiettoParser.INDENT, PiettoParser.DEDENT})
_MODULE = frozenset({PiettoLexer.IMPORT, PiettoLexer.FROM, PiettoLexer.EXPORT})
_BLANKS = str.maketrans("", "", " \t\r\n")
_MODULE_LISTS = (
    PiettoParser.ImportStatementContext,
    PiettoParser.ExportStatementContext,
)
_ADDITIVE = (
    PiettoParser.AdditiveExpressionContext,
    PiettoParser.QualifyAdditiveExpressionContext,
)
_REQUOTED = {"\\'": "'", '"': '\\"'}  # in a string between double quotes
_SIGNS = frozenset({PiettoLexer.PLUS, PiettoLexer.MINUS})
_TIGHT_BEFORE = frozenset(
    {PiettoLexer.COMMA, PiettoLexer.RPAREN, PiettoLexer.COLON, PiettoLexer.DOT}
)
_TIGHT_AFTER = frozenset({PiettoLexer.LPAREN, PiettoLexer.DOT, PiettoLexer.AT})
_SPACED = frozenset(
    {
        PiettoLexer.EQ,
        PiettoLexer.NE,
        PiettoLexer.LE,
        PiettoLexer.GE,
        PiettoLexer.LT,
        PiettoLexer.GT,
        PiettoLexer.ASSIGN,
        PiettoLexer.ARROW,
        PiettoLexer.PIPE,
        PiettoLexer.STAR,
        PiettoLexer.SLASH,
        PiettoLexer.PERCENT,
    }
)


@dataclass(frozen=True, slots=True)
class FormatResult:
    """The formatted source and the parser's diagnostics; the source is None
    when the input is refused."""

    source: str | None
    diagnostics: tuple[Diagnostic, ...]
    input_text: str = ""  # the source as read; empty when it is too large

    @property
    def changed(self) -> bool:
        return self.source is not None and self.source != self.input_text


class FormatRefusedError(ValueError):
    """The formatted source cannot be returned."""


@dataclass(frozen=True, slots=True)
class _Line:
    width: int  # the indentation as written
    code: str  # the tokens and the gaps between them, as ``_lines`` wrote them
    comment: str
    block: bool  # starts a logical line, unlike a line inside parentheses
    module: bool  # starts an import or export statement


def format_file(path: str | Path) -> FormatResult:
    """Read a bounded UTF-8 input and format it without changing the file."""

    with Path(path).open("rb") as stream:
        source = stream.read(parser_api._MAX_SOURCE_UTF8_BYTES + 1)
    if len(source) > parser_api._MAX_SOURCE_UTF8_BYTES:
        failure = parser_api._budget_failure(
            code="PIE-P1006",
            message="Source exceeds the maximum supported size of "
            f"{parser_api._MAX_SOURCE_UTF8_BYTES} UTF-8 bytes.",
            path=path,
            line=1,
            column=1,
        )
        return FormatResult(None, failure.diagnostics)
    return format_source(source.decode("utf-8"), path=path)


def format_source(source: str, *, path: str | Path | None = None) -> FormatResult:
    """Format a source that parses without errors; refuse any other.

    The result is lexed, joined and indented again and must give the input's
    tokens, blocks and logical lines without an error, every line the code
    and comment formatting gave it, and the same text apart from spaces, tabs
    and line endings, so only indentation, blank lines, the spaces between
    the tokens of a line and before a comment, trailing whitespace and line
    endings may differ, or FormatRefusedError is raised. The input compared
    is the one ``_respellings`` respells.
    """

    trees: list[ParserRuleContext] = []
    parsed = parser_api._parse_contained(source, path=path, modern=True, trees=trees)
    if _has_errors(parsed.diagnostics):
        return FormatResult(None, parsed.diagnostics, source)
    prefix = "\ufeff" if source.startswith("\ufeff") else ""
    body = source[len(prefix) :]
    raw, joined, errors = _tokens(body)
    (tree,) = trees
    edits, binary, named = _respellings(raw, tree)
    expected = _effective_tokens(joined, errors, edits)
    kept = {item.start for item in joined.tokens if item.type == PiettoLexer.NEWLINE}
    lines = _lines(body, raw, kept, edits, binary, named)
    formatted = prefix + _render(lines, _line_ending(body))
    if parser_api._source_exceeds_utf8_budget(formatted):
        raise FormatRefusedError(
            "the formatted source would exceed the maximum supported size of "
            f"{parser_api._MAX_SOURCE_UTF8_BYTES} UTF-8 bytes; "
            "nothing was printed or written"
        )
    output = formatted[len(prefix) :]
    output_raw, output_joined, output_errors = _tokens(output)
    if (
        expected is None
        or find_leading_tab_diagnostics(output, path=None)
        or _effective_tokens(output_joined, output_errors) != expected
        or _written(_lines(output, output_raw, set())) != _written(lines)
        or output.translate(_BLANKS) != _respelled(body, raw, edits).translate(_BLANKS)
    ):
        raise FormatRefusedError(
            "formatting would not keep the source's tokens, comments and blocks; "
            "nothing was printed or written"
        )
    return FormatResult(formatted, parsed.diagnostics, source)


def _has_errors(diagnostics: tuple[Diagnostic, ...]) -> bool:
    return any(item.severity is Severity.ERROR for item in diagnostics)


def _respellings(
    raw: list[Token], tree: ParserRuleContext
) -> tuple[dict[int, str], set[int], set[int]]:
    """The tokens written in another spelling, by start, each with the text
    it takes, or "" when it goes; the starts of the binary `+` and `-`; and
    those of the `=` of a named type argument. A string takes double quotes;
    an order item, the one node of every `order by`, loses its `asc`; an
    import or export list on one line loses its parentheses and trailing
    comma."""

    edits: dict[int, str] = {}
    binary: set[int] = set()
    named: set[int] = set()
    for token in raw:
        text = _double_quoted(token.text) if token.type == PiettoLexer.STRING else None
        if text is not None and text != token.text:
            edits[token.start] = text
    pending = [tree]
    while pending:
        node = pending.pop()
        rule: Any = node  # its generated rule accessors
        if isinstance(node, PiettoParser.OrderItemContext) and rule.ASC():
            edits[rule.ASC().symbol.start] = ""
        elif isinstance(node, _MODULE_LISTS) and rule.LPAREN():
            opening, closing = rule.LPAREN().symbol, rule.RPAREN().symbol
            last = rule.children[-3]  # a trailing comma or the last item
            if opening.line == closing.line:
                edits[opening.start] = edits[closing.start] = ""
                if isinstance(last, TerminalNodeImpl):
                    edits[last.symbol.start] = ""
        elif isinstance(node, _ADDITIVE):
            binary.update(
                child.symbol.start
                for child in node.getChildren()
                if isinstance(child, TerminalNodeImpl)
            )
        elif isinstance(node, PiettoParser.TypeArgumentContext) and rule.ASSIGN():
            named.add(rule.ASSIGN().symbol.start)
        pending.extend(
            child
            for child in node.getChildren()
            if isinstance(child, ParserRuleContext)
        )
    return edits, binary, named


def _double_quoted(text: str) -> str:
    """A string literal with double quotes and the same value: an escaped
    single quote loses its backslash, a double quote gains one."""

    body, index = text[1:-1], 0
    written: list[str] = []
    while index < len(body):
        item = body[index : index + 2] if body[index] == "\\" else body[index]
        written.append(_REQUOTED.get(item, item))
        index += len(item)
    return '"' + "".join(written) + '"'


def _respelled(body: str, raw: list[Token], edits: Mapping[int, str]) -> str:
    """The text with each token of ``edits`` written as it says."""

    parts: list[str] = []
    cursor = 0
    for token in raw:
        if token.start in edits:
            parts += [body[cursor : token.start], edits[token.start]]
            cursor = token.stop + 1
    return "".join(parts) + body[cursor:]


def _tokens(
    body: str,
) -> tuple[list[Token], IndentationResult, tuple[Diagnostic, ...]]:
    """The lexer's tokens, those left once parentheses join their lines, and
    the lexer's errors."""

    listener = DiagnosticErrorListener(None)
    lexer = parser_api._PiettoLexer(InputStream(body))
    lexer.removeErrorListeners()
    lexer.addErrorListener(listener)
    raw, budget = parser_api._read_tokens(lexer, path=None)
    errors = (*listener.diagnostics, *((budget,) if budget is not None else ()))
    joined = join_parenthesized_lines(
        raw,
        newline_type=PiettoLexer.NEWLINE,
        open_type=PiettoLexer.LPAREN,
        close_type=PiettoLexer.RPAREN,
        window_type=PiettoLexer.WINDOW,
        colon_type=PiettoLexer.COLON,
        path=None,
    )
    return raw, joined, errors


def _effective_tokens(
    joined: IndentationResult,
    errors: tuple[Diagnostic, ...],
    edits: Mapping[int, str] = {},
) -> list[tuple[int, str | None]] | None:
    """What the parser reads, where blank and comment lines add no NEWLINE,
    with each token of ``edits`` written as it says; None when the source
    does not lex, join or indent cleanly. The lexer turns a character it does
    not know into an UNKNOWN token."""

    if (
        errors
        or joined.diagnostics
        or any(token.type == PiettoLexer.UNKNOWN for token in joined.tokens)
    ):
        return None
    indented = inject_indentation(
        joined.tokens,
        newline_type=PiettoLexer.NEWLINE,
        indent_type=PiettoParser.INDENT,
        dedent_type=PiettoParser.DEDENT,
        path=None,
    )
    if indented.diagnostics:
        return None
    effective: list[tuple[int, str | None]] = []
    previous: Token | None = None
    for token in indented.tokens:
        if token.type not in _LAYOUT:
            text = edits.get(token.start, token.text)
            if text:
                effective.append((token.type, text))
        elif token.type != PiettoLexer.NEWLINE or (
            previous is not None and previous.type != PiettoLexer.NEWLINE
        ):
            effective.append((token.type, None))
        previous = token
    return effective


def _lines(
    body: str,
    raw: list[Token],
    kept: set[int],
    edits: Mapping[int, str] = {},
    binary: set[int] | None = None,
    named: set[int] = set(),
) -> list[_Line]:
    """Split the source at its NEWLINE tokens, which ``kept`` names by start
    when they survive joining; comments are in the gaps. A token of
    ``edits`` is written as it says; one that goes takes the blanks before it
    along, or leaves them to the next token when it is a `(`, and a line that
    only held such tokens goes too. When the line began with one that goes,
    the rest of the line keeps that token's column, and a comma right after it
    moves to the end of the last line before that is not blank, unless that
    line has a comment. Given ``binary``, the starts of the binary `+` and
    `-`, and ``named``, those of the `=` of a named type argument, the gap
    between two tokens of a line is written as ``_gap`` says; without them,
    as written."""

    lines: list[_Line] = []
    code: list[str] = []
    width, block, cursor, module, gone, led = 0, True, 0, False, False, False
    carried: str | None = None
    previous: Token | None = None  # the last token written
    for token in raw:
        gap = body[cursor : token.start]
        cursor = token.stop + 1
        if not code:
            stripped = gap.lstrip(" \t")
            if not led:
                width += len(gap) - len(stripped)
            gap = stripped
        if carried is not None:
            gap, carried = carried, None
        if token.type in {PiettoLexer.NEWLINE, Token.EOF}:
            text = "".join(code)
            # A comment runs to the line end, so only this gap can hold one.
            comment = gap.strip(" \t")
            if led and text.startswith(","):
                before = len(lines) - 1
                while before >= 0 and not (lines[before].code or lines[before].comment):
                    before -= 1
                if before >= 0 and not lines[before].comment:
                    lines[before] = replace(
                        lines[before], code=lines[before].code + ","
                    )
                    text = text[1:].lstrip(" \t")
            if text or comment or not gone:
                lines.append(_Line(width, text, comment, block, module))
            width = len(_trailing_indentation(token.text or ""))
            block, code, module, gone = token.start in kept, [], False, False
            led = False
        else:
            if not code:
                module = token.type in _MODULE
            text = edits.get(token.start, body[token.start : token.stop + 1])
            if text:
                if code and binary is not None and previous is not None:
                    gap = _gap(previous, token, gap, binary, named)
                code.append(gap + text)
                previous = token
            elif token.type == PiettoLexer.LPAREN:
                carried = gap or " "
            led = led or (not text and not code)
            gone = gone or not text
    return lines


def _gap(
    before: Token, after: Token, gap: str, binary: set[int], named: set[int]
) -> str:
    """The one spelling of the gap between two tokens of a line, by the first
    rule that applies: between two `-`, or a unary sign and the sign after
    it, a blank stays one space and no blank stays none, so PIE-P1009 reads
    two `-` as written and `+ +x` keeps its space; no blank before `,` `)`
    `:` or after `(`, around `.` or the `=` of a named type argument, or
    after `@` or a unary sign; one space after `,` and `:` and around a
    comparison, `=`, `->`, `|`, `*`, `/`, `%` or a binary sign; and one space
    for any other gap that holds a blank."""

    unary = before.type in _SIGNS and before.start not in binary
    if after.type in _SIGNS and (
        unary or before.type == after.type == PiettoLexer.MINUS
    ):
        return " " if gap else ""
    if (
        after.type in _TIGHT_BEFORE
        or before.type in _TIGHT_AFTER
        or before.start in named
        or after.start in named
        or unary
    ):
        return ""
    if (
        before.type in {PiettoLexer.COMMA, PiettoLexer.COLON}
        or before.type in _SPACED
        or after.type in _SPACED
        or before.start in binary
        or after.start in binary
    ):
        return " "
    return " " if gap else ""


def _written(lines: list[_Line]) -> list[tuple[str, str]]:
    """Each line's code and comment in order; a comment without code is a
    full-line comment."""

    return [(line.code, line.comment) for line in lines if line.code or line.comment]


def _render(lines: list[_Line], newline: str) -> str:
    """The lines at their indentation, with the blank lines they keep."""

    indents = _indents(lines)
    entries = [
        (index, line, indents[index])
        for index, line in enumerate(lines)
        if line.code or line.comment
    ]
    # A top-level entry is a declaration line or a comment line at column 0.
    top = [line.block and indent == 0 for _, line, indent in entries]
    blank = [
        0 < position and index - entries[position - 1][0] > 1
        for position, (index, _, _) in enumerate(entries)
    ]
    # Exactly one blank line between top-level declarations, and none
    # between two consecutive imports or exports; the comment lines at
    # column 0 over a declaration belong to it, so the blank line goes above
    # them and none stays among them, except one written under the comment
    # lines that open the file. The comment lines that no declaration
    # follows keep their blank lines.
    head = next((p for p, e in enumerate(entries) if e[1].code or blank[p]), 0)
    opened = head < len(blank) and blank[head]
    module = False
    for start, (_, line, _) in enumerate(entries):
        if not top[start] or not line.code:
            continue
        first = start
        while first > 0 and top[first - 1] and not entries[first - 1][1].code:
            first -= 1
        above = first > 0 and not (module and line.module)
        blank[first : start + 1] = [above] + [False] * (start - first)
        module = line.module
    if opened:
        blank[head] = True
    text = [
        (newline if blank[position] else "")
        + " " * indent
        + line.code
        + ("  " if line.code and line.comment else "")
        + line.comment
        for position, (_, line, indent) in enumerate(entries)
    ]
    return "".join(item + newline for item in text)


def _indents(lines: list[_Line]) -> list[int]:
    """Four spaces per block; a comment line takes the indentation of the
    line it precedes, or that of the deeper block it was written in; a line
    inside parentheses moves with the line it continues."""

    indents = [0] * len(lines)
    widths = [0]
    shift = 0
    pending: list[tuple[int, int]] = []  # comment lines and their written depth
    for index, line in enumerate(lines):
        if not line.block:
            indents[index] = max(0, line.width + shift)
        elif not line.code:
            pending.append((index, sum(w <= line.width for w in widths) - 1))
        else:
            while widths[-1] > line.width:
                widths.pop()
            if widths[-1] < line.width:
                widths.append(line.width)
            depth = len(widths) - 1
            for comment, written in pending:
                indents[comment] = 4 * max(depth, written)
            pending = []
            indents[index] = 4 * depth
            shift = indents[index] - line.width
    for comment, written in pending:
        indents[comment] = 4 * written
    return indents
