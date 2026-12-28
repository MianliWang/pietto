"""Behavioral governance, observation, health and optional readiness contracts."""

from __future__ import annotations

from copy import deepcopy
import importlib.util
import json
from pathlib import Path
import subprocess
import sys

import pytest

from scripts import ci_validation as ci
from scripts import ci_workloads as w
import _pietto_results_arrow_compatibility as probe

ROOT = Path(__file__).resolve().parents[1]


def universe():
    return sorted(
        [
            "tests/test_new.py::test_ordinary",
            "tests/test_new.py::test_other",
            "tests/test_new.py::test_third",
            "tests/test_new.py::test_fourth",
            "tests/test_new.py::test_fifth",
            "tests/test_new.py::test_marked",
        ]
    )


def test_new_ordinary_and_module_function_parameter_declarations_preserve_u():
    nodes = universe()
    declaration = (("shared-acquisition",), {"family": "conformance"})
    indices = w.resolve(ci.POLICY, nodes, {nodes[-1]: []})
    ordinary = "tests/test_new.py::test_ordinary"
    marked = "tests/test_new.py::test_marked"
    indices = w.resolve(ci.POLICY, nodes, {marked: [declaration] * 3})
    placed = w.place(ci.POLICY, nodes, indices)
    assert (
        ordinary
        in sum((placed[s] for s in placed if s.startswith("general-runtime-")), [])
        and marked in placed["shared-acquisition"]
    )
    assert (
        sum(map(len, placed.values()))
        == len(set().union(*map(set, placed.values())))
        == len(nodes)
    )
    assert set().union(*map(set, placed.values())) == set(nodes)
    assert ci.partition_nodes(nodes, indices) == placed


@pytest.mark.parametrize(
    "args,kwargs",
    [
        (("unknown",), {}),
        ((True,), {}),
        ((), {}),
        (("shared-acquisition", "conformance"), {}),
        (("shared-acquisition",), {"family": "unknown"}),
        (("shared-acquisition",), {"family": True}),
        (
            ("shared-acquisition",),
            {"family": "conformance", "dependency_profile": "arrow"},
        ),
        (("shared-acquisition",), {"family": "conformance", "acquisition_group": True}),
        (
            ("shared-acquisition",),
            {"family": "conformance", "shard": "shared-acquisition"},
        ),
    ],
)
def test_unknown_or_malformed_markers_do_not_become_general(args, kwargs):
    with pytest.raises(ValueError):
        w.resolve(
            ci.POLICY, universe(), {"tests/test_new.py::test_marked": [(args, kwargs)]}
        )


def test_conflicting_markers_have_no_winner():
    conformance = (("shared-acquisition",), {"family": "conformance"})
    general = (("general-runtime",), {})
    node = "tests/test_new.py::test_marked"
    with pytest.raises(ValueError, match="conflict"):
        w.resolve(ci.POLICY, universe(), {node: [conformance, general]})


@pytest.mark.parametrize(
    "damage",
    [
        "version_bool",
        "threshold_bool",
        "group_split",
        "duplicate_rule",
        "unknown_group",
        "unknown_profile",
    ],
)
def test_registry_errors_fail_before_execution(damage):
    policy = deepcopy(ci.POLICY)
    nodes = universe()
    if damage == "version_bool":
        policy["version"] = True
    elif damage == "threshold_bool":
        policy["thresholds"]["startup"] = True
    elif damage == "group_split":
        req = deepcopy(
            next(r for r in policy["requirements"] if r["kind"] == "shared-acquisition")
        )
        req["family"] = "another"
        policy["requirements"].append(req)
        policy["placements"].append(
            {"kind": req["kind"], "family": "another", "shards": ["general-runtime-1"]}
        )
    elif damage == "duplicate_rule":
        policy["requirements"].append(deepcopy(policy["requirements"][0]))
    elif damage == "unknown_group":
        policy["requirements"][1]["acquisition_group"] = "unregistered"
    else:
        policy["shards"][0]["dependency_profile"] = "install-something"
    with pytest.raises(ValueError):
        w.resolve(w.validate_policy(policy), nodes, {})


def test_new_family_requires_only_registration_and_approved_placement():
    policy = deepcopy(ci.POLICY)
    policy["requirements"].append(
        {
            "kind": "general-runtime",
            "family": "future-family",
            "acquisition_group": "",
            "dependency_profile": "core",
        }
    )
    node = "tests/test_new.py::test_marked"
    indices = w.resolve(
        w.validate_policy(policy),
        universe(),
        {node: [(("general-runtime",), {"family": "future-family"})]},
    )
    with pytest.raises(ValueError, match="no approved placement"):
        w.place(policy, universe(), indices)
    policy["placements"].append(
        {
            "kind": "general-runtime",
            "family": "future-family",
            "shards": ["general-runtime-1"],
        }
    )
    assert (
        node
        in w.place(w.validate_policy(policy), universe(), indices)["general-runtime-1"]
    )


def observation(primary="3.13", duplicate=False):
    cell = [[3, 13], "7", "checkout"]
    event = {
        "kind": "cell",
        "key": cell,
        "start": 10.0,
        "seconds": 1.0,
        "success": True,
    }
    workers = {"gw0": {"enabled": True, "events": [event]}}
    if duplicate:
        workers["gw1"] = {"enabled": True, "events": [deepcopy(event)]}
    context = {"python": primary, "python_version": primary + ".13"}
    properties = [[0, "cell_manifest", json.dumps([cell + [["independent-request"]]])]]
    return context, workers, properties


