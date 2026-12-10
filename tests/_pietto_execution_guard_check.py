"""Fresh-root, data-only guard evidence checks; never native execution authority."""

from _pietto_execution_source_assurance_check import (
    value,
)
from _pietto_execution_source_assurance_probe import s01


def need(condition, category):
    if not condition:
        raise ValueError("S07_RECORD_" + category)


def scalar(item):
    decoded = value(item)
    need(s01.scalar(decoded) == item, "SCALAR_ENCODING")
    return decoded


def check_statement_inventory(record):
    statements = record["statements"]
    need(type(statements) is list, "STATEMENT_INVENTORY")
    if record["route"] == "postgres_rows":
        cursors = record["cursors"]
        need(
            [c["ordinal"] for c in cursors] == list(range(len(cursors))),
            "CURSOR_INVENTORY",
        )
        need(
            all(c["closed"] and c["session"] == record["session"] for c in cursors),
            "CURSOR_TERMINAL",
        )
        expected = [i for c in cursors for i in c["statements"]]
        need(
            sorted(expected) == list(range(len(statements)))
            and len(expected) == len(set(expected)),
            "CURSOR_STATEMENTS",
        )
        need(
            [s["ordinal"] for s in statements] == list(range(len(statements))),
            "STATEMENT_ORDER",
        )
        for statement in statements:
            need(
                statement["closed"]
                and type(statement["cursor"]) is int
                and 0 <= statement["cursor"] < len(cursors),
                "STATEMENT_CLOSE",
            )
            need(
                statement["ordinal"] in cursors[statement["cursor"]]["statements"],
                "STATEMENT_CURSOR",
            )
            need(
                statement.get("execute_returned") or statement.get("error"),
                "STATEMENT_TERMINAL",
            )
            if statement.get("execute_returned"):
                need(statement["native_status"] in (1, 2), "PG_NATIVE_STATUS")
                fetched = [row for pull in statement["fetches"] for row in pull["rows"]]
                if statement["native_status"] == 2:
                    need(len(fetched) <= statement["native_rows"], "PG_FETCH_COVERAGE")
        need(record["control_joined"] and record["session_gone"], "SESSION_TERMINAL")
    else:
        need(record["closed"] and record["session_gone"], "SESSION_TERMINAL")
        need(record["statement_count"] == len(statements), "STATEMENT_INVENTORY")
        operations = record["operations"]
        need(
            [op["ordinal"] for op in operations] == list(range(len(operations)))
            and all(op["state"] == "terminal" for op in operations),
            "OPERATION_INVENTORY",
        )
        queries = [op for op in operations if op["kind"] == "query"]
        controls = [op for op in operations if op["kind"] == "control"]
        need(
            [s["operation"] for s in statements] == [op["ordinal"] for op in queries],
            "QUERY_OPERATION_COVERAGE",
        )
        need(
            [c["sql"] for c in record["controls"]]
            == [op["sql"] for op in controls if op.get("returned")],
            "CONTROL_OPERATION_COVERAGE",
        )
        for statement, operation in zip(statements, queries, strict=True):
            need(
                statement["sql"] == operation["sql"]
                and statement["parameters"] == operation["arguments"]
                and operation["closed"],
                "OPERATION_CORRESPONDENCE",
            )
        for statement in statements:
            need(statement["statement_cleanup"] == "close_returned", "STATEMENT_CLOSE")
            need(
                statement.get("error")
                or statement["source_terminal"]
                in (
                    "NORMAL",
                    "native_rowset_eof",
                    "arrow_StopIteration",
                    "empty_fetchmany",
                ),
                "STATEMENT_TERMINAL",
            )
        need(
            record["controls"]
            and record["controls"][-1]["sql"] in ("COMMIT", "ROLLBACK")
            and record["controls"][-1]["returned"],
            "TRANSACTION_TERMINAL",
        )


