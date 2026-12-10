"""Public complete local publication of one saved generation."""

from __future__ import annotations

from dataclasses import dataclass
import re

from pietto.execution._workspace import (
    OperationReply,
    WorkspaceRef,
    _native,
    _native_reply,
)

__all__ = ["PublicationReply", "publish_saved_generation"]

_RECORD = re.compile("[0-9a-f]{64}")


@dataclass(frozen=True, slots=True)
class PublicationReply:
    """The recorded local publication, or the initial-step lost-reply fact."""

    workspace: str
    operation: OperationReply | None
    job: str | None
    generation: str | None
    checkpoint: str | None
    closing: str | None
    extent: int | None
    retention: str | None
    terminal: str


def publish_saved_generation(
    workspace: WorkspaceRef,
    *,
    job: str,
    generation: str,
    checkpoint: str,
    closing: str,
    purpose: str,
    route: str,
    isolation: str,
    values: tuple,
    expected_pin: str,
    accepted_producer: str,
    accepted_compatibility: str,
    seconds: int,
    operation: str,
    parameters: dict[str, object] | None = None,
) -> PublicationReply:
    """Publish one fully captured local generation.

    The caller operation records preparation.  Repeating it reports that exact
    step as partial instead of guessing whether the later visibility write ran.
    ``values`` and ``parameters`` restate the saved binding as for
    open_saved_read().
    """

    identity, recorded, *fields = _native(
        "publish_saved_generation",
        workspace,
        job,
        generation,
        checkpoint,
        closing,
        purpose,
        route,
        isolation,
        values,
        expected_pin,
        accepted_producer,
        accepted_compatibility,
        seconds,
        operation,
        parameters,
    )
    return PublicationReply(
        identity, None if recorded is None else _native_reply(recorded), *fields
    )