def test_managed_repetition_is_namespaced_and_memo_reads_are_not_productions():
    identities = []
    for primary in ("3.12", "3.13"):
        context, workers, properties = observation(primary)
        observed = w.managed_observations(
            ci.POLICY,
            "shared-acquisition",
            context,
            [[3, 12], [3, 13]],
            "a" * 64,
            workers,
            properties,
        )
        assert len(observed["productions"]) == 1
        identities.append(observed["productions"][0]["identity"])
    assert identities[0] != identities[1]
    context, workers, properties = observation()
    for _ in range(3):  # Re-reading one observed production does not append an event.
        result = w.managed_observations(
            ci.POLICY,
            "shared-acquisition",
            context,
            [[3, 13]],
            "a" * 64,
            workers,
            properties,
        )
        assert len(result["productions"]) == 1


@pytest.mark.parametrize(
    "damage",
    [
        "duplicate",
        "foreign_shard",
        "missing_observation",
        "missing_cell",
        "missing_manifest",
        "duplicate_manifest",
        "failed",
    ],
)
def test_illegal_or_unknown_managed_production_is_hard_failure(damage):
    context, workers, properties = observation(duplicate=damage == "duplicate")
    if damage == "missing_manifest":
        properties = []
    if damage == "duplicate_manifest":
        properties = properties + [[1, "cell_manifest", properties[0][2]]]
    if damage == "missing_observation":
        workers["gw0"]["enabled"] = False
    if damage == "missing_cell":
        workers["gw0"]["events"] = []
    if damage == "failed":
        workers["gw0"]["events"][0]["success"] = False
    with pytest.raises(ValueError):
        w.managed_observations(
            ci.POLICY,
            "general-runtime-1" if damage == "foreign_shard" else "shared-acquisition",
            context,
            [[3, 13]],
            "a" * 64,
            workers,
            properties,
        )


def test_an_owner_partition_that_produces_no_cell_needs_no_manifest():
    context, workers, _ = observation()
    workers["gw0"]["events"] = []
    managed = w.managed_observations(
        ci.POLICY, "shared-acquisition", context, [[3, 13]], "a" * 64, workers, []
    )
    assert managed["productions"] == []


@pytest.mark.parametrize("decodable", [True, False])
def test_the_domain_holds_each_supported_python_on_path(
    tmp_path, monkeypatch, decodable
):
    for minor in (12, 13, 14, 15):
        # Each reports its version; an undecodable reply is no interpreter.
        reply = f"3 {minor}" if decodable else "\\377"
        script = tmp_path / f"python3.{minor}"
        script.write_text(f"#!/bin/sh\nprintf '{reply}\\n'\n")
        script.chmod(0o755)
    monkeypatch.setenv("PATH", str(tmp_path))

    supported = [[int(part) for part in python.split(".")] for python in w.PYTHONS]
    current = [*sys.version_info[:2]]
    assert ci.interpreter_domain() == (supported if decodable else [current])


def shard(
    part="general-runtime", elapsed=100.0, spread=0.0, startup=1.0, nodes=10, workers=4
):
    return {
        "partition": part,
        "elapsed_seconds": elapsed,
        "finish_spread_seconds": spread,
        "startup_seconds": startup,
        "selection": {"count": nodes},
        "worker_budget": workers,
        "timing": {"nodes": []},
        "groups": {part: {"count": nodes, "sha256": "a" * 64}},
        "runner": {
            "image": "ubuntu24",
            "image_version": "sample",
            "os": "Linux",
            "arch": "x86_64",
        },
    }


def history_sample(run, spread=0.0):
    return {
        "context": {"run_id": str(run)},
        "policy": ci.POLICY_ID,
        "runtimes": {
            py: {
                "context": {"python_version": py + ".13"},
                "domain": [[3, 13]],
                "collection": {"count": 10, "sha256": "a" * 64},
                "coverage": {"collected": 10},
                "shards": [shard(spread=spread)],
            }
            for py in ("3.12", "3.13")
        },
        "cost": w.unavailable_cost("synthetic fixture"),
    }


def test_inputs_name_rust_by_its_git_tree_and_a_changed_rust_has_none(
    tmp_path, monkeypatch
):
    """rust/ enters the coverage inputs by its Git tree id at HEAD, beside the
    bytes of rust/Cargo.lock; rust/ that differs from HEAD, a tracked change or an
    untracked file that is not ignored, is refused (L3-RULINGS 23:46Z C)."""
    git = ("git", "-C", str(tmp_path), "-c", "user.name=t", "-c", "user.email=t@t")
    git += ("-c", "commit.gpgsign=false")
    (tmp_path / "rust/crates/a").mkdir(parents=True)
    (tmp_path / "rust/Cargo.lock").write_text("lock\n")
    (tmp_path / "rust/crates/a/lib.rs").write_text("fn a() {}\n")
    (tmp_path / ".gitignore").write_text("target/\n")
    for command in (("init", "-q"), ("add", "-A"), ("commit", "-q", "-m", "t")):
        subprocess.run((*git, *command), check=True)
    tree = subprocess.run(
        (*git, "rev-parse", "HEAD:rust"), check=True, capture_output=True, text=True
    ).stdout.strip()
    assert w.rust_tree(tmp_path) == tree
    (tmp_path / "rust/target").mkdir()
    (tmp_path / "rust/target/build").write_text("ignored\n")
    assert w.rust_tree(tmp_path) == tree
    for path, text in (("crates/a/lib.rs", "fn b() {}\n"), ("crates/a/new.rs", "")):
        (tmp_path / "rust" / path).write_text(text)
        with pytest.raises(ValueError, match="rust/ differs from HEAD"):
            w.rust_tree(tmp_path)
        subprocess.run((*git, "checkout", "-q", "--", "rust"), check=True)
        subprocess.run((*git, "clean", "-q", "-f", "--", "rust"), check=True)
    assert w.rust_tree(tmp_path) == tree
    monkeypatch.setattr(w, "rust_tree", lambda root: "a" * 40)
    first = w.input_identity(ROOT)
    monkeypatch.setattr(w, "rust_tree", lambda root: "b" * 40)
    assert w.input_identity(ROOT) != first


