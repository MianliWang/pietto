"""Explicit S09 native acquisition; no database work during ordinary imports."""

import subprocess
import time

from _pietto_execution_source_assurance_probe import (
    manager,
)


def enable_fixture_tls(resource):
    """Ephemeral self-signed fixture; this tests require, not peer identity."""
    key, cert = resource.private / "s09-key.pem", resource.private / "s09-cert.pem"
    try:
        subprocess.run(
            [
                "openssl",
                "req",
                "-x509",
                "-newkey",
                "rsa:2048",
                "-nodes",
                "-keyout",
                str(key),
                "-out",
                str(cert),
                "-days",
                "1",
                "-subj",
                "/CN=pietto-s09-fixture",
            ],
            check=True,
            capture_output=True,
            timeout=20,
        )
        for path in (key, cert):
            resource.docker(
                "cp", str(path), resource.container_id + ":/tmp/" + path.name
            )
        resource.docker(
            "exec",
            "--user",
            "root",
            resource.container_id,
            "chown",
            "postgres:postgres",
            "/tmp/s09-key.pem",
            "/tmp/s09-cert.pem",
        )
        resource.docker(
            "exec",
            "--user",
            "root",
            resource.container_id,
            "chmod",
            "600",
            "/tmp/s09-key.pem",
        )
        manager(resource, "ALTER SYSTEM SET ssl_cert_file='/tmp/s09-cert.pem'")
        manager(resource, "ALTER SYSTEM SET ssl_key_file='/tmp/s09-key.pem'")
        manager(resource, "ALTER SYSTEM SET ssl=on")
        manager(resource, "SELECT pg_catalog.pg_reload_conf()")
        # Reload delivery is asynchronous; observe the actual configuration.
        end = time.monotonic() + 5
        while time.monotonic() < end:
            if manager(resource, "SHOW ssl") == [("on",)]:
                return
            time.sleep(0.05)
        raise ValueError("S09_TLS_RELOAD_UNOBSERVED")
    finally:
        key.unlink(missing_ok=True)
        cert.unlink(missing_ok=True)
