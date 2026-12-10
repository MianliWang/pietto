"""Shared package-artifact fixtures."""

from __future__ import annotations

import importlib.util
import sys
import tomllib
from pathlib import Path
from types import ModuleType
from typing import Any, cast


REPO_ROOT = Path(__file__).resolve().parents[1]
SMOKE_PATH = REPO_ROOT / "scripts" / "package_smoke.py"


def _load_module(name: str, path: Path) -> ModuleType:
    spec = importlib.util.spec_from_file_location(name, path)
    assert spec is not None
    assert spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


smoke = cast(Any, _load_module("pietto_package_smoke", SMOKE_PATH))


LICENSE_FILES = (
    "LICENSE",
    "THIRD_PARTY_NOTICES.md",
    "LICENSES/pgvector-0.8.6.txt",
    "LICENSES/PostgreSQL-18.6.txt",
    "LICENSES/SOURCES.md",
    "LICENSES/Apache-2.0.txt",
    "LICENSES/GCC-exception-3.1.txt",
    "LICENSES/GPL-3.0-or-later.txt",
    "LICENSES/LLVM-exception.txt",
    "LICENSES/Rust-1.100.0-COPYRIGHT-library.html",
    "LICENSES/Rust-crates.txt",
    "LICENSES/DuckDB-2.0.1/alp-LICENSE",
    "LICENSES/DuckDB-2.0.1/brotli-LICENSE",
    "LICENSES/DuckDB-2.0.1/cldr-release-48-LICENSE",
    "LICENSES/DuckDB-2.0.1/concurrentqueue-LICENSE",
    "LICENSES/DuckDB-2.0.1/duckdb-LICENSE",
    "LICENSES/DuckDB-2.0.1/fast_float-LICENSE",
    "LICENSES/DuckDB-2.0.1/fastpforlib-LICENSE",
    "LICENSES/DuckDB-2.0.1/fmt-LICENSE",
    "LICENSES/DuckDB-2.0.1/fsst-LICENSE",
    "LICENSES/DuckDB-2.0.1/httplib-LICENSE",
    "LICENSES/DuckDB-2.0.1/hyperloglog-LICENSE",
    "LICENSES/DuckDB-2.0.1/hyperloglog-redis-notice.txt",
    "LICENSES/DuckDB-2.0.1/hyperloglog-sds-notice.txt",
    "LICENSES/DuckDB-2.0.1/icu-data-LICENSE",
    "LICENSES/DuckDB-2.0.1/jaro_winkler-LICENSE",
    "LICENSES/DuckDB-2.0.1/lz4-LICENSE",
    "LICENSES/DuckDB-2.0.1/mbedtls-LICENSE",
    "LICENSES/DuckDB-2.0.1/merge-sort-tree-notice.txt",
    "LICENSES/DuckDB-2.0.1/miniz-LICENSE",
    "LICENSES/DuckDB-2.0.1/parquet-LICENSE",
    "LICENSES/DuckDB-2.0.1/parquet-format-NOTICE",
    "LICENSES/DuckDB-2.0.1/pcg-LICENSE",
    "LICENSES/DuckDB-2.0.1/pdqsort-LICENSE",
    "LICENSES/DuckDB-2.0.1/re2-LICENSE",
    "LICENSES/DuckDB-2.0.1/re2-rune-lucent-notice.txt",
    "LICENSES/DuckDB-2.0.1/robin-hood-notice.txt",
    "LICENSES/DuckDB-2.0.1/ska_sort-LICENSE",
    "LICENSES/DuckDB-2.0.1/skiplist-LICENSE",
    "LICENSES/DuckDB-2.0.1/snappy-LICENSE",
    "LICENSES/DuckDB-2.0.1/tdigest-LICENSE",
    "LICENSES/DuckDB-2.0.1/tdigest-NOTICES",
    "LICENSES/DuckDB-2.0.1/thrift-LICENSE",
    "LICENSES/DuckDB-2.0.1/thrift-NOTICE",
    "LICENSES/DuckDB-2.0.1/unicode-license.txt",
    "LICENSES/DuckDB-2.0.1/utf8proc-LICENSE",
    "LICENSES/DuckDB-2.0.1/vergesort-LICENSE",
    "LICENSES/DuckDB-2.0.1/yyjson-LICENSE",
    "LICENSES/DuckDB-2.0.1/zstd-LICENSE",
    "LICENSES/DuckDB-2.0.1/zstd-divsufsort-notice.txt",
)