def test_health_empty_one_worker_zero_denominators_and_partial_cost_are_honest():
    t = ci.POLICY["thresholds"]
    assert w.screen([], t)[0]["code"] == "NO_RUNTIME_SAMPLE"
    assert w.screen([shard(elapsed=0, startup=0, nodes=1, workers=1)], t) == []
    assert w.screen([shard(nodes=1, workers=1)], t) == []
    current = history_sample(4, 40)
    result = w.analyze(current, [], t)
    assert (
        result["status"] == "INSUFFICIENT_EVIDENCE"
        and result["current_screen"] == "WATCH"
    )
    assert not result["repeat_confirmations"] and not result["cost_signals"]
    assert current["cost"]["sum_job_seconds"] is None


@pytest.mark.parametrize("value", [float("nan"), float("inf"), -1.0, True])
def test_health_rejects_nonfinite_and_boolean_durations(value):
    with pytest.raises(ValueError):
        w.screen([shard(elapsed=value)], ci.POLICY["thresholds"])


def test_two_of_three_comparable_history_and_topology_domain_patch_drift():
    current = history_sample(4, 40)
    history = [history_sample(3, 40), history_sample(2, 0), history_sample(1, 40)]
    assert (
        w.analyze(current, history, ci.POLICY["thresholds"])["status"]
        == "REVIEW_RECOMMENDED"
    )
    assert (
        w.analyze(current, history[:2], ci.POLICY["thresholds"])["status"]
        == "INSUFFICIENT_EVIDENCE"
    )
    for field in ("policy", "domain", "patch", "runner", "test-set"):
        changed = deepcopy(history)
        if field == "policy":
            changed[0]["policy"] = {
                **ci.POLICY_ID,
                "topology_version": ci.POLICY_ID["topology_version"] + 1,
            }
        elif field == "domain":
            changed[0]["runtimes"]["3.13"]["domain"] = [[3, 12], [3, 13]]
        elif field == "patch":
            changed[0]["runtimes"]["3.13"]["context"]["python_version"] = "3.13.99"
        elif field == "runner":
            changed[0]["runtimes"]["3.13"]["shards"][0]["runner"]["image_version"] = (
                "different"
            )
        else:
            changed[0]["runtimes"]["3.13"]["collection"]["sha256"] = "b" * 64
            changed[0]["runtimes"]["3.13"]["shards"][0]["groups"]["general-runtime"][
                "sha256"
            ] = "b" * 64
        result = w.analyze(current, changed, ci.POLICY["thresholds"])
        assert (
            result["status"] == "INSUFFICIENT_EVIDENCE"
            and result["history_comparisons"][0]["differences"]
        )


def test_group_drift_names_changed_files_not_parts_dealt_to_other_shards():
    def split(*parts):
        runtime = history_sample(0)["runtimes"]["3.13"]
        runtime["shards"] = [shard(f"general-runtime-{i}") for i in (1, 2, 3)]
        for part, (a, b) in zip(runtime["shards"], parts):
            part["groups"] = {
                "tests/test_a.py": {"count": 3, "sha256": a * 64},
                "tests/test_b.py": {"count": 2, "sha256": b * 64},
            }
        return runtime

    current, previous = history_sample(4), history_sample(3)
    # A node added before both files deals their parts one shard on; only
    # test_b.py's own nodes changed.
    previous["runtimes"]["3.13"] = split("ad", "be", "cf")
    current["runtimes"]["3.13"] = split("cf", "ad", "b0")
    (comparison,) = w.analyze(current, [previous], ci.POLICY["thresholds"])[
        "history_comparisons"
    ]
    assert comparison["membership_drift"]["3.13"]["changed_groups"] == [
        "tests/test_b.py"
    ]
    assert comparison["membership_drift"]["3.12"]["changed_groups"] == []


def test_slow_correct_workload_only_suggests_review_and_preserves_selection():
    current = history_sample(4)
    s = current["runtimes"]["3.13"]["shards"][0]
    s["selection"]["count"] = 3
    s["timing"]["nodes"] = [
        {"node": "x|`\n::error::text", "phases": {"call": {"seconds": 80}}}
    ]
    before = deepcopy(current)
    result = w.analyze(current, [], ci.POLICY["thresholds"])
    assert current == before and result["recommendations"]
    assert {r["action"] for r in result["recommendations"]} <= {
        "inspect_long_node",
        "consider_merge",
    }
    current.update(assessment=result, history={"availability": "INSUFFICIENT_EVIDENCE"})
    current["context"]["checkout"] = "a" * 40
    s["timing"]["nodes"][0]["worker"] = "gw0"
    text = w.summary_markdown(current)
    assert "INSUFFICIENT_EVIDENCE" in text and "not idle CPU" in text


