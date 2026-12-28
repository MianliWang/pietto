"""Order Pietto's loadfile units and distribute the Windows SQL shards.

Stock ``--dist=loadfile`` keeps each test file on one worker but queues files
by test count, so heavy files with few tests start late and stack on one
worker. This scheduler hands out the same file units, largest
``[[file_costs]]`` estimate in ``ci/workloads.toml`` first and then by test
count. A worker that still has unfinished tests of an estimated file gets the
smallest unit instead: xdist queues one more test before a worker starts its
last one, and a heavy file must not wait behind it. Each test of a file in
``PER_TEST_FILES`` is a unit of its own, so that file spreads over the workers.

It also registers ``--pietto-storage-class``, the explicit storage environment
class that ``tests/_pietto_execution_jobs_probe.py`` resolves and applies, and
``--pietto-sqlite-class``, the explicit class of the in-process SQLite
qualification that ``tests/_pietto_sql_sqlite.py`` resolves and
``tests/test_sql_sqlite_native.py`` and ``tests/test_execution_api_sqlite_file.py``
apply. The class decides only the build and the platform; the route's cells
skip with a counted ``PIETTO_NOT_RUN sqlite-native ARROW`` line where PyArrow
is missing, as in this Arrow-free environment.
"""

from __future__ import annotations

import importlib.util
import os
from pathlib import Path

import pytest
from xdist.remote import Producer
from xdist.scheduler import LoadFileScheduling, WorkStealingScheduling
from xdist.workermanage import WorkerController


# Its tests share no module state, and most of its 25 tests clone the repository (up to
# 25 s each): as one unit it alone set the suite's wall (270 s of 547 s summed on the
# 0.2.4 wheel).
PER_TEST_FILES = frozenset({"tests/test_harness_validation_runner_receiver.py"})


class CostOrderedFileScheduling(LoadFileScheduling):
    def __init__(
        self,
        config: pytest.Config,
        log: Producer | None,
        costs: dict[str, int],
    ) -> None:
        super().__init__(config, log)
        self.costs = costs

    def _split_scope(self, nodeid: str) -> str:
        scope = super()._split_scope(nodeid)
        return nodeid if scope in PER_TEST_FILES else scope

    def _cost(self, scope: str) -> int:
        return self.costs.get(scope.split("::", 1)[0], 0)

    def _assign_work_unit(self, node: WorkerController) -> None:
        inside = any(
            self._cost(scope) and not all(unit.values())
            for scope, unit in self.assigned_work[node].items()
        )
        scope = (min if inside else max)(
            self.workqueue,
            key=lambda s: (self._cost(s), len(self.workqueue[s])),
        )
        self.workqueue.move_to_end(scope, last=False)
        super()._assign_work_unit(node)


class InterleavedWorkStealingScheduling(WorkStealingScheduling):
    """Give adjacent parameter cases to different workers on the initial deal."""

    def check_schedule(self) -> None:
        if self.collection and len(self.pending) == len(self.collection):
            workers = len(self.nodes)
            if workers > 1:
                # xdist gives the last workers the larger chunks. Start with
                # the shorter strides so each chunk gets exactly one stride.
                size = len(self.collection)
                self.pending.sort(key=lambda index: (index - size) % workers)
        super().check_schedule()


def pytest_addoption(parser: pytest.Parser) -> None:
    parser.addoption(
        "--pietto-storage-class",
        default=None,
        help="storage environment class: hosted-refusal, qualified or report",
    )
    parser.addoption(
        "--pietto-sqlite-class",
        default=None,
        choices=("hosted-refusal", "qualified", "report"),
        help="SQLite native qualification class: hosted-refusal, qualified or report",
    )


def pytest_configure(config: pytest.Config) -> None:
    import _pietto_execution_jobs_probe as probe

    probe.STORAGE_CLASS_OPTION = config.getoption("--pietto-storage-class")
    try:
        probe.storage_class(option=probe.STORAGE_CLASS_OPTION)
    except ValueError as error:
        raise pytest.UsageError(str(error)) from None


@pytest.hookimpl(optionalhook=True)
def pytest_xdist_make_scheduler(
    config: pytest.Config, log: Producer
) -> LoadFileScheduling | WorkStealingScheduling | None:
    dist = config.getvalue("dist")
    if dist == "worksteal" and os.environ.get("SHARD") in {
        "sql-a-f-and-areas",
        "sql-h-z",
    }:
        return InterleavedWorkStealingScheduling(config, log)
    if dist != "loadfile":
        return None
    spec = importlib.util.spec_from_file_location(
        "pietto_ci_workloads_costs",
        Path(__file__).resolve().parents[1] / "scripts/ci_workloads.py",
    )
    assert spec is not None and spec.loader is not None
    workloads = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(workloads)
    policy = workloads.load_policy()
    return CostOrderedFileScheduling(config, log, workloads.file_costs(policy))
