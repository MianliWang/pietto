"""Explicit S08 native product acquisition; ordinary imports do not open a DB."""

import json
import time

from _pietto_execution_source_assurance_probe import manager


def write(path, value):
    path.write_text(json.dumps(value, indent=2) + "\n")


def event(path, record, **charges):
    ledger = json.loads(path.read_text())
    for name, count in charges.items():
        if ledger["used"][name] + count > ledger["limits"][name]:
            raise ValueError("S08_BUDGET:" + name)
        ledger["used"][name] += count
    ledger["events"].append(record)
    write(path, ledger)


def reset_fixture_database(resource):
    """Only the owned fixture namespace, after all earlier product uses ended."""
    manager(resource, "DROP DATABASE phase66")
    manager(
        resource,
        "CREATE DATABASE phase66 CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin",
    )
    manager(resource, "USE phase66")
    manager(resource, "DROP USER IF EXISTS 'pietto_query'@'%' ,'pietto_subset'@'%'")


def worker_process(argv, env, ledger, log, *, origin, group, directory, seconds):
    """Register before release and reap on every failure, including handshake."""
    import subprocess

    started = time.monotonic()
    child = subprocess.Popen(
        argv, env=env, stdin=subprocess.PIPE, stdout=log, stderr=subprocess.STDOUT
    )
    try:
        event(
            ledger,
            dict(
                kind="registered_worker",
                pid=child.pid,
                origin=origin,
                group=group,
                directory=str(directory),
            ),
        )
        if child.stdin is None:
            raise ValueError("S08_WORKER_REGISTRATION_PIPE")
        child.stdin.write(b"1")
        child.stdin.close()
        return child.wait(timeout=seconds)
    finally:
        if child.poll() is None:
            child.terminate()
            try:
                child.wait(timeout=10)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait(timeout=5)
        if child.stdin is not None:
            child.stdin.close()
        event(
            ledger,
            dict(
                kind="worker_reaped",
                pid=child.pid,
                returncode=child.returncode,
                seconds=time.monotonic() - started,
            ),
        )
