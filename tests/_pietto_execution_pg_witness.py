"""What the PostgreSQL server and the wire show of an installed route's
sessions, for the installed probes: the server's own statement log
(`log_statement = all`) between two manager markers, and a TLS relay in the
campaign process. The relay presents the server's own certificate and key and
verifies the server against that certificate, so the client's TLS and SCRAM
channel binding run as they would against the server. It records only the
protocol's framing and metadata (message types and sizes, statement and
portal names, parameter and RowDescription type OIDs, transaction status,
SQLSTATEs, startup and server parameters, the SCRAM mechanism and binding
flag), with SQL as a digest; never row values, bind values, auth data or
secrets."""

from __future__ import annotations

import hashlib
import os
import re
import selectors
import socket
import ssl
import struct
import subprocess
import threading
import time
from typing import Any

SSL_REQUEST, GSS_REQUEST, CANCEL_REQUEST = 80877103, 80877104, 80877102
LOG_PREFIX = "@%c@%u@ "
LINE = re.compile(r"^@([0-9a-f.]*)@([^@]*)@ ([A-Z]+):  (.*)$")


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()[:16]


def _cstrings(body: bytes, count: int) -> tuple[list[str], bytes]:
    out = []
    for _ in range(count):
        end = body.index(b"\0")
        out.append(body[:end].decode())
        body = body[end + 1 :]
    return out, body


def frontend_event(kind: str, body: bytes, state: dict[str, Any]) -> list[Any]:
    """One frontend message as a JSON event (no values, no secrets)."""
    if kind == "P":
        (name, query), rest = _cstrings(body, 2)
        (count,) = struct.unpack("!h", rest[:2])
        oids = list(struct.unpack("!%dI" % count, rest[2 : 2 + 4 * count]))
        return ["P", name, digest(query.encode()), oids]
    if kind == "B":
        (portal, name), rest = _cstrings(body, 2)
        (formats,) = struct.unpack("!h", rest[:2])
        codes = list(struct.unpack("!%dh" % formats, rest[2 : 2 + 2 * formats]))
        rest = rest[2 + 2 * formats :]
        (count,) = struct.unpack("!h", rest[:2])
        rest, sizes = rest[2:], []
        for _ in range(count):
            (size,) = struct.unpack("!i", rest[:4])
            sizes.append(size)
            rest = rest[4 + max(size, 0) :]
        (results,) = struct.unpack("!h", rest[:2])
        result_codes = list(struct.unpack("!%dh" % results, rest[2 : 2 + 2 * results]))
        return ["B", portal, name, codes, sizes, result_codes]
    if kind == "E":
        (portal,), rest = _cstrings(body, 1)
        return ["E", portal, struct.unpack("!i", rest[:4])[0]]
    if kind in "DC":
        return [kind, chr(body[0]), body[1:-1].decode()]
    if kind == "Q":
        return ["Q", digest(body[:-1])]
    if kind == "p":
        if state.get("auth") == 10:
            (mechanism,), rest = _cstrings(body, 1)
            first = rest[4:]
            # The GS2 header's channel binding flag only, never the nonce.
            return ["p", "sasl", mechanism, first.split(b",", 1)[0].decode()]
        return ["p", len(body)]
    return [kind] if kind in "SHX" else [kind, len(body)]


def backend_event(kind: str, body: bytes, state: dict[str, Any]) -> list[Any]:
    """One backend message as a JSON event (no row values, no key data)."""
    if kind == "R":
        (code,) = struct.unpack("!i", body[:4])
        state["auth"] = code
        if code == 10:
            return ["R", code, [m.decode() for m in body[4:].split(b"\0") if m]]
        return ["R", code]
    if kind == "S":
        return ["S", *_cstrings(body, 2)[0]]
    if kind == "T":
        (count,) = struct.unpack("!h", body[:2])
        body, fields = body[2:], []
        for _ in range(count):
            (name,), body = _cstrings(body, 1)
            _table, _column, oid, _size, typmod, form = struct.unpack(
                "!IhIhih", body[:18]
            )
            fields.append([name, oid, typmod, form])
            body = body[18:]
        return ["T", fields]
    if kind == "D":
        return ["D", 1, len(body)]
    if kind == "t":
        (count,) = struct.unpack("!h", body[:2])
        return ["t", list(struct.unpack("!%dI" % count, body[2 : 2 + 4 * count]))]
    if kind == "C":
        return ["C", body[:-1].decode()]
    if kind == "Z":
        return ["Z", chr(body[0])]
    if kind in "EN":
        fields = {chr(part[0]): part[1:].decode() for part in body.split(b"\0") if part}
        return [kind, fields.get("V"), fields.get("C")]
    return [kind] if kind in "123nsIK" else [kind, len(body)]


def events(buffer: bytearray, parse, state, out: list[Any]) -> None:
    """Consume every complete message of `buffer` into `out`; DataRows that
    follow each other are counted as one event [D, rows, bytes]."""
    while len(buffer) >= 5:
        (length,) = struct.unpack("!i", buffer[1:5])
        if len(buffer) < 1 + length:
            return
        kind, body = chr(buffer[0]), bytes(buffer[5 : 1 + length])
        del buffer[: 1 + length]
        event = parse(kind, body, state)
        if event[0] == "D" and out and out[-1][0] == "D" and parse is backend_event:
            out[-1] = ["D", out[-1][1] + 1, out[-1][2] + event[2]]
        else:
            out.append(event)