def license_members() -> dict[str, bytes]:
    """The reviewed license files and their repository bytes, in declared order."""
    return {path: (REPO_ROOT / path).read_bytes() for path in LICENSE_FILES}


def runtime_dependency_specifiers() -> tuple[str, ...]:
    pyproject = tomllib.loads(
        (REPO_ROOT / "pyproject.toml").read_text(encoding="utf-8")
    )
    dependencies = pyproject["project"]["dependencies"]
    assert isinstance(dependencies, list)
    assert all(isinstance(dependency, str) for dependency in dependencies)
    return tuple(cast(list[str], dependencies))


def metadata_bytes() -> bytes:
    dependency_metadata = b"".join(
        f"Requires-Dist: {dependency}\n".encode("utf-8")
        for dependency in runtime_dependency_specifiers()
    )
    license_metadata = b"".join(
        f"License-File: {path}\n".encode("utf-8") for path in license_members()
    )
    contract = smoke._project_contract()
    classifier_metadata = b"".join(
        f"Classifier: {value}\n".encode("utf-8") for value in contract.classifiers
    )
    url_metadata = b"".join(
        f"Project-URL: {label}, {url}\n".encode("utf-8") for label, url in contract.urls
    )
    return b"".join(
        (
            b"Metadata-Version: 2.4\n",
            b"Name: pietto\n",
            f"Version: {contract.version}\n".encode("utf-8"),
            f"Keywords: {','.join(contract.keywords)}\n".encode("utf-8"),
            b"License-Expression: MIT\n",
            license_metadata,
            classifier_metadata,
            b"Requires-Python: >=3.13\n",
            url_metadata,
            dependency_metadata,
            b"Provides-Extra: arrow\n",
            b"Requires-Dist: pyarrow==26.0.1; extra == 'arrow'\n",
            b"Provides-Extra: execute-postgres\n",
            b"Requires-Dist: pyarrow==26.0.1; extra == 'execute-postgres'\n",
            b"Provides-Extra: execute-mysql\n",
            b"Requires-Dist: pyarrow==26.0.1; extra == 'execute-mysql'\n",
            b"Provides-Extra: execute-postgres-adbc\n",
            b"Requires-Dist: pyarrow==26.0.1; extra == 'execute-postgres-adbc'\n",
            b"Requires-Dist: adbc-driver-postgresql==1.13.0; extra == 'execute-postgres-adbc'\n",
            b"Provides-Extra: execute-duckdb\n",
            b"Requires-Dist: pyarrow==26.0.1; extra == 'execute-duckdb'\n",
            b"Provides-Extra: interop-pandas\n",
            b"Requires-Dist: pandas==3.1.1; extra == 'interop-pandas'\n",
            b"Provides-Extra: interop-polars\n",
            b"Requires-Dist: polars==2.1.0; extra == 'interop-polars'\n",
            b"Provides-Extra: interop-numpy\n",
            b"Requires-Dist: numpy==2.5.5; extra == 'interop-numpy'\n",
            b"Provides-Extra: interop-scipy\n",
            b"Requires-Dist: scipy==1.18.1; extra == 'interop-scipy'\n",
            b"Provides-Extra: interop-matplotlib\n",
            b"Requires-Dist: matplotlib==3.11.2; extra == 'interop-matplotlib'\n",
            b"Description-Content-Type: text/markdown\n",
            b"\n",
            (REPO_ROOT / "README.md").read_bytes(),
        )
    )
