"""Say which faults of a server that Pietto's SQL works around are gone from a release.

``server_faults.toml`` beside this file has one row for each fault. For each row of the
server's family this script starts from an empty database, runs the row's ``setup``, then
its ``statement`` and its ``repaired`` text, and compares both with ``expected``::

    python scripts/server_faults.py mysql
    python scripts/server_faults.py postgres --image IMAGE NAME ...

It prints one line for each row: ``there`` where the statement still gives something else,
``gone`` where it gives the expected rows, ``REPAIR FAILS`` where Pietto's own text does not.
A public statement also runs under two more settings: ``WITHHOLD`` says that it lost its
connection, so its row may not hold it. The script exits with 1 where a line says one of
these two, and with 2 where a setup fails or no server runs.
The default image is the accepted release's (``tests/phase66_target_pins.json``); it must be
on this computer. The script starts one container without a network, talks to the client in
it and removes it. It needs docker and nothing outside the standard library.
"""

from __future__ import annotations

import argparse
import json
import re
import secrets
import subprocess
import sys
import time
import tomllib
from pathlib import Path
from typing import Any, NoReturn

TABLE = Path(__file__).with_suffix(".toml")
PINS = TABLE.parent.parent / "tests/phase66_target_pins.json"
FAMILIES = {
    "mysql": (
        ["-e", "MYSQL_ROOT_HOST=%", "-e", "MYSQL_ALLOW_EMPTY_PASSWORD=1"],
        "mysql -h 127.0.0.1 -u root --default-character-set=utf8mb4 --batch --skip-column-names",
        "DROP DATABASE IF EXISTS probe; CREATE DATABASE probe;",
        ["-D", "probe"],
        ["SET SESSION big_tables = ON;", "SET SESSION tmp_table_size = 1024;"],
    ),
    "postgres": (
        ["-e", "POSTGRES_HOST_AUTH_METHOD=trust"],
        "psql -h 127.0.0.1 -U postgres -X -q -A -t -F \t -P null=NULL -v ON_ERROR_STOP=1 -v VERBOSITY=sqlstate",
        "DROP DATABASE IF EXISTS probe;\nCREATE DATABASE probe;",
        ["-d", "probe"],
        [],
    ),
}
STARTS = 240  # seconds that a server may take to start
REPAIR_FAILS, SETUP_FAILS, WITHHOLD = "REPAIR FAILS", "SETUP FAILS", "WITHHOLD"
LOST = {"ERROR 2013", "ERROR (no answer)"}


def stop(reason: str) -> NoReturn:
    print(reason, file=sys.stderr)
    raise SystemExit(2)


def read(table: Path) -> list[dict[str, Any]]:
    return tomllib.loads(table.read_text(encoding="utf-8"))["fault"]


class Server:
    """A container of ``image`` that answers: ``ready`` starts one, and another once it is gone."""

    def __init__(self, family: str, image: str) -> None:
        self.environment, client, self.fresh, self.database, self.settings = FAMILIES[
            family
        ]
        self.client, self.image = client.split(" "), image
        self.name = "pietto-server-faults-" + secrets.token_hex(4)

    def docker(self, *args: str, text: str = "") -> tuple[bool, str]:
        try:
            done = subprocess.run(
                ["docker", *args],
                input=text,
                capture_output=True,
                text=True,
                check=False,
            )
        except OSError as error:
            stop(f"docker does not run: {error}")
        return done.returncode == 0, done.stderr if done.returncode else done.stdout

    def sql(self, text: str, *args: str) -> list[str]:
        """The rows that ``text`` prints, a line for each, or one line with its error."""
        good, output = self.docker(
            "exec", "-i", self.name, *self.client, *args, text=text
        )
        if good:
            return output.splitlines()
        code = re.search(r"ERROR:? +(\w+)", output)
        return [f"ERROR {code[1] if code else '(no answer)'}"]

    def ready(self) -> None:
        if self.sql("SELECT 1;") == ["1"]:
            return
        self.close()
        good, output = self.docker(
            "run",
            "-d",
            "--pull",
            "never",
            "--network",
            "none",
            "--name",
            self.name,
            *self.environment,
            self.image,
        )
        if not good:
            stop(output.strip())
        answers = (
            0  # an image starts a first server to fill its directory, then the real one
        )
        for _ in range(STARTS):
            answers = answers + 1 if self.sql("SELECT 1;") == ["1"] else 0
            if answers == 3:
                return
            time.sleep(1)
        stop("the server did not start")

    def close(self) -> None:
        self.docker("rm", "-f", "-v", self.name)


def probe(server: Server, fault: dict[str, Any]) -> tuple[str, list[str]]:
    """The state of a row, and what the server returned."""
    server.ready()
    server.sql(server.fresh)
    expected = sorted(fault["expected"])
    seen: list[str] = []
    for part in ("setup", "repaired", "statement"):
        text = "" if part == "setup" else fault.get("session", "")
        seen = sorted(server.sql(text + "\n" + fault.get(part, ""), *server.database))
        if part == "setup" and any(line.startswith("ERROR") for line in seen):
            return SETUP_FAILS, seen
        if part == "repaired" and seen != expected:
            return REPAIR_FAILS, seen
    if not fault.get("withheld"):
        given = {"": seen}
        for setting in server.settings:
            text = "\n".join([fault.get("session", ""), setting, fault["statement"]])
            given[setting] = server.sql(text, *server.database)
        for setting, lines in given.items():
            if set(lines) & LOST:
                return WITHHOLD, [*lines, setting]
    return "gone" if seen == expected else "there", seen


def main(arguments: list[str]) -> int:
    parser = argparse.ArgumentParser(description=(__doc__ or "").split("\n")[0])
    parser.add_argument("server", choices=sorted(FAMILIES))
    parser.add_argument("name", nargs="*", help="the rows to run, or else all")
    parser.add_argument("--image", help="another image than the accepted release's")
    parser.add_argument(
        "--withheld", type=Path, help="a table with the SQL of withheld rows"
    )
    options = parser.parse_args(arguments)
    rows = {row["name"]: row for row in read(TABLE) if row["server"] == options.server}
    if options.withheld:
        given = {row["name"]: row for row in read(options.withheld)}
        rows = {name: row | given.get(name, {}) for name, row in rows.items()}
    if unknown := set(options.name) - set(rows):
        parser.error("no such row: " + ", ".join(sorted(unknown)))
    pin = json.loads(PINS.read_text())["targets"][options.server]
    server = Server(
        options.server, options.image or f"{pin['repository']}@{pin['platform_digest']}"
    )
    states: dict[str, list[str]] = {}
    try:
        server.ready()
        print(server.sql("SELECT version();")[0], flush=True)
        for name in options.name or rows:
            if "statement" not in rows[name]:
                state, seen = "not run", ["its SQL is withheld: see --withheld"]
            else:
                state, seen = probe(server, rows[name])
            states.setdefault(state, []).append(name)
            shown = " | ".join(seen[:5]).replace("\t", " ")[:120]
            print(f"{state:12} {name}: {shown or 'no row'}", flush=True)
    finally:
        server.close()
    for state, names in sorted(states.items()):
        print(
            f"{len(names)} {state}"
            + (": " + ", ".join(names) if state != "there" else "")
        )
    if REPAIR_FAILS in states or WITHHOLD in states:
        return 1
    return 2 if SETUP_FAILS in states else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
