from pathlib import Path

import pytest

import _pietto_cli_public as cli_public


@pytest.mark.parametrize(
    "expression",
    [
        "sum(price * amount)",
        "sum(amount * price)",
        "sum(-price)",
        "sum(+price)",
        "price * amount",
        "amount * price",
        "price * 2",
        "2 * price",
        "-price",
        "+price",
    ],
)
@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_decimal_product_and_sign_emit_single_file(
    expression: str, target: str, tmp_path: Path
) -> None:
    source = (
        "shape Order:\n"
        "    price: Decimal\n"
        "    discount: Decimal\n"
        "    amount: Int\n"
        "    tax: Int\n"
        "    score: Float\n"
        "    status: Text\n"
        f'source orders: Order = {target}.table("orders")\n'
        f"table result:\n    from orders\n    select:\n        value = {expression}\n"
    )
    run = cli_public.emit_sql(tmp_path, source, target, "--format", "json")
    assert (run.code, run.err) == (0, b""), run.out
    artifacts = run.json["artifacts"]
    assert "\n".join(artifact["sql"] for artifact in artifacts)
    quote = '"' if target == "postgres" else "`"
    price, amount = f"{quote}price{quote}", f"{quote}amount{quote}"
    scalar_sql = {
        "price * amount": f"{price} * {amount}",
        "amount * price": f"{amount} * {price}",
        "+price": f"+{price}",
        "-price": f"-{price}",
    }
    if expression in scalar_sql:
        assert f"{scalar_sql[expression]} AS {quote}value{quote}" in artifacts[0]["sql"]
