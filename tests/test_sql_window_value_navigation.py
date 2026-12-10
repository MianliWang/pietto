from __future__ import annotations


from pietto.parser_api import parse_source


PREFIX = "shape Row:\n    id: Int\n    value: Int | None\n    category: Text | None\n"


def _source(
    call: str,
    *,
    frame: str | None = None,
    connector: str = "postgres.table",
    declarations: str = "",
) -> str:
    frame_source = "" if frame is None else f" {frame}"
    return (
        PREFIX + f'source rows: Row = {connector}("rows")\n'
        "query result:\n"
        "    from rows\n"
        "    select:\n"
        f"        result = {call} window(order by id{frame_source})\n"
        f"{declarations}"
    )


def test_reverse_modifier_order_is_parser_negative_and_keywords_are_contextual() -> (
    None
):
    invalid = parse_source(
        _source("nth_value(value, 2) respect nulls from first"),
        path="slice9.pietto",
    )
    assert any(item.severity == "error" for item in invalid.diagnostics)
    contextual = parse_source(
        "shape Keywords:\n"
        "    first: Int\n"
        "    last: Int\n"
        "    respect: Int\n"
        "    ignore: Int\n"
        "    nulls: Int\n",
        path="slice9.pietto",
    )
    assert contextual.diagnostics == ()