def test_pr_and_unavailable_history_do_not_fetch_or_invent_cost(monkeypatch):
    def forbidden(*args):
        raise AssertionError("PR must not fetch trusted main history")

    monkeypatch.setattr(w, "github_bytes", forbidden)
    context = {
        "event": "pull_request",
        "branch": "main",
        "repository": "MianliWang/pietto",
        "run_id": "7",
        "checkout": "a" * 40,
        "run_attempt": 1,
    }
    records, provenance, cost = w.fetch_history(context, "unused-token", ci.POLICY)
    assert (
        records == []
        and provenance["availability"] == "INSUFFICIENT_EVIDENCE"
        and cost["sum_job_seconds"] is None
    )

    def unavailable(*args):
        raise OSError("bounded unavailable")

    monkeypatch.setattr(w, "github_bytes", unavailable)
    records, provenance, cost = w.fetch_history(
        {**context, "event": "push"}, "unused-token", ci.POLICY
    )
    assert (
        not records
        and provenance["availability"] == "INSUFFICIENT_EVIDENCE"
        and cost["workflow_elapsed_seconds"] is None
    )


def test_coverage_v1_and_policy_descriptor_context_forgery_are_rejected():
    from _pietto_ci_coverage import _reports, _verify

    for damage in (
        "v1",
        "policy",
        "bool_policy",
        "descriptor",
        "domain",
        "retired_manifest",
        "inputs",
    ):
        collection, reports = _reports()
        if damage == "v1":
            reports[0]["format"] = "pietto.ci-coverage.v1"
        elif damage == "policy":
            reports[0]["policy"] = {**ci.POLICY_ID, "sha256": "f" * 64}
        elif damage == "bool_policy":
            reports[0]["policy"] = {**ci.POLICY_ID, "version": True}
        elif damage == "descriptor":
            reports[0]["requirements"]["indices"][0] = True
        elif damage == "domain":
            reports[0]["domain"] = [[3, 12]]
        elif damage == "retired_manifest":
            reports[0]["properties"] = [[0, "request_manifest", "[]"]]
        else:
            reports[0]["inputs"] = "f" * 64
        with pytest.raises(ValueError):
            _verify(collection, reports)


def test_arrow_probe_import_is_inert_and_absence_is_not_a_skip_or_success(
    tmp_path, monkeypatch
):
    assert importlib.util.find_spec("pyarrow") is None
    assert len(probe.CASES) == 9 and set(probe.CASES) == set(w.CASES)

    def absent(name):
        raise ModuleNotFoundError(name)

    monkeypatch.setattr(probe.importlib, "import_module", absent)
    output = tmp_path / "readiness.json"
    with pytest.raises(ModuleNotFoundError):
        probe.main(["--report", str(output)])
    assert not output.exists()


def test_readiness_does_not_accept_exit_zero_without_every_real_witness():
    context = {
        "checkout": "a" * 40,
        "run_id": "synthetic",
        "run_attempt": 1,
        "python": "3.13",
        "python_version": "3.13.13",
    }
    value = {
        "format": w.READINESS_FORMAT,
        "context": context,
        "pyarrow": "27.0.0",
        "platform": {"system": "Linux", "machine": "x86_64"},
        "script_sha256": "a" * 64,
        "requirements_sha256": "b" * 64,
        "cases": {
            name: {"passed": True, "observations": {"pretend": True}}
            for name in w.CASES
        },
        "limits": probe.LIMITS,
        "exit_code": 0,
    }
    with pytest.raises(ValueError, match="required Arrow witness"):
        w.verify_readiness(value, context, "a" * 64, "b" * 64)
    del value["cases"]["ipc"]
    with pytest.raises(ValueError, match="incomplete"):
        w.verify_readiness(value, context, "a" * 64, "b" * 64)


def test_marker_registration_and_workflow_policy_are_connected():
    ini = (ROOT / "pytest.ini").read_text()
    assert "ci_workload(" in ini and "addopts" not in ini and "testpaths" not in ini
    from _pietto_ci_workflow import job as _job

    workflow = (ROOT / ".github/workflows/ci.yml").read_text()
    for py, word in (("3.13", "thirteen"), ("3.14", "fourteen")):
        runtime = _job(workflow, "runtime_" + word)
        assert [
            line.strip()[2:]
            for line in runtime.splitlines()
            if line.startswith("          - ")
        ] == list(ci.PARTITIONS)
        package = _job(workflow, "package_" + word)
        assert "name: Package " + py in package
        assert (
            "Run real isolated Arrow readiness consumer" in package
            and "check-arrow --python " + py in package
        )
        assert '--extra-env "$RUNNER_TEMP/arrow-ready"' in package
        completion = _job(workflow, "python_" + word)
        assert (
            "--health-dir" in completion
            and "--readiness" in completion
            and "--summary" in completion
        )
    aggregate = _job(workflow, "target_conformance_aggregate")
    assert workflow.count("actions: read") == 1 and "actions: read" in aggregate
    assert (
        "Report workload health and bounded trusted history" in aggregate
        and "CI_HEALTH_TOKEN: ${{ github.token }}" in aggregate
    )
    assert "retention-days: 30" in aggregate


