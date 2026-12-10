"""Read-only public observations of a saved job's recorded metadata."""

from __future__ import annotations

from dataclasses import dataclass

from pietto.execution._workspace import WorkspaceRef, _native

__all__ = ["GenerationObservation", "JobObservation", "inspect_job"]


@dataclass(frozen=True, slots=True)
class GenerationObservation:
    """RECORDED metadata for one generation; it is not execution authority."""

    identity: str
    route: str
    isolation: str
    checkpoint: str | None
    frontier: int
    committed: tuple[tuple[int, int], ...]
    holes: tuple[tuple[int, int], ...]
    observed_end: int | None
    closings: tuple[str, ...]


@dataclass(frozen=True, slots=True)
class JobObservation:
    """One immutable recorded job view, in durable creation order."""

    job: str
    revision: int
    generations: tuple[GenerationObservation, ...]


def inspect_job(workspace: WorkspaceRef, *, job: str) -> JobObservation:
    """Return recorded job metadata without opening a source or writing state.

    A result neither verifies stored members nor grants access, source, trust,
    publication, retention or recovery authority.  A concurrent job update is
    refused rather than retried or merged into an invented observation.
    """
    job, revision, generations = _native("inspect_job", workspace, job)
    return JobObservation(
        job, revision, tuple(GenerationObservation(*item) for item in generations)
    )
