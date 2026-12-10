"""Independent data-only consumption of S08 native premise records."""

from typing import Any, cast


def require(condition, category):
    if not condition:
        raise ValueError("S08_RECORD_" + category)


def native_statements(record):
    """Independent event partition; variable bounded fetches, real binary EOF."""
    groups = []
    binary = False
    for event in record["events"]:
        require(event["connection"] in ("data", "control"), "CONNECTION_KIND")
        if event["connection"] != "data":
            continue
        require(event["session"] == record["session"], "NATIVE_SESSION")
        name = event["event"]
        if name == "get_rows.call":
            binary = event["value"]["binary"]
        if name.startswith("get_rows.") and not binary:
            continue
        if name.startswith("cmd_query."):
            continue
        if name == "cmd_stmt_prepare.call":
            groups.append([])
        require(bool(groups), "UNOWNED_NATIVE_EVENT")
        groups[-1].append(event)
    require(len(groups) == len(record["statements"]), "STATEMENT_DENOMINATOR")
    result = []
    for supplied, events in zip(record["statements"], groups, strict=True):

        def values(name):
            return [e["value"] for e in events if e["event"] == name]

        require(values("cmd_stmt_prepare.call") == [supplied["sql"]], "PREPARE_SQL")
        prepared = cast(dict[str, Any], supplied["prepared"])
        require(
            type(prepared) is dict and values("cmd_stmt_prepare.return") == [prepared],
            "PREPARE_RETURN",
        )
        sid = prepared["statement_id"]
        require(
            type(sid) is int and sid > 0 and prepared["warning_count"] == 0,
            "PREPARED_ID",
        )
        args = supplied["arguments"]
        require(
            prepared["num_params"] == len(args) == len(prepared["parameters"]),
            "PARAMETER_OCCURRENCES",
        )
        execute = dict(
            statement_id=sid, data=args, parameters=prepared["parameters"], flags=0
        )
        require(values("cmd_stmt_execute.call") == [execute], "EXECUTE_IDENTITY")
        encodings = values("make_stmt_execute.call")
        require(
            len(encodings) == 1
            and encodings[0]
            == dict(
                execute,
                charset="utf8mb4",
                long_data_used={},
                query_attrs=[],
                converter_str_fallback=False,
            ),
            "ENCODING_INPUT",
        )
        packet = values("make_stmt_execute.return")
        require(len(packet) == 1 and type(packet[0]) is str, "NATIVE_PACKET")
        prefix = sid.to_bytes(4, "little").hex()
        require(packet[0].startswith(prefix + "0001000000"), "EXECUTE_PACKET_HEADER")
        sends = values("_send_cmd.call")
        require(values("_send_cmd.return") == sends, "SEND_TERMINALS")
        expected_sends = [
            dict(command=22, payload=supplied["sql"], expect_response=True),
            dict(command=23, payload=packet[0], expect_response=True),
        ]
        closed = supplied["close_send"] == "COMPLETE_NO_ACK"
        if closed:
            expected_sends.append(
                dict(command=25, payload=prefix, expect_response=False)
            )
            require(
                values("cmd_stmt_close.call")
                == values("cmd_stmt_close.return")
                == [sid],
                "CLOSE_SEND",
            )
        else:
            require(
                supplied["close_send"] == "NOT_SENT_CONNECTION_DISCARDED"
                and not values("cmd_stmt_close.call"),
                "DISCARD_CLOSE",
            )
        require(sends == expected_sends and supplied["closed"], "COMMAND_DENOMINATOR")
        meta, eof = supplied["metadata"], supplied["metadata_eof"]
        require(
            values("cmd_stmt_execute.return") == [[len(meta), meta, eof]],
            "RESULT_METADATA",
        )
        require(
            eof["warning_count"] == 0
            and eof["status_flag"] & (1 | 8192 | 8) == (1 | 8192),
            "METADATA_EOF",
        )
        calls, pulls = values("get_rows.call"), values("get_rows.return")
        require(
            len(calls) == len(pulls) and all(type(p) is dict for p in pulls),
            "FETCH_DENOMINATOR",
        )
        for call, pull in zip(calls, pulls, strict=True):
            require(
                call["binary"] is True
                and call["columns"] == meta
                and type(call["count"]) is int
                and 0 < call["count"] <= record["batch_rows"]
                and len(pull["rows"]) <= call["count"],
                "BOUNDED_BINARY_FETCH",
            )
        terminals = [p["eof"] for p in pulls if p["eof"] is not None]
        if supplied["terminal"] is not None:
            require(
                terminals == [supplied["terminal"]]
                and pulls[-1]["eof"] == supplied["terminal"],
                "ACTUAL_EOF",
            )
            require(
                supplied["terminal"]["warning_count"] == 0
                and supplied["terminal"]["status_flag"] & (1 | 8192 | 8) == (1 | 8192),
                "EOF_PROFILE",
            )
        else:
            require(not terminals and not closed, "UNREAD_TERMINAL")
        expected_events = [
            "cmd_stmt_prepare.call",
            "_send_cmd.call",
            "_send_cmd.return",
            "cmd_stmt_prepare.return",
            "cmd_stmt_execute.call",
            "make_stmt_execute.call",
            "make_stmt_execute.return",
            "_send_cmd.call",
            "_send_cmd.return",
            "cmd_stmt_execute.return",
        ]
        expected_events += [
            n for _ in pulls for n in ("get_rows.call", "get_rows.return")
        ]
        if closed:
            expected_events += [
                "cmd_stmt_close.call",
                "_send_cmd.call",
                "_send_cmd.return",
                "cmd_stmt_close.return",
            ]
        require([e["event"] for e in events] == expected_events, "NATIVE_EVENT_ORDER")
        result.append(
            dict(
                sql=bytes.fromhex(supplied["sql"]),
                arguments=args,
                metadata=meta,
                rows=[r for p in pulls for r in p["rows"]],
                terminal=supplied["terminal"],
                purpose=supplied["purpose"],
            )
        )
    return result


