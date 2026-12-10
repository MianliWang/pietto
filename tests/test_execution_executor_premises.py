"""Offline report damages; synthetic records are never native support evidence."""

from contextlib import contextmanager
import io
import json
import os
import subprocess
from copy import deepcopy
import importlib.util
from pathlib import Path
import sys
from typing import Any, cast

import pytest

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location(
    "pietto_phase68_executor_premise", ROOT / "scripts/phase68_executor_premise.py"
)
assert SPEC is not None and SPEC.loader is not None
PROBE = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = PROBE
SPEC.loader.exec_module(PROBE)
p = cast(Any, PROBE)
c = p.helper("_pietto_execution_cases")


def test_source_oracle_keeps_duplicates_null_and_float_bits():
    expected = c.expected_rows("carriers_populated", "postgres_rows")
    assert len(expected) == 2 and expected[0] == expected[1]
    changed = deepcopy(expected)
    changed[0][2]["bits"] = "0000000000000000"
    assert not p.check_values(
        {"actual": changed}, "carriers_populated", "postgres_rows"
    )
    assert p.scalar(-0.0) != p.scalar(0.0)
    from uuid import UUID

    identifier = "00112233445566778899aabbccddeeff"
    # psycopg and the pinned ADBC driver read uuid as UUID; MySQL reads bytes.
    for route, native in (
        ("postgres_rows", UUID(hex=identifier)),
        ("postgres_adbc", UUID(hex=identifier)),
        ("mysql_rows", bytes.fromhex(identifier)),
    ):
        assert c.expected_rows("carriers_populated", route)[0][6] == p.scalar(native)


# These exercise the exact pump used by run_child, with owned real OS pipes.


def wire(message):
    return json.dumps(message, ensure_ascii=False).encode("utf-8") + b"\n"


@contextmanager
def owned_control_child(code, *, pass_fds=()):
    child = subprocess.Popen(
        [sys.executable, "-I", "-c", code],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        bufsize=0,
        pass_fds=pass_fds,
    )
    try:
        yield child
    finally:
        if child.poll() is None:
            child.kill()
            child.wait(timeout=2)
        for stream in (child.stdin, child.stdout, child.stderr):
            assert stream is not None
            stream.close()


def coalesced_child():
    together = wire({"event": "observation", "record": {"ordinal": 1}}) + wire(
        {"event": "empty_rows"}
    )
    terminal = wire({"event": "result", "records": []})
    return (
        "import os,sys,json\n"
        f"os.write(1, {together!r})\n"
        "assert json.loads(sys.stdin.buffer.readline()) == {'ack': 'empty_rows'}\n"
        "os.write(2, b'bounded diagnostic')\n"
        f"os.write(1, {terminal!r})\n"
    )


def ack_dispatch(child, received):
    def dispatch(message):
        received.append(message["event"])
        if message["event"] == "empty_rows":
            assert received == ["observation", "empty_rows"]
            p._send_control(child, {"ack": "empty_rows"})

    return dispatch


def test_real_control_pump_drains_coalesced_requests_before_waiting_for_ack():
    received = []
    with owned_control_child(coalesced_child()) as child:
        stderr = p._pump_child(child, ack_dispatch(child, received), seconds=3)
        assert child.returncode == 0
        assert stderr == b"bounded diagnostic"
    assert received == ["observation", "empty_rows", "result"]


def test_old_buffered_policy_fails_the_same_coalesced_ack_protocol(monkeypatch):
    received = []
    with owned_control_child(coalesced_child()) as child:
        assert isinstance(child.stdout, io.FileIO)
        with p.selectors.DefaultSelector() as ready:
            ready.register(child.stdout, p.selectors.EVENT_READ)
            assert ready.select(3), "coalesced write barrier"
        old_reader = io.TextIOWrapper(io.BufferedReader(child.stdout), encoding="utf-8")
        original_read = os.read
        descriptor = child.stdout.fileno()

        def buffered_policy(fd, count):
            return (
                old_reader.readline().encode("utf-8")
                if fd == descriptor
                else original_read(fd, count)
            )

        with monkeypatch.context() as patch:
            patch.setattr(p.os, "read", buffered_policy)
            with pytest.raises(TimeoutError, match="control timeout"):
                p._pump_child(child, ack_dispatch(child, received), seconds=1)
        assert received == ["observation"]
        assert child.poll() is not None
        old_reader.close()