def readiness_fixture(context):
    # Explicit synthetic protocol fixture, based on the independently executed tiny probe.
    # This does not execute Arrow or certify native behavior inside the core suite.
    observations = {
        "adaptation": {
            "observations": {
                "narrowing_refused": True,
                "original_type": "int16",
                "product_adapter_implemented": False,
                "safe_widening": "int64",
            },
            "passed": True,
        },
        "alias": {
            "observations": {
                "backing_lifetime_retained": True,
                "borrowed_obligation": "retain owner and prohibit external mutation",
                "external_mutation_visible": True,
                "owned_copy_isolated": True,
                "whole_system_zero_copy": False,
            },
            "passed": True,
        },
        "capsules": {
            "observations": {
                "array_protocol": True,
                "binary16_preserved": True,
                "independent_c_implementation": False,
                "retained_after_exporter_and_reader_release": True,
                "schema_protocol": True,
                "stream_protocol": True,
                "uuid_extension_preserved": True,
            },
            "passed": True,
        },
        "carriers": {
            "observations": {
                "duplicate_labels_positional": True,
                "nullable_false_accepts_actual_null": True,
                "pietto_must_check_actual_nulls": True,
                "schema_equal_with_metadata": False,
                "schema_equal_without_metadata": True,
                "source_duplicate_labels": "PIE-S2305 remains unchanged",
                "typed_all_null": True,
                "zero_rows": True,
            },
            "passed": True,
        },
        "device": {
            "observations": {
                "c_array_api": True,
                "c_device_array_api": True,
                "device_class_available": True,
                "future_non_cpu": "explicit boundary; synthetic refusal is policy-only",
                "gpu_executed": False,
                "observed_cpu": True,
            },
            "passed": True,
        },
        "finite": {
            "observations": {
                "empty_batch_is_eof": False,
                "executor_success_proven": False,
                "normal_finite_finalization": True,
                "rechunk_order_and_multiplicity": True,
                "values": [1, 1, None, 2, 3],
            },
            "passed": True,
        },
        "ipc": {
            "observations": {
                "binary16_preserved": True,
                "boundary_rows": 2,
                "boundary_truncation_accepted": True,
                "complete_rows": 3,
                "explicit_result_completeness_required": True,
                "mid_message_refused": True,
                "roundtrip": True,
                "uuid_extension_preserved": True,
            },
            "passed": True,
        },
        "strings": {
            "observations": {
                "default": "string",
                "large_string": "explicit binding only",
                "large_string_type": "large_string",
                "metadata_retained_and_removed": True,
                "slice_offset": 1,
                "string_type": "string",
            },
            "passed": True,
        },
        "types": {
            "observations": {
                "bool_and_nulls": True,
                "decimal128": [9, 2],
                "decimal256": [65, 3],
                "finite_float64_signed_zero": True,
                "integer_types": ["int16", "int32", "int64"],
                "timestamp_timezone": None,
                "timestamp_unit": "us",
                "unicode_exact": True,
                "upstream_meaning_proven": False,
                "uuid_candidates": ["extension<arrow.uuid>", "fixed_size_binary[16]"],
                "uuid_choice": "canonical-extension",
            },
            "passed": True,
        },
    }
    return {
        "format": w.READINESS_FORMAT,
        "context": context,
        "pyarrow": "27.0.0",
        "platform": {"system": "Linux", "machine": "x86_64"},
        "script_sha256": "a" * 64,
        "requirements_sha256": "b" * 64,
        "cases": observations,
        "limits": probe.LIMITS,
        "exit_code": 0,
    }


def complete_history_fixture(run="37"):
    from _pietto_ci_coverage import _reports

    runtimes = {}
    for py in w.PYTHONS:
        collection, reports = _reports()
        context = {
            **collection["context"],
            "run_id": run,
            "python": py,
            "python_version": py + ".13",
        }
        domain = [[int(v) for v in py.split(".")]]
        shards = []
        for report in reports:
            report["context"] = context
            report["domain"] = domain
            observers = {f"gw{i}": {"enabled": True, "events": []} for i in range(4)}
            if report["partition"] == "shared-acquisition":
                cell = [domain[0], "7", "checkout"]
                report["properties"] = [
                    [0, "cell_manifest", json.dumps([cell + [["synthetic-request"]]])]
                ]
                observers["gw0"]["events"] = [
                    {
                        "kind": "cell",
                        "key": cell,
                        "start": 101.0,
                        "seconds": 1.0,
                        "success": True,
                    }
                ]
            phase_reports = [
                pytest.TestReport(
                    nodeid=node,
                    location=("test.py", 0, "test"),
                    keywords={},
                    outcome="passed",
                    longrepr=None,
                    when=phase,
                    duration=0.1,
                    start=101.0,
                    stop=101.1,
                    worker_id="gw0",
                )
                for node in report["nodes"]
                for phase in ("setup", "call", "teardown")
            ]
            scheduler = next(
                s["scheduler"]
                for s in ci.POLICY["shards"]
                if s["id"] == report["partition"]
            )
            timing = w.timing_summary(phase_reports, 100.0, scheduler)
            managed = w.managed_observations(
                ci.POLICY,
                report["partition"],
                context,
                domain,
                ci.INPUT_ID,
                observers,
                report["properties"],
            )
            health = w.shard_health(
                report,
                timing,
                managed,
                {
                    "image": "ubuntu24",
                    "image_version": "test",
                    "os": "Linux",
                    "arch": "x86_64",
                },
            )
            w.verify_shard_health(health, ci.POLICY, report)
            shards.append(health)
        coverage = {
            "collected": len(collection["nodes"]),
            "selected": len(collection["nodes"]),
            "executed_terminal": len(collection["nodes"]),
            "passed": len(collection["nodes"]),
            "skipped": 0,
            "python": py,
            "partitions": {r["partition"]: len(r["nodes"]) for r in reports},
        }
        runtimes[py] = {
            "format": w.HEALTH_FORMAT,
            "kind": "runtime",
            "context": context,
            "policy": ci.POLICY_ID,
            "domain": domain,
            "collection": collection["collection"],
            "coverage": coverage,
            "shards": shards,
            "readiness": readiness_fixture(context),
        }
    context = {
        "repository": "MianliWang/pietto",
        "checkout": "1" * 40,
        "run_id": run,
        "run_attempt": 1,
        "event": "push",
        "branch": "main",
    }
    value = {
        "format": w.HEALTH_FORMAT,
        "kind": "workflow",
        "context": context,
        "policy": ci.POLICY_ID,
        "runtimes": runtimes,
        "cost": w.unavailable_cost("synthetic"),
        "assessment": {},
        "history": {
            "availability": "INSUFFICIENT_EVIDENCE",
            "candidates": 0,
            "accepted": [],
            "rejected": [],
        },
        "reference": {
            "label": "synthetic fixture",
            "run_id": "0",
            "workflow_seconds": 100.0,
            "sum_job_seconds": 200.0,
            "realized_jobs": 15,
        },
    }
    value["assessment"] = w.analyze(value, [], ci.POLICY["thresholds"])
    return w.verify_workflow_health(value)