def check_worker_denominator(record, cases, controls):
    need([a["case"] for a in record["attempts"]] == list(cases), "WORKER_CASES")
    need(
        [a["control"] for a in record.get("control_attempts", [])] == list(controls),
        "WORKER_CONTROLS",
    )
    for item in record.get("control_attempts", []):
        if item["control"] == "writer_version":
            need("new_attempt" in item, "WRITER_NEW_ATTEMPT")
            later = item["new_attempt"]
            check_statement_inventory(later)
            need(
                later["session"] != item["session"] and later.get("damage_rejections"),
                "WRITER_NEW_SESSION",
            )
    for item in record["attempts"]:
        if item["case"] == "ordinary_tied_subject":
            need("same_snapshot_tie_contrast" in item, "TIE_REFERENCE")
            check_tie_contrast(item["same_snapshot_tie_contrast"], record["route"])


def check_tie_contrast(record, route):
    pg = route != "mysql_rows"
    context_sql = (
        "SELECT pg_backend_pid(),current_user,current_setting('transaction_isolation'),current_setting('transaction_read_only'),pg_current_xact_id()::text"
        if pg
        else "SELECT VERSION(),@@transaction_isolation,@@character_set_connection,CURRENT_USER(),CONNECTION_ID()"
    )
    need(
        record["closed"]
        and record["session_close_observations"]
        and record["session_close_observations"][-1] == 0,
        "TIE_SESSION_CLOSE",
    )
    need(
        [c["sql"] for c in record["controls"]]
        == [
            "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY"
            if pg
            else "START TRANSACTION READ ONLY",
            "COMMIT",
        ]
        and all(c["returned"] for c in record["controls"]),
        "TIE_TRANSACTION",
    )
    need(
        len(record["contexts"]) == 2 and len(record["statements"]) == 2,
        "TIE_STATEMENTS",
    )
    for raw in record["contexts"] + record["statements"]:
        need(
            not raw.get("error")
            and raw["source_terminal"]
            in ("native_rowset_eof", "arrow_StopIteration", "empty_fetchmany")
            and raw["statement_cleanup"] == "close_returned",
            "TIE_NATIVE_TERMINAL",
        )
    contexts = []
    for raw in record["contexts"]:
        s01.verify_submission(raw, context_sql, [], route)
        need(
            not raw.get("error")
            and raw["statement_cleanup"] == "close_returned"
            and len(raw["actual"]) == 1,
            "TIE_CONTEXT",
        )
        contexts.append([scalar(v) for v in raw["actual"][0]])
        if not pg:
            need(
                raw["native"]["terminal"]["packet"]["status_flag"] & 8192,
                "TIE_READ_ONLY",
            )
    need(
        contexts[0] == contexts[1]
        and (
            contexts[0][:3] if pg else [contexts[0][4], contexts[0][3], contexts[0][1]]
        )
        == [
            record["session"],
            "pietto_query" if pg else "pietto_query@%",
            "repeatable read" if pg else "REPEATABLE-READ",
        ],
        "TIE_SAME_CONTEXT",
    )
    if pg:
        need(contexts[0][3] == "on" and bool(contexts[0][4]), "TIE_NATIVE_TRANSACTION")
    else:
        need(contexts[0][2] == "utf8mb4", "TIE_NATIVE_ENCODING")
    q = '"' if pg else "`"

    def field(name):
        return q + name + q

    relation = field("public" if pg else "phase66") + "." + field("phase66 rhs é")
    identity, key = field("order.id"), field("key value")
    for i, raw in enumerate(record["statements"]):
        order = key + (",token" if i == 0 else "," + identity + ",token")
        sql = (
            "SELECT "
            + identity
            + ","
            + key
            + " FROM "
            + relation
            + " ORDER BY "
            + order
            + " LIMIT 2"
        )
        s01.verify_submission(raw, sql, [], route)
        rows = [[scalar(v) for v in row] for row in raw["actual"]]
        need(
            not raw.get("error")
            and raw["statement_cleanup"] == "close_returned"
            and rows == ([[1, 0], [2, 0]] if i == 0 else [[1, 0], [1, 0]]),
            "TIE_NATIVE_VALUES",
        )
