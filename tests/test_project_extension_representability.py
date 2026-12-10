from __future__ import annotations

from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parents[1]
SPEC = REPO_ROOT / "docs/spec/phase57-pg-trgm-ltree-postgis-representability-v1.md"
EXPECTED_POSTGRES_REVISION = "724edf9bde9d356724ad384a2e196edc3c9f80f7"
EXPECTED_CONTENT_SHA256 = (
    "09eb10a0660a05ca180d43a23f1eda7aaf4b6198f5de249591317194cc9576b7"
)


def test_ltree_probe_is_frozen_nonproduction_and_has_no_schema_gap() -> None:
    spec = SPEC.read_text(encoding="utf-8")
    for value in (
        "c2cbeda96c73439b3033bcb00547fcd9bca8cd5f",
        "1c3543303f0ab96d2bdb1832f9ad6d43699cae75",
        "d46f5fcd02eb6a4ecec6d07fb8356c3f29c6b7b7",
        "e38e76b31e2defa6a26ca588c7043745d31cd574",
        "bc9a34dd591d1e4aba702cf8d0259dbb02c6b6be",
        "| Source tag | `REL_18_6` |",
        "| Extension release | `1.3` |",
        "| `NATIVE_TYPE` | 4 |",
        "| `SCALAR_FUNCTION` | 80 |",
        "| `OPERATOR` | 49 |",
        "| **Five-family total** | **133** |",
        "| `REPRESENTABLE_EXACT` | 61 |",
        "| `REPRESENTABLE_UNMODELED` | 72 |",
        "| `OUT_OF_SCOPE_BY_PHASE57` | 50 |",
        "| `SCHEMA_GAP` | 0 |",
        "ltree_gist",
        "_ltree",
        "_lquery",
        "native/native operators",
        "native-array/native-array combinations",
    ):
        assert value in spec
    assert not (REPO_ROOT / "src/pietto/semantic/extension_catalog_ltree.py").exists()


def test_postgis_bounded_audit_is_frozen_nonproduction_and_has_no_schema_gap() -> None:
    spec = SPEC.read_text(encoding="utf-8")
    for value in (
        "e174f9c3c7576f6a4eba6f98f5f7cf0f13cfeb3a",
        "94d984bd083635c1d253db0f87cf80b32548e406",
        "554b990454bcf7f30016b3ee70c41c6adc4d82f6",
        "3e679906b409d0fc99c2981026f83c2ecafb59c0",
        "88ef35afdf61d1889b4a9be5d247271871902985",
        "710c24e4254ca090b653404a0b76507fd44f85c2",
        "ced61b8c74e6345a956d8b6f730a62c80adb6761",
        "9009a74202c481d4101efb709656f93cdfc90bdf",
        "d8bbfa312c796746b648da289fa7c79638a78553",
        "release date: 2026-06-08",
        "| **Raw five-family declarations** | **824** |",
        "| **Five-family subtotal** | **20** | **12** | **32** |",
        "| **`OUT_OF_SCOPE_BY_PHASE57` subtotal** | **4** |",
        "| **Bounded corpus total** | **36** |",
        "`SCHEMA_GAP` is zero",
        "ST_Dump(geometry) RETURNS SETOF geometry_dump",
        "ST_AsMVT(anyelement)",
        "No `VARIADIC` declaration occurs",
        "SUPPORT postgis_index_supportfn",
        "generated/multi-source SQL assembly authority",
    ):
        assert value in spec
    assert "did not run SQLPP, Perl, Make, PostgreSQL, extension installation" in (
        " ".join(spec.split())
    )
    assert not (REPO_ROOT / "src/pietto/semantic/extension_catalog_postgis.py").exists()
    assert "full PostGIS support" not in spec


def test_spec_is_exact() -> None:
    spec = SPEC.read_text(encoding="utf-8")
    for heading in (
        "# A. pg_trgm Production Catalog",
        "# B. ltree 1.3 Representability Probe",
        "# C. PostGIS 3.6.4 Bounded Stress Audit",
    ):
        assert heading in spec
    for value in (
        EXPECTED_POSTGRES_REVISION,
        "1d6a9ddf259944cff08191edad2f2b44d399352f",
        "07bfcac93191ed91822e24e7a746e87ac3e9d0df",
        "4c6edf8c245143ef6412fecddd14f8a9e497444a",
        "64a0c219b5cbbd9ee01c53a254769c2744ddb9b0",
        "db122fce0ffcc32f4c34c15d6f37b5343d7e8cae",
        "9e74684eaddbebecb937350d86676a8d57671f0b",
        "| **Total** | **42** | **42** |",
        "| Matchability | `EXACT_MATCHABLE` | 26 |",
        "| Matchability | `CATALOGED_UNMODELED` | 16 |",
        "canonical byte length: 216386",
        EXPECTED_CONTENT_SHA256,
    ):
        assert value in spec
