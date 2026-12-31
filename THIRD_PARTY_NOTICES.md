# Third-party notices

Pietto's own code is licensed under the MIT License; see [LICENSE](LICENSE). Some
material in Pietto's distributions comes from, or is derived from, third-party
projects. Two of them, psycopg and MySQL Connector/Python, have licenses that the
`License-Expression` of the wheels names beside MIT.
This file lists that material for each distribution channel. The original
license texts are in [LICENSES/](LICENSES/), and
[LICENSES/SOURCES.md](LICENSES/SOURCES.md) records the upstream commit, archive
snapshot or tracked artifact and the SHA-256 of each text. This file is
provided for attribution; it is not legal advice.

## Wheels and dependencies

From 0.2.4 Pietto publishes only the native wheels that
[Native wheels](#native-wheels) lists, and no sdist; `0.2.3`'s
`py3-none-any` wheel and sdist keep the notices of their own release. Each
native wheel compiles the material below into its extension module from
Pietto's own Rust crates under `rust/`: lists and tables copied from another
project's files or read from its server, and Rust code that follows another
project's code. The names, codes and limits that Pietto's own code picks to
work with another system are not listed. Each wheel carries the license
texts that the table names in its `.dist-info/licenses/`. The ANTLR-generated
lexer, parser and visitor that `0.2.3`'s wheel carried in `pietto/generated/`
are in no wheel: the native parser is Pietto's own, and the generated
Python parser stays in the repository for development only
([GitHub source archive](#github-source-archive)).

| Material | Location | Upstream | License text |
| --- | --- | --- | --- |
| PostgreSQL 18 interface data: node field lists, builtin type OIDs with their I/O function names, and reserved words; and the rule by which PostgreSQL names an output without a label (`FigureColname`) | `rust/crates/pietto-exec/src/_project/project_postgres_source_assurance_verification.rs`, `rust/crates/pietto-exec/src/_project/project_execution_reader.rs`, `rust/crates/pietto-import/src/parse.rs`, `rust/crates/pietto-import/src/map.rs` | PostgreSQL 18 | `LICENSES/PostgreSQL-18.6.txt` |
| MySQL 8.4 interface data: the column-type codes of the client/server protocol, reserved words, and the names of builtin functions and of the `utf8mb4` collations | `rust/crates/pietto-exec/src/_project/project_execution_reader.rs`, `rust/crates/pietto-exec/src/_project/project_mysql_view_admission.rs`, `rust/crates/pietto-emit/src/_project/project_mysql_enum.rs`, `rust/crates/pietto-import/src/parse.rs` | Interface constants and names of MySQL 8.4 | No upstream text is copied |
| The TOML 1.0 parser, translated function for function from `tomllib` of CPython 3.13.13, which comes from the tomli project | `rust/crates/pietto-toml/src/tomllib/` | tomli: MIT, Copyright (c) 2021 Taneli Hukkinen | `LICENSES/tomli-2.3.0.txt` |
| Code that follows CPython's own, in places function for function: command-line parsing and help (`argparse`, `textwrap`, `shutil`); how `str`, `int`, `float`, `decimal`, `datetime`, `uuid` and `json` read, write and refuse values; file paths (`pathlib`, `posixpath`, `ntpath`), URLs (`urllib.parse`) and IP addresses (`ipaddress`); `os.stat` and `os.mkdir` on Windows | `rust/crates/pietto-argparse/src/`, `rust/crates/pyvalue/src/`, `rust/crates/pietto-winfs/src/lib.rs`, and single functions in other crates, where a comment names the CPython function | CPython 3.13.13: PSF-2.0, Copyright (c) 2001-2024 Python Software Foundation; `textwrap` also Copyright (C) 1999-2001 Gregory P. Ward, and `ipaddress` Copyright 2007 Google Inc. | `LICENSES/CPython-3.13.13.txt` |
| How Python's `sqlite3` runs a statement, its errors and its names of SQLite's result codes | `rust/crates/pietto-drivers/src/sqlite/`, `rust/crates/pietto-execution/src/execution/_errors.rs` | `sqlite3` of CPython 3.13.13, which comes from pysqlite: PSF-2.0, and pysqlite's notice, Copyright (C) 2004-2005 Gerhard Häring | `LICENSES/CPython-3.13.13.txt`, `LICENSES/CPython-3.13.13-pysqlite-notice.txt` |
| The PostgreSQL client of `postgres_rows`: the exception class of each SQLSTATE and condition, the table of types, when a statement is prepared, how parameters and arrays are converted, and the steps and error texts of a connection and a cursor | `rust/crates/pietto-drivers/src/postgres/` | psycopg 3.3.9, except in `tls.rs`: LGPL-3.0-only, Copyright (C) 2020 The Psycopg Team. The traffic with the server and its TLS follow libpq 18.6: PostgreSQL License | `LICENSES/psycopg-3.3.9.txt`, `LICENSES/GPL-3.0-or-later.txt` (the license that it supplements), `LICENSES/PostgreSQL-18.6.txt` |
| The MySQL client of `mysql_rows`: packets, commands, results, conversions, exception classes and error texts | `rust/crates/pietto-drivers/src/mysql/` | MySQL Connector/Python 26.10.0: GPL-2.0-only with the additional permissions of its license file, among them the Universal FOSS Exception 1.0; Copyright (c) 2009, 2026, Oracle and/or its affiliates | `LICENSES/MySQL-Connector-Python-26.10.0.txt` |
| Unicode character data: the tables of version 15.1.0 behind Python's `str` methods and `re` classes, the code points that versions 15.0.0 and 16.0.0 treat differently, and those that version 16.0.0 calls default ignorable | `rust/crates/pyvalue/src/unicode_tables.rs`, `rust/crates/pietto-argparse/src/unicode_delta.rs`, `rust/crates/pietto-syntax/src/change.rs` | The Unicode Character Database, the first two read through CPython's `unicodedata`: Unicode-3.0 | `LICENSES/DuckDB-2.0.1/unicode-license.txt` |
| The message layout and the order of writes of Arrow C++'s IPC stream writer, how its reader finds the end of a message, and Arrow's type names and buffer sizes as PyArrow gives them | `rust/crates/pietto-results/src/arrow_ipc_cpp.rs`, `rust/crates/pietto-results/src/_project/project_result_ipc.rs`, `rust/crates/pietto-results/src/_project/project_arrow_result.rs`, `rust/crates/pietto-interop/src/pyarrow.rs`, `rust/crates/pietto-drivers/src/postgres_adbc/types.rs`, `rust/crates/pietto-drivers/src/postgres_adbc/array.rs`, `rust/crates/pietto-exec/src/_project/project_duckdb_result.rs` | Apache Arrow 26.0.1: Apache-2.0, with its NOTICE file | `LICENSES/Apache-2.0.txt`, `LICENSES/Arrow-26.0.1-NOTICE.txt` |
| The name of a driver library's entry point, and the driver manager's error classes and texts | `rust/crates/pietto-adbc/src/lib.rs`, `rust/crates/pietto-drivers/src/postgres_adbc/mod.rs` | Apache Arrow ADBC's driver manager 1.13.0: Apache-2.0, with its NOTICE file | `LICENSES/Apache-2.0.txt`, `LICENSES/Arrow-ADBC-1.13.0-NOTICE.txt` |
| The Python exception class for each type of DuckDB error | `rust/crates/pietto-drivers/src/duckdb/mod.rs` | DuckDB's Python package 2.0.1: MIT | `LICENSES/DuckDB-2.0.1/duckdb-LICENSE` |
| The steps and names of ANTLR's default error recovery, which the native parser imitates in its own code | `rust/crates/pietto-syntax/src/parser.rs`, `rust/crates/pietto-diag/src/errors.rs` | ANTLR 4.13.2: BSD-3-Clause | `LICENSES/ANTLR-4.13.2.txt` |
| The project names that dbt Core reserves, and the time units, column names and SQL words that MetricFlow refuses as names | `rust/crates/pietto-emit/src/_project/project_dbt_export.rs`, `rust/crates/pietto-emit/src/_project/project_dbt_semantics.rs` | dbt Core 1.12, Copyright 2021 dbt Labs, Inc., and MetricFlow 0.214.0, Copyright 2025 dbt Labs, Inc.: Apache-2.0; their packages hold no NOTICE file | `LICENSES/Apache-2.0.txt` |
| The token and rule numbers and names of Pietto's grammar, and tables computed from it | `rust/crates/pietto-diag/src/generated/pietto_parser.rs`, `rust/crates/pietto-syntax/src/tokens.rs`, `rust/crates/pietto-syntax/src/follow.rs`, `rust/crates/pietto-syntax/src/frames_table.rs` | Read from the parser that the ANTLR 4.13.2 tool generates from Pietto's own grammar (`grammar/Pietto.g4`), the first three by `scripts/gen_parser_tables.py`; they hold no code from ANTLR's templates | No upstream text is copied |
| The names of the IANA time zone database's zones and links, and its version | `rust/crates/pietto-semantic/src/generated/time_zones.rs` | Generated by `scripts/gen_time_zones.py` from the `tzdata` distribution, whose release the file names; the database is in the public domain, and its rules are not included | No upstream text is copied |

Dependencies are installed from their own distributions and are not bundled.
From 0.2.4 the core package depends on no other distribution; `0.2.3`
required `antlr4-python3-runtime` 4.13.2 (`License: BSD`), and only the
extras install the distributions below.
From 0.2.8 `analytics` selects the union of `arrow` and all
five `interop-*` extras in the table, including their transitive dependencies.
The table gives the license fields of the distributions' core metadata.
The original review on 2026-11-15 covered the wheels and sdists then
listed in `uv.lock`. On 2026-12-14 we checked every locked wheel and sdist
of pandas 3.1.2, polars 2.2.0, polars-runtime-32 2.2.0, fonttools 4.69.1
and tzdata 2026.6.
Apart from line endings, whitespace and file paths inside license texts,
the fields agree across a package's wheels and sdist unless its row says
otherwise.

| Distribution | Version | Installed by | License fields of the core metadata |
| --- | --- | --- | --- |
| `pyarrow` | 27.0.0 | `arrow` and every `execute-*` extra | `License-Expression: Apache-2.0` |
| `adbc-driver-postgresql` and `adbc-driver-manager` | 1.13.0 | `execute-postgres-adbc`, `adbc-driver-manager` through `adbc-driver-postgresql` | `License-Expression: Apache-2.0` |
| `pandas` | 3.1.2 | `interop-pandas` | `License-Expression: BSD-3-Clause`. Its 18 further license files cover code it vendors. |
| `polars` | 2.2.0 | `interop-polars` | `License:` the MIT license text, with copyright lines for Ritchie Vink and, for some portions, NVIDIA CORPORATION & AFFILIATES; and the classifier `License :: OSI Approved :: MIT License`. |
| `polars-runtime-32` | 2.2.0 | `interop-polars`, through `polars` | No `License` or `License-Expression` field; the classifier `License :: OSI Approved :: MIT License`. Its license file has the same text as that of `polars`. |
| `numpy` | 2.5.5 | `interop-numpy`; through other packages, `interop-pandas`, `interop-scipy` and `interop-matplotlib` | `License-Expression: BSD-3-Clause AND 0BSD AND MIT AND Zlib AND CC0-1.0` |
| `scipy` | 1.18.1 | `interop-scipy` | `License:` a full license text, and the classifier `License :: OSI Approved :: BSD License`. In the sdist the text is SciPy's own BSD 3-clause license. In the wheels the licenses of OpenBLAS, LAPACK and the GCC runtime library follow it, and in the wheels other than the Windows ones also that of libquadmath. |
| `matplotlib` | 3.11.2 | `interop-matplotlib` | `License:` a full license text, and the classifier `License :: OSI Approved :: Python Software Foundation License`. In the sdist the text is Matplotlib's own PSF-based license agreements, for versions 1.3.0 and later and for earlier versions. In the wheels the licenses of the fonts, color schemes and code that they bundle follow them. |
| `typing-extensions` | 4.16.0 | `execute-postgres-adbc`, through `adbc-driver-manager` | `License-Expression: PSF-2.0` |
| `tzdata` | 2026.6 | `interop-pandas` and `interop-matplotlib` on every platform, through `python-dateutil` | `License: Apache-2.0` |
| `python-dateutil` | 4.0.0 | `interop-pandas` and `interop-matplotlib` | `License-Expression: BSD-3-Clause` |
| `contourpy` | 1.4.0 | `interop-matplotlib` | `License-Expression: BSD-3-Clause` |
| `cycler` | 0.12.1 | `interop-matplotlib` | `License:` a BSD 3-clause license text ("Copyright (c) 2015, matplotlib project"), and the classifier `License :: OSI Approved :: BSD License`. |
| `fonttools` | 4.69.1 | `interop-matplotlib` | `License: MIT`. Its second license file covers material that the project includes: fonts for testing, under the SIL Open Font License 1.1; Adobe AGL and AGLFN, under a BSD 3-clause license; cu2qu (Copyright 2016 Google Inc.), under the Apache License 2.0; and code in `fontTools.misc.filesystem` derived from PyFilesystem2, under the MIT License. |
| `kiwisolver` | 1.5.1 | `interop-matplotlib` | `License:` the Kiwi licensing terms (the Modified BSD License, Nucleic Development Team), and the classifier `License :: OSI Approved :: BSD License`. |
| `packaging` | 26.4 | `interop-matplotlib` | `License-Expression: Apache-2.0 OR BSD-2-Clause` |
| `pillow` | 13.0.0 | `interop-matplotlib` | `License-Expression: MIT-CMU` |
| `pyparsing` | 3.3.4 | `interop-matplotlib` | `License-Expression: MIT` |

In the CPython 3.13 manylinux x86-64 wheels that were inspected, several of
these dependencies bundle or statically link further native libraries:

- The license files of `pyarrow`, `adbc-driver-postgresql`,
  `adbc-driver-manager`, `pillow`, `numpy` and `scipy` describe the native
  libraries that they bundle or link
  statically; for `scipy` this holds only for its shared libraries (see
  below). `pillow` vendors 18 shared libraries, among them libjpeg, libpng,
  libtiff, libwebp, FreeType, HarfBuzz, Little CMS and OpenJPEG. `numpy`
  and `scipy` vendor OpenBLAS (BSD-3-Clause, with LAPACK under
  BSD-3-Clause-Open-MPI), the GCC runtime library (GPL-3.0-or-later WITH
  GCC-exception-3.1) and libquadmath (LGPL-2.1-or-later); the
  `License-Expression` of `numpy` does not include the licenses of LAPACK,
  the GCC runtime library or libquadmath.
- `matplotlib` links FreeType, HarfBuzz, libraqm, SheenBidi and Qhull into
  its extension modules, and its license file describes them. Its
  `_image`, `_path` and `backends/_backend_agg` modules also contain code
  from Anti-Grain Geometry (AGG), whose `agg::` symbols they hold; its
  license file does not mention AGG.
- The extension modules of `scipy` also contain code from libraries that
  SciPy vendors. Their symbols and strings show, among others, HiGHS,
  SuperLU, UNU.RAN, ARPACK, PROPACK, Boost.Math, Cephes, Faddeeva,
  BiasedUrn and fast_matrix_market; the license file of its wheels mentions
  none of them. Qhull, DOP853, DUCC and uarray have their own license files
  inside the package: `scipy/spatial/qhull_src/COPYING_QHULL.txt`,
  `scipy/integrate/LICENSE_DOP`, `scipy/fft/_duccfft/LICENSE.md` and
  `scipy/_lib/_uarray/LICENSE`.
- `polars-runtime-32` has one extension module and no separate shared
  library. Its wheel carries a CycloneDX 1.5 SBOM,
  `sboms/polars-runtime-32.cyclonedx.json` in its `.dist-info`, that lists
  360 Rust crates with an SPDX license expression for each; 343 have the
  scope `required`, and 17 build-time dependencies such as `cc` and `cmake`
  have the scope `excluded`. The required ones include `aws-lc-sys`
  (AWS-LC), `ring`, `rustls`, `tokio`, `zstd-sys` (zstd 1.5.7), `lz4-sys`
  (LZ4 1.10.0), `brotli` and `tikv-jemalloc-sys` (jemalloc 5.4.0). Its
  only license file, the Polars MIT license, contains none of their license
  texts.
- The wheels of `pillow` and `scipy` also carry CycloneDX SBOMs in their
  `.dist-info/sboms/`. That of `pillow` lists 24 components with SPDX
  license identifiers; it includes optional libraries that the inspected
  wheel does not bundle (libimagequant, FriBiDi) and omits some that it
  does (for example libpng and liblzma). The SBOMs that auditwheel wrote
  name only the system libraries that it copied in, without licenses:
  libXau for `pillow`, and libgfortran and libquadmath for `scipy`.
- Extension modules of `contourpy`, `matplotlib` and `scipy` contain code
  compiled from pybind11 and that of `kiwisolver` from cppy; the license
  files of these packages do not mention these binding libraries.
- Apart from `pyarrow`, `pillow`, `numpy` and `scipy`, no wheel that an
  `interop-*` extra installs bundles a shared library: the extension modules
  of `polars-runtime-32`, `pandas`, `matplotlib`, `fonttools`, `kiwisolver`
  and `contourpy` are built from their own sources and from third-party
  sources that they vendor, and the other wheels are pure Python.

Wheels for other platforms were not inspected for bundled native libraries.

## Native wheels

From 0.2.4 Pietto ships one wheel per platform, each
`pietto-<version>-cp313-abi3-<tag>.whl`: Linux x86-64 and aarch64
(`manylinux_2_28_x86_64`, `manylinux_2_28_aarch64`), macOS arm64
(`macosx_11_0_arm64`) and Windows x86-64 (`win_amd64`). Besides the Python
sources, each holds one extension module, `pietto/_native.abi3.so`
(`pietto/_native.pyd` on Windows), compiled from Pietto's Rust crates under
`rust/`, which are covered by [LICENSE](LICENSE);
[Wheels and dependencies](#wheels-and-dependencies) lists material from other
projects that these crates hold. The extension also contains the third-party
material below. Every license text that these two sections name is in each of
the four wheels' `.dist-info/licenses/`, and
`tools/native/release/check_wheel.py` checks that before a release. The C++
runtime rows say which platform each applies to.

| Material | How it is in the extension | License | License text |
| --- | --- | --- | --- |
| Rust crates from crates.io, and the `duckdb` crate vendored in `rust/vendor/duckdb` | The crates that `pietto-native` links on the four targets; build scripts and procedural macros run only at build time and are not listed. `scripts/gen_native_notices.py` generates the list from `rust/Cargo.lock`, with each crate's license expression, the targets that link it and its license files. `aws-lc-sys` compiles AWS-LC, with code from BoringSSL, OpenSSL and the other projects that its license file lists, public-domain Keccak and AES reference code among them; that file covers it. `sqlparser` 0.64.0, which reads SQL for `pietto import` and for `pietto contract draft --queries`, includes software developed at The Apache Software Foundation (http://www.apache.org/); the list repeats its `NOTICE.TXT`. | Per crate; each is MIT, Apache-2.0, BSD, ISC, Unicode or Zlib, or offers one of them | `LICENSES/Rust-crates.txt`. It marks the crates whose package has no license file: for Apache-2.0 the text is `LICENSES/Apache-2.0.txt`, and the vendored `duckdb` crate is MIT, from the same project as `libduckdb-sys`, whose license file it lists |
| The Rust standard library, Rust 1.100.0 | `std`, `core` and `alloc` and the crates they depend on, in every Rust binary | MIT OR Apache-2.0, and its dependencies' licenses | `LICENSES/Rust-1.100.0-COPYRIGHT-library.html`, the notices file that the Rust toolchain ships as `share/doc/rust/COPYRIGHT-library.html` |
| SQLite 3.53.2 | Compiled from the amalgamation that `libsqlite3-sys` 0.38.2 bundles | Public domain | No text is required |
| DuckDB v2.0.1 (commit `8d78114e90a53823803660bf821f6073ac87da8c`), with the `core_functions`, `icu`, `json` and `parquet` extensions | Compiled from the `duckdb.tar.gz` that `libduckdb-sys` 1.20001.0 ships, which carries no license file; the texts below are the upstream files at that commit, or the line ranges of its sources that `LICENSES/SOURCES.md` names | MIT | `LICENSES/DuckDB-2.0.1/duckdb-LICENSE` |
| libstdc++ and the GCC runtime (Linux wheels) | The extension loads the system's `libstdc++.so.6` and `libgcc_s.so.1`. The manylinux image's GCC toolset (GCC 14.2.1) links into it the parts of libstdc++ newer than that system library, and GCC's start-up objects | GPL-3.0-or-later WITH GCC-exception-3.1; the exception lets code compiled with GCC and linked with its runtime be distributed under any terms | `LICENSES/GPL-3.0-or-later.txt`, `LICENSES/GCC-exception-3.1.txt` |
| libc++ (macOS wheel) | The extension loads the system's `libc++`; templates from its headers are compiled into it | Apache-2.0 WITH LLVM-exception; the exception waives the attribution terms for code compiled from it | `LICENSES/Apache-2.0.txt`, `LICENSES/LLVM-exception.txt` |
| The static MSVC runtime (Windows wheel) | Linked statically (`+crt-static`): the Universal C Runtime, the Visual C++ runtime and the C++ standard library | Microsoft's license terms for the distributable code of Visual Studio | No text is required, and none is included |

DuckDB bundles code from these projects. Where a project offers a choice of
licenses, Pietto takes the one named first.

| Project | Part of DuckDB | License | License text |
| --- | --- | --- | --- |
| concurrentqueue (Cameron Desrochers) | core | BSD-2-Clause (of BSD-2-Clause OR BSL-1.0); `lightweightsemaphore.h` Zlib | `LICENSES/DuckDB-2.0.1/concurrentqueue-LICENSE` |
| fast_float | core | MIT | `LICENSES/DuckDB-2.0.1/fast_float-LICENSE` |
| fastpforlib (Daniel Lemire) | core | Apache-2.0 | `LICENSES/DuckDB-2.0.1/fastpforlib-LICENSE` |
| {fmt} 6.1.2 | core | MIT, with an exception for object code | `LICENSES/DuckDB-2.0.1/fmt-LICENSE` |
| FSST | core | MIT | `LICENSES/DuckDB-2.0.1/fsst-LICENSE` |
| cpp-httplib 0.53.1 | core | MIT | `LICENSES/DuckDB-2.0.1/httplib-LICENSE` |
| HyperLogLog, with Redis' `hyperloglog.c` and SDS 2.0 | core | MIT; the Redis parts BSD-3-Clause | `LICENSES/DuckDB-2.0.1/hyperloglog-LICENSE`, `LICENSES/DuckDB-2.0.1/hyperloglog-redis-notice.txt`, `LICENSES/DuckDB-2.0.1/hyperloglog-sds-notice.txt` |
| jaro_winkler (Max Bachmann) | core | MIT | `LICENSES/DuckDB-2.0.1/jaro_winkler-LICENSE` |
| Mbed TLS 3.6.7 | core | Apache-2.0 (of Apache-2.0 OR GPL-2.0-or-later) | `LICENSES/DuckDB-2.0.1/mbedtls-LICENSE` |
| miniz 2.0.8 | core | MIT | `LICENSES/DuckDB-2.0.1/miniz-LICENSE` |
| PCG (Melissa O'Neill) | core | MIT (of Apache-2.0 OR MIT; the copy holds the MIT text) | `LICENSES/DuckDB-2.0.1/pcg-LICENSE` |
| pdqsort (Orson Peters) | core | Zlib | `LICENSES/DuckDB-2.0.1/pdqsort-LICENSE` |
| RE2 | core | BSD-3-Clause; `util/rune.cc` and `util/utf.h` under Lucent Technologies' notice | `LICENSES/DuckDB-2.0.1/re2-LICENSE`, `LICENSES/DuckDB-2.0.1/re2-rune-lucent-notice.txt` |
| ska_sort (Malte Skarupke) | core | BSL-1.0 | `LICENSES/DuckDB-2.0.1/ska_sort-LICENSE` (it names the Boost license) |
| skiplist (Paul Ross) | core | MIT | `LICENSES/DuckDB-2.0.1/skiplist-LICENSE` |
| t-digest | core | Apache-2.0, with a NOTICES file | `LICENSES/DuckDB-2.0.1/tdigest-LICENSE`, `LICENSES/DuckDB-2.0.1/tdigest-NOTICES` |
| utf8proc 2.9.0 | core | MIT, and the Unicode data license | `LICENSES/DuckDB-2.0.1/utf8proc-LICENSE` |
| vergesort (Morwenn) | core | MIT; parts from pdqsort Zlib | `LICENSES/DuckDB-2.0.1/vergesort-LICENSE` |
| yyjson 0.9.0 | core, `json` | MIT | `LICENSES/DuckDB-2.0.1/yyjson-LICENSE` |
| Zstandard 1.5.6 | core | BSD-3-Clause (of BSD-3-Clause OR GPL-2.0-only); `dict/divsufsort.cpp` MIT (Yuta Mori) | `LICENSES/DuckDB-2.0.1/zstd-LICENSE`, `LICENSES/DuckDB-2.0.1/zstd-divsufsort-notice.txt` |
| ALP and ALPRD compression | core | MIT | `LICENSES/DuckDB-2.0.1/alp-LICENSE` |
| Merge sort tree (salesforce.com) | core | MIT | `LICENSES/DuckDB-2.0.1/merge-sort-tree-notice.txt` |
| robin-hood-hashing fragments (Martin Ankerl) | core | MIT; DuckDB keeps the copyright line and the upstream link | `LICENSES/DuckDB-2.0.1/robin-hood-notice.txt` |
| nanoarrow and the ADBC headers (Apache Arrow) | core | Apache-2.0; DuckDB keeps no NOTICE file for them | `LICENSES/Apache-2.0.txt` |
| MD5 (Colin Plumb) | core | Public domain | No text is required |
| Apache Thrift C++ runtime | `parquet` | Apache-2.0, with its NOTICE file | `LICENSES/DuckDB-2.0.1/thrift-LICENSE`, `LICENSES/DuckDB-2.0.1/thrift-NOTICE` |
| Apache Parquet format, code generated from `parquet.thrift` | `parquet` | Apache-2.0, with its NOTICE file | `LICENSES/DuckDB-2.0.1/parquet-LICENSE`, `LICENSES/DuckDB-2.0.1/parquet-format-NOTICE` |
| Brotli 1.1.0 | `parquet` | MIT | `LICENSES/DuckDB-2.0.1/brotli-LICENSE` |
| LZ4 1.9.4 | `parquet` | BSD-2-Clause | `LICENSES/DuckDB-2.0.1/lz4-LICENSE` |
| Snappy | `parquet` | BSD-3-Clause | `LICENSES/DuckDB-2.0.1/snappy-LICENSE` |
| Collation data from Unicode CLDR release-48 and the UCD 17.0.0 | `icu` | Unicode-3.0 | `LICENSES/DuckDB-2.0.1/cldr-release-48-LICENSE`, `LICENSES/DuckDB-2.0.1/unicode-license.txt` |
| Time-zone data from ICU's `icu-data` (tz 2026f) | `icu` | Unicode-3.0; the IANA tz data is public domain | `LICENSES/DuckDB-2.0.1/icu-data-LICENSE` |

## GitHub source archive

The archive of a tagged release contains the whole repository tree: everything
listed above, plus the following. GitHub's automatic `v0.2.10` source tar.gz
contains `tools/`, `tests/` and `docs/`. Pietto publishes wheels only on PyPI. The existing `v0.1.1`
archive belongs to its published commit and remains its own historical artifact.
The Pietto logo artwork it contains in `docs/assets/brand/` is © Mianli Wang,
all rights reserved, and is not covered by the MIT License that applies to the
code. No wheel contains it.

The source-only Linux review workspace has a separate Cargo lock. Its
[dependency inventory and Apache notice](tools/pietto-review/DEPENDENCIES.md)
explain how to inspect its full dependency graph. The review binaries are in
no wheel. `sqlparser`, which they share with `pietto import` and
`pietto contract draft`, is: [Native wheels](#native-wheels) covers it.

| Material | Location | Upstream | License text |
| --- | --- | --- | --- |
| ANTLR 4.13.2 complete tool jar. It bundles the ANTLR 4 tool and runtime 4.13.2, the ANTLR 3 runtime 3.5.3, StringTemplate 4.3.4, abego TreeLayout 1.0.3, and Unicode data generated with ICU4J 72.1. Its templates other than `codegen/Go/Go.stg` and `unicodedata.st` carry BSD or copyright headers: Terence Parr, Sam Harwell, Eric Vergnaud, Dan McLaughlin, Mike Lischke, Tiago Mazzutti, Tobe Osakwe, Larry Li, Janyou and The ANTLR Project on the code-generation and tool templates, and Kay Roepke on the message-format templates. The ANTLR 3 runtime's own source headers read "Copyright (c) 2005-2009 Terence Parr"; `LICENSES/ANTLR-3.5.3.txt` is the closest upstream text (see `LICENSES/SOURCES.md`). | `tools/antlr-4.13.2-complete.jar` | ANTLR project | `LICENSES/ANTLR-4.13.2.txt`, `LICENSES/ANTLR-4.13.2-Python3-template-header.txt`, `LICENSES/ANTLR-3.5.3.txt`, `LICENSES/StringTemplate-4.3.4.txt`, `LICENSES/TreeLayout-1.0.3.txt`, `LICENSES/TreeLayout-1.0.3-abego-apl-v10.html`, `LICENSES/ICU-72.1.txt` |
| ANTLR-generated lexer, parser and visitor, and their token and interpreter data, for development only | `tools/parser_oracle/` | Generated by the ANTLR 4.13.2 tool from Pietto's own grammar (`grammar/Pietto.g4`). The code follows ANTLR's Python3 code-generation template. | `LICENSES/ANTLR-4.13.2-Python3-template-header.txt` (the template's own BSD header: Terence Parr, Sam Harwell, Eric Vergnaud) and `LICENSES/ANTLR-4.13.2.txt` |
| Captured PostgreSQL 18.6 catalog output used as a test fixture | `tests/fixtures/phase68_postgres_source_nodes.json` | Output of a PostgreSQL 18.6 server | `LICENSES/PostgreSQL-18.6.txt` |
| Provenance records and short signature fragments of pgvector, pg_trgm, ltree and PostGIS | `docs/spec/phase57-*.md`, `tests/test_project_extension_*.py`, `tests/test_semantic_extension_catalog.py` | pgvector v0.8.6; PostgreSQL REL_18_6; PostGIS 3.6.4 | `LICENSES/pgvector-0.8.6.txt`, `LICENSES/PostgreSQL-18.6.txt`, `LICENSES/PostGIS-3.6.4-LICENSE.txt`, `LICENSES/PostGIS-3.6.4-COPYING.txt` |

Container images and drivers that tests pull at run time (for example
`postgres:18.7-bookworm` and the MySQL 8.4.13 community server image) are
referenced by digest only and are not part of any Pietto distribution.
