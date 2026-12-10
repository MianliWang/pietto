"""Public factory for a local reference-sink descriptor."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True, slots=True)
class ReferenceSinkDescriptor:
    """Caller-owned values; this descriptor holds no open sink resource."""

    root: str
    identity: str
    namespace: str
    epoch: int
    retention: str
    budget_bytes: int
    busy_seconds: float


def create_reference_sink(
    root,
    *,
    namespace,
    epoch,
    retention_seconds,
    budget_bytes=256 * 1024 * 1024,  # the job workspace's DEFAULT_BUDGET
    busy_seconds=5.0,
) -> ReferenceSinkDescriptor:
    """Create and read back one qualified local sink without retaining a handle."""
    from pietto.execution._workspace import _native

    return ReferenceSinkDescriptor(
        *_native(
            "create_reference_sink",
            root,
            namespace,
            epoch,
            retention_seconds,
            budget_bytes,
            busy_seconds,
        )
    )
