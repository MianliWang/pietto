"""Bounded S05 native acquisition and independent data-only acceptance."""

import _pietto_execution_postgres_rows_probe as prior


def setup_seven(resources):
    import _pietto_execution_rows_cases as cases
    import _pietto_results_product as product

    target = resources.target
    quote = '"' if target == "postgres" else "`"
    for precision, scale in ((39, 4), (65, 30)):
        types = (
            [
                "TIMESTAMP(6)",
                "TIMESTAMP(6)",
                "UUID",
                "UUID",
                "INTEGER",
                "BOOLEAN",
                "DOUBLE PRECISION",
                'TEXT COLLATE "C"',
                f"NUMERIC({precision},{scale})",
            ]
            if target == "postgres"
            else [
                "DATETIME(6)",
                "DATETIME(6)",
                "BINARY(16)",
                "BINARY(16)",
                "INTEGER",
                "TINYINT",
                "DOUBLE",
                "VARCHAR(8) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin",
                f"DECIMAL({precision},{scale})",
            ]
        )
        definition = ",".join(
            quote + name + quote + " " + kind
            for name, kind in zip(product.TEMPORAL_NAMES, types, strict=True)
        )
        for state in ("values", "empty", "null"):
            name = "p68seven" + str(precision) + "_" + state
            prior.s03.manager(
                resources, "CREATE TABLE " + name + " (" + definition + ")"
            )
            markers = ",".join(
                "$" + str(i + 1) if target == "postgres" else "?" for i in range(9)
            )
            sql = "INSERT INTO " + name + " VALUES (" + markers + ")"
            rows = (
                cases.seven_rows(target, precision)
                if state == "values"
                else ((None,) * 9,)
                if state == "null"
                else ()
            )
            for row in rows:
                if target == "postgres":
                    with resources.manager.cursor() as cursor:
                        cursor.execute(sql, row, prepare=True)
                else:
                    native = prior.s01.helper(
                        "_pietto_mysql_native_prepared"
                    ).NativeStatement(resources.manager)
                    try:
                        native.prepare(sql)
                        native.execute(row)
                    finally:
                        native.close()


def check_transport(record, route, sql, args):
    pulls = []
    raw = record["raw"]
    if raw["sql"] != sql or raw["parameters"] != args or "error" in raw:
        raise ValueError("native SQL or arguments")
    if route == "mysql_rows":
        calls = record["native_calls"]
        if [
            c["sql"]
            for c in calls
            if c["method"] == "cmd_stmt_prepare" and c["event"] == "call"
        ] != [sql]:
            raise ValueError("actual native prepare")
        execute = [
            c
            for c in calls
            if c["method"] == "cmd_stmt_execute" and c["event"] == "call"
        ]
        close = [
            c
            for c in calls
            if c["method"] == "cmd_stmt_close" and c["event"] == "return"
        ]
        pulls = [
            c for c in calls if c["method"] == "get_rows" and c["event"] == "return"
        ]
        if (
            len(execute) != 1
            or execute[0]["arguments"] != args
            or len(close) != 1
            or close[0]["statement_id"] != execute[0]["statement_id"]
            or not pulls
            or pulls[-1]["eof"] is None
        ):
            raise ValueError("actual native execute/fetch/close")
        if (
            raw["native"]["close_send"] != "complete_no_ack"
            or raw["native"]["unread_final"] is not False
        ):
            raise ValueError("native statement terminal")
    else:
        calls = raw["api_calls"]
        if not any(
            c["method"] == "execute" and c["sql"] == sql and c["values"] == args
            for c in calls
        ):
            raise ValueError("actual ADBC execute")
        if args and not any(
            c["method"] == "_bind" and c["values"] == args for c in calls
        ):
            raise ValueError("actual ADBC Arrow bind")
    if (
        raw["source_terminal"]
        != ("arrow_StopIteration" if route == "postgres_adbc" else "native_rowset_eof")
        or raw["statement_cleanup"] != "close_returned"
        or record["transaction"] != "COMMIT_ACK"
        or record["cleanup"] != "CLOSED"
    ):
        raise ValueError("bridge terminals")
    from decimal import Decimal

    native_expected = []
    for row in record["rows"]:
        values = []
        for value in row:
            if route == "mysql_rows" and value["kind"] == "bool":
                value = dict(kind="int", value="1" if value["value"] else "0")
            elif route == "mysql_rows" and value["kind"] == "uuid":
                value = dict(kind="bytes", value=value["value"])
            elif route == "postgres_adbc" and value["kind"] == "decimal":
                coefficient = value["coefficient"]
                number = Decimal(
                    (
                        int(coefficient.startswith("-")),
                        tuple(map(int, coefficient.lstrip("-"))),
                        -value["scale"],
                    )
                )
                value = dict(kind="text", value=format(number, "f"))
            values.append(value)
        native_expected.append(values)
    if raw["actual"] != native_expected:
        raise ValueError("raw native values versus checked consumer")
    if route == "mysql_rows":
        fetched = [row for call in pulls for row in call["rows"]]
        if fetched != raw["raw_actual"]:
            raise ValueError("actual native fetch records")
        decoded = []
        for row in fetched:
            values = []
            for value, meta in zip(row, raw["metadata"], strict=True):
                if value["kind"] == "bytes" and meta[8] != 63:
                    value = dict(
                        kind="text", value=bytes.fromhex(value["value"]).decode("utf-8")
                    )
                values.append(value)
            decoded.append(values)
        if decoded != raw["actual"]:
            raise ValueError("native character transport")


def seven_sql(precision, state, target="postgres"):
    import _pietto_results_product as product

    quote = '"' if target == "postgres" else "`"

    def field(name):
        return quote + name + quote

    hint = "/*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ "
    return (
        "SELECT "
        + (hint if target == "mysql" else "")
        + ", ".join(
            field("s0") + "." + field(name) + " AS " + field(label)
            for name, label in zip(
                product.TEMPORAL_NAMES, product.TEMPORAL_LABELS, strict=True
            )
        )
        + " FROM "
        + field("public" if target == "postgres" else "phase66")
        + "."
        + field("p68seven" + str(precision) + "_" + state)
        + " AS "
        + field("s0")
    )
