"""S04's loaded owners: the S01 executor premise and the S03 probe."""

import importlib.util
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]


def load(name, path):
    if name not in sys.modules:
        spec = importlib.util.spec_from_file_location(name, path)
        assert spec and spec.loader
        module = importlib.util.module_from_spec(spec)
        sys.modules[name] = module
        spec.loader.exec_module(module)
    return sys.modules[name]


s01 = load("s04_s01", ROOT / "scripts/phase68_executor_premise.py")
s03 = load("s04_s03", ROOT / "tests/_pietto_execution_qualification_probe.py")
