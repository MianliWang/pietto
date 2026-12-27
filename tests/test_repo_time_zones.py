"""The generated time zone list equals its generation, which refuses unsafe input."""

from __future__ import annotations

import re
import struct
import sys
from datetime import datetime, timedelta
from pathlib import Path
from types import SimpleNamespace
from zoneinfo import ZoneInfo

import pytest
import tzdata

from scripts import gen_time_zones

HOUR = 3600


def _tzif(changes: list[tuple[int, int]], footer: bytes = b"") -> bytes:
    """A TZif file (RFC 9636) of UTC until each (time, offset) of ``changes``."""

    def block(times: bytes, kinds: bytes, offsets: list[int]) -> bytes:
        counts = (0, 0, 0, len(kinds), len(offsets), 4)
        header = struct.pack(">4sc15x6l", b"TZif", b"2", *counts)
        types = b"".join(struct.pack(">lBB", offset, 0, 0) for offset in offsets)
        return header + times + kinds + types + b"LMT\0"

    offsets = [0, *(offset for _, offset in changes)]
    times = struct.pack(f">{len(changes)}q", *(time for time, _ in changes))
    kinds = bytes(range(1, len(offsets)))
    return block(b"", b"", [0]) + block(times, kinds, offsets) + b"\n" + footer + b"\n"


def _package(
    root: Path, monkeypatch: pytest.MonkeyPatch, zones: dict[str, bytes]
) -> None:
    """Put a ``tzdata`` package of ``zones`` in place of the installed one."""

    for name, data in zones.items():
        (root / "zoneinfo" / name).parent.mkdir(parents=True, exist_ok=True)
        (root / "zoneinfo" / name).write_bytes(data)
    (root / "zones").write_text("\n".join(zones), encoding="ascii")
    package = SimpleNamespace(
        __file__=str(root / "__init__.py"), __version__="2026.1", IANA_VERSION="2026a"
    )
    monkeypatch.setitem(sys.modules, "tzdata", package)


def test_the_time_zone_list_equals_its_generation() -> None:
    assert gen_time_zones.main(["--check"]) == 0


def test_a_changed_time_zone_list_fails_the_check(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    _package(tmp_path / "tzdata", monkeypatch, {"UTC": _tzif([])})
    monkeypatch.setattr(gen_time_zones, "REPO_ROOT", tmp_path)
    target = tmp_path / gen_time_zones.TARGET
    assert gen_time_zones.main(["--check"]) == 1  # no file yet
    target.parent.mkdir(parents=True)
    assert gen_time_zones.main([]) == 0
    assert gen_time_zones.main(["--check"]) == 0
    target.write_bytes(target.read_bytes().replace(b"UTC", b"UTD"))
    assert gen_time_zones.main(["--check"]) == 1
    assert "differs from its generation" in capsys.readouterr().err


def test_offset_changes_reads_the_transitions_and_the_rule_after_them() -> None:
    # The second transition keeps the offset, as one that changes only the abbreviation.
    zone = _tzif([(0, HOUR), (50 * HOUR, HOUR), (90 * HOUR, 0)])
    assert gen_time_zones.offset_changes(zone) == [0, 90 * HOUR]
    # Summer time from day 10 to day 200 of each year, at 02:00 local time.
    rule = _tzif([(0, 0)], b"AAA0BBB,J10/2,J200/2")
    assert gen_time_zones.offset_changes(rule) == [
        (9 * 24 + 2) * HOUR,
        (199 * 24 + 1) * HOUR,
    ]


@pytest.mark.parametrize(
    "zone",
    [
        _tzif([(0, HOUR), (48 * HOUR - 1, 0)]),
        # The rule alone, and the seam between the last transition and the rule.
        _tzif([(0, 0)], b"AAA0BBB,J10/2,J11/2"),
        _tzif([(8 * 24 * HOUR, -HOUR)], b"AAA1BBB,J10/2,J200/2"),
    ],
)
def test_two_offset_changes_within_48_hours_fail_the_generation(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, zone: bytes
) -> None:
    _package(tmp_path, monkeypatch, {"UTC": _tzif([]), "Test/Close": zone})
    with pytest.raises(SystemExit, match="Test/Close changes its offset twice"):
        gen_time_zones.time_zones()


def test_changes_48_hours_apart_pass(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    zone = _tzif([(0, HOUR), (48 * HOUR, 0)])
    _package(tmp_path, monkeypatch, {"UTC": _tzif([]), "Test/Apart": zone})
    assert '    "Test/Apart",\n    "UTC",\n' in gen_time_zones.time_zones()


@pytest.mark.parametrize(
    ("zones", "message"),
    [
        ({"UTC": _tzif([]), "O'Higgins": _tzif([])}, "unexpected zone name"),
        ({"Test/Only": _tzif([])}, "no UTC"),
    ],
)
def test_an_unexpected_name_or_no_utc_fails_the_generation(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    zones: dict[str, bytes],
    message: str,
) -> None:
    _package(tmp_path, monkeypatch, zones)
    with pytest.raises(SystemExit, match=message):
        gen_time_zones.time_zones()


def test_a_repeated_name_fails_the_generation(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    _package(tmp_path, monkeypatch, {"UTC": _tzif([])})
    (tmp_path / "zones").write_text("UTC\nUTC", encoding="ascii")
    with pytest.raises(SystemExit, match="repeats a name"):
        gen_time_zones.time_zones()


def _offsets_from_1970(package: Path, name: str) -> list[tuple[int, timedelta | None]]:
    file = package / "zoneinfo" / name
    changes = gen_time_zones.offset_changes(file.read_bytes())
    with file.open("rb") as data:
        zone = ZoneInfo.from_file(data)
    return [
        (time, datetime.fromtimestamp(time, zone).utcoffset())
        for time in (0, *changes)
        if time >= 0
    ]


def test_postgres_gets_the_zones_that_its_abbreviations_hide() -> None:
    # A name of the list that PostgreSQL reads as an abbreviation, and where IANA links it.
    package = Path(tzdata.__file__).parent
    links = {
        fields[2]: fields[1]
        for line in (package / "zoneinfo" / "tzdata.zi").read_text("ascii").splitlines()
        if len(fields := line.split()) == 3 and fields[0] == "L"
    }
    source = Path("rust/crates/pietto-sql/src/sql/time_zones.rs")
    text = (gen_time_zones.REPO_ROOT / source).read_text("utf-8")
    table = text.partition("POSTGRES_ZONES")[2].partition("];")[0]
    pairs = dict(re.findall(r'\("(\w+)", "([\w/]+)"\)', table))
    # PostgreSQL reads such a name by itself where the server has no file of the zone.
    names = (package / "zones").read_text("ascii").split()
    rules = {name for name in names if re.match(r"[A-Z]{3}\d", name)} - {"GMT0"}
    assert rules == {"CST6CDT", "EST5EDT", "MST7MDT", "PST8PDT"}
    linked = {name: pairs[name] for name in pairs.keys() - rules}
    assert sorted(linked) == ["CET", "EET", "EST", "HST", "MET", "MST", "WET"]
    assert linked == {name: links[name] for name in linked}
    for name in rules:
        assert _offsets_from_1970(package, name) == _offsets_from_1970(
            package, pairs[name]
        )