def check_controls(records, expected):
    require([r["kind"] for r in records] == expected, "CONTROL_DENOMINATOR")
    for r in records:
        kind, outcome = r["kind"], r["outcome"]
        require(
            r["control_joined"]
            and r.get("test_thread_joined", True)
            and len(r["sessions_gone"]) == 2
            and all(v[-1] == 0 for v in r["sessions_gone"].values()),
            "CONTROL_CLEANUP",
        )
        require(
            outcome["cleanup"] in ("LOCAL_CLOSED_REMOTE_UNOBSERVED", "FAILED"),
            "CONTROL_LOCAL_TERMINAL",
        )
        if kind == "late_cancel":
            require(
                outcome["delivery"] == "COMPLETE"
                and outcome["transaction"] == "COMMIT_ACK"
                and r["cancel_return"]["late"]
                and not outcome["cancel_sent"],
                "LATE_CANCEL",
            )
        elif kind == "early_close":
            require(
                outcome["delivery"] == "INCOMPLETE"
                and outcome["source"] != "NOT_STARTED"
                and len(r["rows"]) == 1,
                "EARLY_CLOSE",
            )
        else:
            require(
                r.get("failure")
                and outcome["delivery"] == "FAILED"
                and outcome["primary"] is not None,
                "CONTROL_FAILURE",
            )
        if kind in ("replace_transaction", "commit_loss", "rollback_loss"):
            require(outcome["transaction"] == "UNKNOWN", "UNKNOWN_TRANSACTION")
        if kind.startswith("blocked_"):
            require(
                any(
                    i["kind"] == "actual_native_lock_wait" and i["wait_edges"] > 0
                    for i in r["interventions"]
                ),
                "ACTUAL_BLOCKED_WAIT",
            )
            require(
                outcome["cancel_requested"]
                and outcome["cancel_sent"]
                and any(
                    e[0] == "kill_query_send_returned" for e in r["control_events"]
                ),
                "OWNED_KILL",
            )
        if kind in ("blocked_deadline", "slow_consumer"):
            require(
                r["deadline_expired"] and outcome["cancel_requested"], "ACTUAL_DEADLINE"
            )
        if kind == "prepare_error":
            require(
                r["failure"]["errno"] == 1356
                and r["failure"]["sqlstate"] == "HY000"
                and not r["rows"],
                "NATIVE_PREPARE_ERROR",
            )
        if kind == "close_send_error":
            require(
                any(
                    e["phase"] == "statement_close" for e in outcome["cleanup_failures"]
                ),
                "CLOSE_SEND_FAILURE",
            )