def test_readiness_positive_protocol_and_synthetic_non_cpu_refusal():
    context = {
        "checkout": "1" * 40,
        "run_id": "synthetic",
        "run_attempt": 1,
        "python": "3.13",
        "python_version": "3.13.13",
    }
    good = readiness_fixture(context)
    assert w.verify_readiness(good, context, "a" * 64, "b" * 64) is good
    for damage in ("cpu", "null", "uuid", "ipc", "phase", "pin"):
        value = deepcopy(good)
        if damage == "cpu":
            value["cases"]["device"]["observations"]["observed_cpu"] = False
        elif damage == "null":
            value["cases"]["carriers"]["observations"][
                "pietto_must_check_actual_nulls"
            ] = False
        elif damage == "uuid":
            value["cases"]["types"]["observations"]["uuid_choice"] = (
                "invisible-fallback"
            )
        elif damage == "ipc":
            value["cases"]["ipc"]["observations"][
                "explicit_result_completeness_required"
            ] = False
        elif damage == "phase":
            del value["cases"]["capsules"]
        else:
            value["pyarrow"] = "unreviewed-version"
        with pytest.raises(ValueError):
            w.verify_readiness(value, context, "a" * 64, "b" * 64)


def test_history_adapter_checks_raw_provenance_and_is_bounded(monkeypatch):
    from datetime import datetime, timezone
    import hashlib

    value = complete_history_fixture()
    raw = w.canonical(value)
    now = datetime.now(timezone.utc).isoformat()

    def run(number):
        return {
            "id": number,
            "head_sha": "1" * 40,
            "event": "push",
            "head_branch": "main",
            "run_attempt": 1,
            "status": "completed",
            "conclusion": "success",
            "repository": {"full_name": "MianliWang/pietto"},
            "workflow_id": 7,
            "created_at": now,
            "updated_at": now,
        }

    artifact = {
        "id": 123,
        "name": "ci-health-37-1-summary.json",
        "expired": False,
        "size_in_bytes": len(raw),
        "digest": "sha256:" + hashlib.sha256(raw).hexdigest(),
        "workflow_run": {"id": 37, "head_sha": "1" * 40, "head_branch": "main"},
    }
    calls = []

    def get(path, token, limit, deadline):
        calls.append(path)
        assert token == "test-only-token"
        if path.endswith("/artifacts/123/zip"):
            w.require(len(raw) <= limit, "HTTP byte/time limit exceeded")
            return raw
        if "/artifacts?" in path:
            return w.canonical({"artifacts": [artifact]})
        if "/jobs?" in path:
            names = sorted(w.natural_jobs(ci.POLICY))
            return w.canonical(
                {
                    "jobs": [
                        {
                            "name": name,
                            "status": "completed",
                            "conclusion": "success",
                            "started_at": now,
                            "completed_at": now,
                        }
                        for name in names
                    ]
                }
            )
        if "?branch=" in path:
            return w.canonical({"workflow_runs": [run(38), run(37)]})
        return w.canonical(run(38))

    monkeypatch.setattr(w, "github_bytes", get)
    context = {**value["context"], "run_id": "38"}
    records, provenance, cost = w.fetch_history(context, "test-only-token", ci.POLICY)
    assert (
        len(records) == 1
        and provenance["accepted"][0]["artifact_id"] == 123
        and len(calls) <= 7
    )
    assert (
        provenance["candidates"] == 2
        and cost["complete"]
        and cost["sum_job_seconds"] == 0
    )
    artifact["digest"] = "sha256:" + "0" * 64
    records, provenance, _ = w.fetch_history(context, "test-only-token", ci.POLICY)
    assert not records and provenance["availability"] == "INSUFFICIENT_EVIDENCE"
    assert (
        provenance["rejected"][-1]["reason"] == "HISTORY_READ_OR_VALIDATION_UNAVAILABLE"
    )
    # A workflow report holds three runtime summaries of up to 1 MiB each: it
    # is read beyond 1 MiB and refused only beyond that composed bound.
    for padding, accepted in (
        (w.MAX_HEALTH_BYTES, True),
        (w.MAX_WORKFLOW_HEALTH_BYTES, False),
    ):
        value["assessment"]["history_comparisons"] = [{"padding": "x" * padding}]
        raw = w.canonical(value)
        artifact["size_in_bytes"] = len(raw)
        artifact["digest"] = "sha256:" + hashlib.sha256(raw).hexdigest()
        records, _, _ = w.fetch_history(context, "test-only-token", ci.POLICY)
        assert bool(records) is accepted