def startup_event(packet: bytes) -> list[Any]:
    (code,) = struct.unpack("!i", packet[4:8])
    if code == CANCEL_REQUEST:
        return ["cancel"]
    parts = packet[8:].split(b"\0")
    pairs = [p.decode() for p in parts[: len(parts) - 2]]
    return [
        "startup",
        code >> 16,
        code & 0xFFFF,
        [pairs[i : i + 2] for i in range(0, len(pairs), 2)],
    ]


def _exact(sock, count: int) -> bytes:
    data = b""
    while len(data) < count:
        chunk = sock.recv(count - len(data))
        if not chunk:
            raise ConnectionError("closed")
        data += chunk
    return data


class Relay:
    """A loopback PostgreSQL relay to `port`; `take()` returns the
    connections since the last call, in accept order."""

    def __init__(self, port: int, certificate: str, key: str):
        self.target = port
        self.server_context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        self.server_context.minimum_version = ssl.TLSVersion.TLSv1_2
        self.server_context.load_cert_chain(certificate, key)
        self.client_context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        self.client_context.check_hostname = False
        self.client_context.load_verify_locations(certificate)
        self.listener = socket.create_server(("127.0.0.1", 0))
        self.port = self.listener.getsockname()[1]
        self.lock = threading.Lock()
        self.records: list[dict[str, Any]] = []
        self.threads: list[threading.Thread] = []
        self.closed = False
        threading.Thread(target=self._accept, daemon=True).start()

    def _accept(self) -> None:
        while not self.closed:
            try:
                client, _ = self.listener.accept()
            except OSError:
                return
            record: dict[str, Any] = {"tls": None, "first": [], "front": [], "back": []}
            thread = threading.Thread(
                target=self._serve, args=(client, record), daemon=True
            )
            with self.lock:
                self.records.append(record)
                self.threads.append(thread)
            thread.start()

    def _serve(self, client, record) -> None:
        upstream = None
        try:
            client.settimeout(60)
            upstream = socket.create_connection(("127.0.0.1", self.target), timeout=60)
            while True:
                head = _exact(client, 8)
                (length, code) = struct.unpack("!ii", head)
                if code in (SSL_REQUEST, GSS_REQUEST):
                    upstream.sendall(head)
                    answer = _exact(upstream, 1)
                    record["first"].append(
                        ["ssl" if code == SSL_REQUEST else "gss", answer.decode()]
                    )
                    if answer != b"N" and (answer, code) != (b"S", SSL_REQUEST):
                        record["first"].append(["unsupported"])
                        return
                    client.sendall(answer)
                    if answer == b"S":
                        upstream = self.client_context.wrap_socket(upstream)
                        client = self.server_context.wrap_socket(
                            client, server_side=True
                        )
                        record["tls"] = [client.version(), client.cipher()[0]]  # pyright: ignore[reportOptionalSubscript]
                    continue
                packet = head + _exact(client, length - 8)
                record["first"].append(startup_event(packet))
                upstream.sendall(packet)
                break
            self._pump(client, upstream, record)
        except (OSError, ValueError, ssl.SSLError, ConnectionError) as error:
            record["error"] = type(error).__name__
        finally:
            for sock in (client, upstream):
                if sock is not None:
                    try:
                        sock.close()
                    except OSError:
                        pass

    def _pump(self, client, upstream, record) -> None:
        state: dict[str, Any] = {}
        buffers = {client: bytearray(), upstream: bytearray()}
        selector = selectors.DefaultSelector()
        selector.register(client, selectors.EVENT_READ)
        selector.register(upstream, selectors.EVENT_READ)
        while True:
            pending = [
                s
                for s in (client, upstream)
                if isinstance(s, ssl.SSLSocket) and s.pending()
            ]
            ready: list[Any] = [
                key.fileobj for key, _ in selector.select(timeout=0 if pending else 300)
            ]
            ready += [s for s in pending if s not in ready]
            if not ready:
                record["end"] = "idle"
                return
            for sock in ready:
                # A TLS record without application data must not block the pump.
                sock.setblocking(False)
                try:
                    data = sock.recv(65536)
                except (ssl.SSLWantReadError, BlockingIOError):
                    continue
                finally:
                    sock.settimeout(60)
                if not data:
                    record["end"] = "client" if sock is client else "server"
                    return
                other = upstream if sock is client else client
                other.sendall(data)
                buffers[sock] += data
                if sock is client:
                    events(buffers[sock], frontend_event, state, record["front"])
                else:
                    events(buffers[sock], backend_event, state, record["back"])

    def take(self, seconds: float = 10) -> list[dict[str, Any]]:
        with self.lock:
            records, threads = self.records, self.threads
            self.records, self.threads = [], []
        for thread in threads:
            thread.join(seconds)
        for record, thread in zip(records, threads):
            if thread.is_alive():
                record["open"] = True
        return records

    def close(self) -> None:
        self.closed = True
        self.listener.close()