def test_real_control_pump_retains_fragmented_utf8_until_complete(monkeypatch):
    frame = wire({"event": "empty_rows", "note": "雪😀"})
    split = frame.index("雪".encode("utf-8")) + 1
    first, second = frame[:split], frame[split:]
    barrier_read, barrier_write = os.pipe()
    received, partial = [], []
    code = (
        "import os,sys,json\n"
        f"os.write(1, {first!r})\n"
        f"assert os.read({barrier_read}, 1) == b'g'\n"
        f"os.write(1, {second!r})\n"
        "assert json.loads(sys.stdin.buffer.readline()) == {'ack': 'empty_rows'}\n"
        f"os.write(1, {wire({'event': 'result', 'records': []})!r})\n"
    )
    try:
        with owned_control_child(code, pass_fds=(barrier_read,)) as child:
            assert child.stdout is not None
            descriptor = child.stdout.fileno()
            original_read = os.read

            def observe_partial(fd, count):
                data = original_read(fd, count)
                if fd == descriptor and data == first:
                    assert not received
                    partial.append(True)
                    os.write(barrier_write, b"g")
                return data

            def dispatch(message):
                received.append(message)
                if message["event"] == "empty_rows":
                    assert partial == [True]
                    assert message["note"] == "雪😀"
                    p._send_control(child, {"ack": "empty_rows"})

            with monkeypatch.context() as patch:
                patch.setattr(p.os, "read", observe_partial)
                p._pump_child(child, dispatch, seconds=3)
            assert child.returncode == 0
    finally:
        os.close(barrier_read)
        os.close(barrier_write)
    assert [m["event"] for m in received] == ["empty_rows", "result"]


@pytest.mark.parametrize(
    "suffix,error",
    [(b"", "missing terminal"), (b'{"event":', "incomplete control frame")],
)
def test_real_control_eof_drains_frames_but_cannot_invent_completion(suffix, error):
    payload = wire({"event": "observation", "record": {"ordinal": 1}}) + suffix
    received = []
    with owned_control_child(f"import os; os.write(1, {payload!r})") as child:
        with pytest.raises(RuntimeError, match=error):
            p._pump_child(
                child, lambda message: received.append(message["event"]), seconds=3
            )
        assert child.poll() is not None
    assert received == ["observation"]


def test_real_control_timeout_and_broken_peer_reap_without_inventing_ack():
    received = []
    with owned_control_child("import os; os.read(0, 1)") as child:
        with pytest.raises(TimeoutError, match="control timeout"):
            p._pump_child(child, received.append, seconds=0.2)
        assert child.poll() is not None
    assert received == []
    payload = wire({"event": "empty_rows"})
    with owned_control_child(
        f"import os; os.close(0); os.write(1, {payload!r})"
    ) as child:
        with pytest.raises(BrokenPipeError):
            p._pump_child(
                child,
                lambda message: p._send_control(child, {"ack": message["event"]}),
                seconds=3,
            )
        assert child.poll() is not None


def test_control_stderr_is_drained_bounded_and_primary_failure_survives():
    with owned_control_child(
        "import os; os.write(2, b'x' * 8192); os.read(0, 1)"
    ) as child:
        with pytest.raises(RuntimeError, match="stderr limit"):
            p._pump_child(child, lambda message: None, seconds=3)
        assert child.poll() is not None
    payload = wire({"event": "worker_error", "failure": {"type": "controlled"}})
    with owned_control_child(
        f"import os; os.write(1, {payload!r}); os.read(0, 1)"
    ) as child:

        def fail(message):
            raise ValueError("primary marker")

        with pytest.raises(ValueError, match="primary marker"):
            p._pump_child(child, fail, seconds=3)
        assert child.poll() is not None


def test_adbc_type_metadata_is_explicitly_encoded_before_report_byte_limits():
    class ArrowType:
        def __str__(self):
            return "int64"

    class Field:
        name = "value"
        type = ArrowType()
        nullable = True
        metadata = None

    closed = []

    class Reader:
        schema = [Field()]

        def read_next_batch(self):
            raise StopIteration

        def close(self):
            closed.append("reader")

    class Cursor:
        description = [("value", ArrowType(), None, None, None, None, None)]
        rowcount = -1

        def execute(self, operation, parameters=None):
            assert operation == "SELECT typed_empty"
            assert parameters is None

        def fetch_record_batch(self):
            return Reader()

        def close(self):
            closed.append("cursor")

    class Connection:
        def cursor(self, **options):
            assert options["adbc_stmt_kwargs"]["adbc.postgresql.use_copy"] is True
            return Cursor()

    driver = object.__new__(p.Driver)
    driver.route = "postgres_adbc"
    driver.config = {"password": "test-only"}
    driver.connection = Connection()
    record, actual = driver.query("SELECT typed_empty")
    assert record["metadata"] == [["value", "int64", None, None, None, None, None]]
    assert record["rowcount_observed"] == -1
    assert record["source_terminal"] == "arrow_StopIteration"
    assert actual == [] and closed == ["reader", "cursor"]
    assert json.loads(json.dumps(record))["metadata"] == record["metadata"]