def test_workflow_health_is_written_and_verified_within_its_composed_bound(
    tmp_path, monkeypatch, capsys
):
    import hashlib

    value = complete_history_fixture()
    for name in (
        "GITHUB_REPOSITORY",
        "GITHUB_EVENT_NAME",
        "GITHUB_REF_NAME",
        "GITHUB_STEP_SUMMARY",
        "CI_HEALTH_TOKEN",
    ):
        monkeypatch.delenv(name, raising=False)
    context = value["runtimes"]["3.13"]["context"]
    monkeypatch.setattr(ci, "runtime_context", lambda *args: dict(context))
    monkeypatch.setattr(ci, "readiness_inputs", lambda: ("a" * 64, "b" * 64))
    summaries = tmp_path / "summaries"
    for py, runtime in value["runtimes"].items():
        w.write_json(summaries / f"ci-health-37-1-{py}-summary.json", runtime)
    python = f"{sys.version_info.major}.{sys.version_info.minor}"
    analyze = w.analyze

    def health(padding):
        # A large assessment stands in for history comparisons beside the
        # three runtime summaries, each of up to 1 MiB.
        monkeypatch.setattr(
            w,
            "analyze",
            lambda *args: {
                **analyze(*args),
                "history_comparisons": [{"padding": "x" * padding}],
            },
        )
        report = tmp_path / f"workflow-{padding}.json"
        code = ci.main(
            [
                "health",
                "--python",
                python,
                "--report",
                str(report),
                "--health-dir",
                str(summaries),
                "--compiler-status",
                "success",
                "--target-status",
                "success",
            ]
        )
        return code, report

    def artifact(report):
        return ci.main(
            [
                "artifact",
                "--python",
                python,
                "--report",
                str(report),
                "--artifact-id",
                "1",
                "--artifact-digest",
                hashlib.sha256(report.read_bytes()).hexdigest(),
            ]
        )

    code, report = health(w.MAX_HEALTH_BYTES)
    assert code == 0 and report.stat().st_size > w.MAX_HEALTH_BYTES
    assert artifact(report) == 0
    code, refused = health(w.MAX_WORKFLOW_HEALTH_BYTES)
    assert code == 1 and not refused.exists()
    assert "report exceeds byte limit" in capsys.readouterr().err
    value = json.loads(report.read_bytes())
    value["assessment"]["history_comparisons"] = [
        {"padding": "x" * w.MAX_WORKFLOW_HEALTH_BYTES}
    ]
    refused.write_bytes(w.canonical(value))
    assert artifact(refused) == 1
    assert "health exceeds its byte bound" in capsys.readouterr().err


def test_mandatory_current_raw_transport_fails_on_digest_or_context_drift(
    tmp_path, monkeypatch
):
    import hashlib

    value = complete_history_fixture()
    rows = []
    payloads = {}
    for index, py in enumerate(w.PYTHONS, 1):
        data = w.canonical(value["runtimes"][py])
        payloads[index] = data
        rows.append(
            {
                "id": index,
                "name": f"ci-health-37-1-{py}-summary.json",
                "expired": False,
                "size_in_bytes": len(data),
                "digest": "sha256:" + hashlib.sha256(data).hexdigest(),
                "workflow_run": {"id": 37, "head_sha": "1" * 40},
            }
        )

    def get(path, *args):
        if path.endswith("/runs/37"):
            return w.canonical(
                {
                    "id": 37,
                    "run_attempt": 1,
                    "repository": {"full_name": "MianliWang/pietto"},
                    "event": context["event"],
                    "head_branch": "main",
                    "head_sha": provider_head,
                }
            )
        return (
            w.canonical({"artifacts": rows})
            if "?per_page=" in path
            else payloads[int(path.split("/")[-2])]
        )

    context = value["context"]
    provider_head = context["checkout"]
    monkeypatch.setattr(w, "github_bytes", get)
    facts = w.fetch_current_summaries(context, "test-token", tmp_path / "valid")
    assert len(facts) == len(w.PYTHONS) and {
        p.name for p in (tmp_path / "valid").iterdir()
    } == {r["name"] for r in rows}
    context = {**context, "event": "pull_request", "branch": "12/merge"}
    provider_head = "2" * 40
    for row in rows:
        row["workflow_run"]["head_sha"] = provider_head
    assert len(
        w.fetch_current_summaries(context, "test-token", tmp_path / "pr-merge")
    ) == len(w.PYTHONS)
    rows[0]["digest"] = "sha256:" + "0" * 64
    with pytest.raises(ValueError, match="identity mismatch"):
        w.fetch_current_summaries(context, "test-token", tmp_path / "bad")
    assert list((tmp_path / "bad").glob("*.part"))


def test_historical_health_cannot_hide_missing_terminal_metadata_or_forge_advice():
    good = complete_history_fixture()
    for damage in ("partial", "nan", "spread", "owner", "extra", "advice", "readiness"):
        value = deepcopy(good)
        shard = value["runtimes"]["3.13"]["shards"][0]
        if damage == "partial":
            shard["evidence_complete"] = False
        elif damage == "nan":
            shard["timing"]["nodes"][0]["phases"]["call"]["seconds"] = float("nan")
        elif damage == "spread":
            shard["finish_spread_seconds"] = 99.0
        elif damage == "owner":
            shard["managed"]["productions"][0]["worker"] = "foreign"
        elif damage == "extra":
            shard["execute_yaml"] = "forbidden"
        elif damage == "advice":
            value["assessment"]["recommendations"] = [
                {
                    "action": "execute_yaml",
                    "python": "all",
                    "scope": "workflow",
                    "reason": "forged",
                    "provisional": False,
                }
            ]
        else:
            del value["runtimes"]["3.13"]["readiness"]["cases"]["ipc"]
        with pytest.raises(ValueError):
            w.verify_workflow_health(value)