def parse_log(lines: list[str], skip: str) -> list[list[Any]]:
    """The log lines of every session but `skip`'s, grouped per session in
    order of first appearance: [user, [[severity, message], ...]]."""
    sessions: dict[str, list[Any]] = {}
    last = None
    for line in lines:
        if line.startswith("\t") and last is not None:
            last[1] += "\n" + line[1:]
            continue
        match = LINE.match(line)
        if match is None:
            last = None
            continue
        sid, user, severity, message = match.groups()
        if user in ("", skip):
            last = None
            continue
        entry = sessions.setdefault(sid, [user, []])
        last = [severity, message]
        entry[1].append(last)
    return list(sessions.values())


class Witness:
    """The statement log and the relay for one probe container."""

    def __init__(self, resources):
        from _pietto_target_conformance_resources import ENDPOINT, clean_environment

        self.resources = resources
        self.port = resources.port
        self.docker = [
            "docker",
            "--config",
            str(resources.docker_config),
            "--host",
            ENDPOINT,
        ]
        self.environment = clean_environment()
        self.count = 0
        manager = resources.manager
        for sql in (
            "ALTER SYSTEM SET log_statement = 'all'",
            "ALTER SYSTEM SET log_connections = 'authorization'",
            f"ALTER SYSTEM SET log_line_prefix = '{LOG_PREFIX}'",
            "SELECT pg_reload_conf()",
        ):
            with manager.cursor() as cursor:
                cursor.execute(sql)
        end = time.monotonic() + 10
        settings = [
            ["log_connections", "authorization", True, None],
            ["log_line_prefix", LOG_PREFIX, True, None],
            ["log_statement", "all", True, None],
        ]
        while self._show() != settings:
            if time.monotonic() > end:
                raise ValueError("WITNESS_LOG_SETTINGS " + repr(self._show()))
            time.sleep(0.1)
        paths = {}
        for name in ("cert", "key"):
            text = resources.docker(
                "exec",
                "--user",
                "postgres",
                resources.container_id,
                "cat",
                "/tmp/s09-" + name + ".pem",
            )
            path = resources.private / ("witness-" + name + ".pem")
            descriptor = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            with os.fdopen(descriptor, "w") as stream:
                stream.write(text + "\n")
            paths[name] = path
        try:
            self.relay = Relay(self.port, str(paths["cert"]), str(paths["key"]))
        finally:
            for path in paths.values():
                path.unlink()

    def _show(self) -> list[Any]:
        """The three settings as the configuration file applies them to new
        sessions (log_connections is fixed at each session's start)."""
        with self.resources.manager.cursor() as cursor:
            cursor.execute(
                "SELECT name, setting, applied, error FROM pg_file_settings"
                " WHERE name IN ('log_statement', 'log_connections', 'log_line_prefix')"
                " ORDER BY name"
            )
            return [list(row) for row in cursor.fetchall()]

    def _mark(self, label: str) -> str:
        self.count += 1
        text = f"pietto-witness {label} {self.count}"
        with self.resources.manager.cursor() as cursor:
            # A LOG message reaches the server log whatever log_statement says.
            cursor.execute("DO $$BEGIN RAISE LOG '" + text + "'; END$$")
        return text

    def log_since(self, since: float, begin: str, end: str) -> list[str]:
        deadline = time.monotonic() + 20
        while True:
            completed = subprocess.run(
                [
                    *self.docker,
                    "logs",
                    "--since",
                    "%.3f" % since,
                    self.resources.container_id,
                ],
                env=self.environment,
                capture_output=True,
                text=True,
                timeout=60,
                check=False,
            )
            lines = (completed.stdout + completed.stderr).splitlines()
            starts = [
                i for i, line in enumerate(lines) if line.endswith("@ LOG:  " + begin)
            ]
            stops = [
                i for i, line in enumerate(lines) if line.endswith("@ LOG:  " + end)
            ]
            if completed.returncode == 0 and len(starts) == len(stops) == 1:
                return lines[starts[0] + 1 : stops[0]]
            if time.monotonic() > deadline:
                raise ValueError(
                    "WITNESS_LOG_MARKERS %r"
                    % (
                        (
                            completed.returncode,
                            len(lines),
                            starts,
                            stops,
                            lines[-4:],
                            completed.stderr[-300:] if completed.returncode else "",
                        ),
                    )
                )
            time.sleep(0.2)

    def observe(self, call, config: dict[str, Any], *, relay: bool = True):
        """Run `call(config)` between two markers, through the relay when
        `relay`; the record gains `witness` = {log, wire}."""
        since = time.time() - 2
        begin = self._mark("begin")
        self.relay.take(0)
        record = call({**config, "port": self.relay.port} if relay else config)
        wire = self.relay.take() if relay else None
        end = self._mark("end")
        log = parse_log(self.log_since(since, begin, end), "pietto_manager")
        record["witness"] = {"log": log, "wire": wire}
        return record

    def close(self) -> None:
        self.relay.close()