def test_complete_cost_tradeoffs_remain_advisory_and_require_history():
    current = history_sample(4)
    history = [history_sample(i) for i in (3, 2, 1)]
    for value in history:
        value["cost"].update(
            complete=True,
            workflow_elapsed_seconds=100.0,
            sum_job_seconds=500.0,
            longest_dependency_path_job_seconds=90.0,
        )
    current["cost"].update(
        complete=True,
        workflow_elapsed_seconds=131.0,
        sum_job_seconds=650.0,
        longest_dependency_path_job_seconds=120.0,
    )
    result = w.analyze(current, history, ci.POLICY["thresholds"])
    assert result["status"] == "REVIEW_RECOMMENDED"
    assert set(result["repeated_cost_codes"]) == {
        "CRITICAL_PATH_REGRESSION",
        "RUNNER_COST_TRADEOFF",
    }
    assert {a["action"] for a in result["recommendations"]} == {
        "check_new_requirements",
        "consider_merge",
    }


def test_duplicate_history_cannot_manufacture_two_of_three_confirmation():
    current = history_sample(4, 40)
    repeated = history_sample(3, 40)
    with pytest.raises(ValueError, match="duplicate historical run"):
        w.analyze(
            current,
            [repeated, deepcopy(repeated), history_sample(1)],
            ci.POLICY["thresholds"],
        )
    foreign = history_sample(2, 40)
    foreign["context"]["repository"] = "foreign/repository"
    assert "repository" in w.context_compatible(current, foreign)


def test_cost_intervals_and_named_group_owners_fail_closed():
    with pytest.raises(ValueError, match="job timestamp interval"):
        w.run_cost(
            {"status": "in_progress"},
            [
                {
                    "name": "bad",
                    "status": "completed",
                    "started_at": "2026-09-25T00:00:02+00:00",
                    "completed_at": "2026-09-25T00:00:01+00:00",
                }
            ],
            ci.POLICY,
        )
    policy = deepcopy(ci.POLICY)
    policy["placements"] = [
        p for p in policy["placements"] if p["kind"] != "shared-acquisition"
    ]
    with pytest.raises(ValueError, match="no approved owner"):
        w.validate_policy(policy)


def test_cost_needs_the_qualified_job_as_a_path_of_its_own():
    names = sorted(w.natural_jobs(ci.POLICY) - {w.QUALIFIED_JOB})
    start = "2026-11-28T00:00:00+00:00"

    def job(name, minutes):
        end = f"2026-11-28T00:{minutes:02d}:00+00:00"
        return {"name": name, "status": "completed", "started_at": start} | {
            "created_at": start,
            "completed_at": end,
        }

    run = {"status": "completed", "created_at": start, "updated_at": start}
    jobs = [job(name, 1) for name in names]
    cost = w.run_cost(run, jobs, ci.POLICY)
    assert not cost["complete"] and cost["missing_jobs"] == [w.QUALIFIED_JOB]
    # It needs the Linux wheel and nothing needs it: a path of two jobs.
    cost = w.run_cost(run, [*jobs, job(w.QUALIFIED_JOB, 9)], ci.POLICY)
    assert cost["complete"] and cost["longest_dependency_path_job_seconds"] == 600
    cost = w.run_cost(run, [*jobs, job(w.QUALIFIED_JOB, 0)], ci.POLICY)
    # A Python's path is four jobs: the Linux wheel (topology 7, SW-05), one job
    # that installs it, its completion, the aggregate.
    assert cost["longest_dependency_path_job_seconds"] == 240
    # A run of topology 4, with a Windows job, is not a run of this topology.
    windows = job("Windows 3.13 / sql-h-z", 1)
    cost = w.run_cost(run, [*jobs, job(w.QUALIFIED_JOB, 0), windows], ci.POLICY)
    assert not cost["complete"] and cost["longest_dependency_path_job_seconds"] is None
    wheel, lint = "Native / wheel linux-x86_64", "Native / Rust lint"
    for minutes, path in (
        # A package job is on its Python's path to the aggregate.
        ({"Package 3.13": 6}, 540),
        # The Compiler and target jobs need only the Linux wheel, which heads every
        # Python's path; the lint, DuckDB, oracle and test shard jobs are paths of
        # their own (PL.153 (4)).
        ({"Compiler 3.13": 7, lint: 2}, 600),
        ({"Target mysql": 7, wheel: 3}, 660),
        ({wheel: 9}, 720),
        ({lint: 12}, 720),
        ({"Native / tests windows-x86_64 exec": 13}, 780),
        # Each platform waits for its wheel and the Linux A/B results.
        ({"Native / A/B linux-x86_64": 9, "Native / wheel linux-aarch64": 3}, 660),
        ({"Native / wheel windows-x86_64": 12, "Native / A/B linux-aarch64": 2}, 780),
        ({"Native / wheel linux-aarch64": 12, "Native / A/B windows-x86_64": 2}, 780),
        ({"Native / wheel windows-x86_64": 12, "Native / A/B windows-x86_64": 2}, 840),
    ):
        jobs = [job(name, minutes.get(name, 1)) for name in names]
        cost = w.run_cost(run, [*jobs, job(w.QUALIFIED_JOB, 0)], ci.POLICY)
        assert cost["longest_dependency_path_job_seconds"] == path
