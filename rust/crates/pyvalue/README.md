# pyvalue: the contract-free value layer (r19 8.3)

- Status: a Stage 2 layer-0 crate (moved from `workspace/parity-kit`, lane `pyvalue`). The oracle is the behaviour of Pietto `main` `191f0eed` on CPython 3.13.13 (the sandbox's `oracle/venv-191f0eed` and `oracle/ORACLE.md`). When the oracle moves to another patch release, rerun `tools/gen_unicode_tables.py` and the differential tests.
- Scope: the Python value-layer primitives that Pietto's output bytes depend on, reproduced byte for byte in Rust and tested differentially against the oracle interpreter. **No Pietto product module is ported** (R2); `tomllib` and `argparse` are not emulated (r19 8.3). The one exception is the crate-dag inversion "pyvalue": `json::dumps_canonical` is `project_sql_emission_contract.canonical`.
- Build constraints: std only, apart from `sha2` (`=0.11.3`, MIT OR Apache-2.0, already in the workspace `Cargo.lock`, for `hashlib`) and `getrandom` (`=0.4.4`, MIT OR Apache-2.0, already in the lock, for `os.urandom`, lane winfix), and on Unix `rustix` (`=1.1.6`, Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT, already in the lock, for the `getrlimit` of `threading`); the workspace lints (`rust/Cargo.toml`): `unsafe_code = "forbid"`, `clippy::all = "deny"`, and `lib.rs` adds `#![forbid(unsafe_code)]` and `#![warn(missing_docs)]` (blueprint: `missing_docs` is on in this crate only); `panic = "unwind"`; `cargo clippy -p pyvalue --all-targets -- -D warnings` has no warnings; `cargo fmt --check -p pyvalue` is clean (this directory's `rustfmt.toml`: width 120).

## 1. Layout

Paths are relative to `rust/crates/pyvalue`.

| Path | Content |
|---|---|
| `src/pystr.rs` | `PyStr`: a Python `str`, lone surrogates allowed; its bytes are `s.encode("utf-8", "surrogatepass")`, and their order is code point order |
| `src/float.rs` | `repr(float)`, `float.hex()`, `float.fromhex()`, the floats of `json.dumps` |
| `src/int.rs` | `PyInt`: `str(int)`/`repr(int)` with the 4300-digit limit; `PyInt::parse` is `int(str)` (whitespace, sign, underscores, Unicode digits, the error text's `%.200R` truncation; integer literals are normalised through it too) |
| `src/decimal.rs` | `DecimalValue::parse` is `Decimal(str)` (NaN/sNaN/Infinity, libmpdec's exponent bounds); for finite values `format(d, "f")`, `str(d)`, `d.normalize()`, `d.quantize()` (at a given precision; Pietto uses 66), the numeric comparison `num_cmp`, `d.as_tuple()`, `float(d)` |
| `src/json.rs` | `json.dumps`: every argument combination Pietto passes; `dumps_canonical` (`canonical()`: compact, `sort_keys`, `ensure_ascii=False`, `allow_nan=False`, then `.encode("utf-8")`) |
| `src/json_read.rs` | `json.loads(str)`: the four hooks, the texts and positions of `JSONDecodeError`, the depth limit; `loads_bytes`: `json.loads(bytes)` (the UTF-8 and utf-8-sig paths of `detect_encoding`; UTF-16/32 are `KitUnsupported`) |
| `src/codec.rs` | UTF-8 encoding (strict, surrogateescape, backslashreplace, surrogatepass), UTF-16 length, UTF-8 decoding (strict, surrogateescape, surrogatepass), with CPython's error ranges and messages |
| `src/repr.rs` | `repr(str)`, `ascii(str)`; `Obj`: the `repr` of tuple, list, dict, dataclass and enum |
| `src/format.rs` | `format(int, spec)`: `[0][width](d|x|X|o)` (Pietto writes `06d 08d 02x 04x 04X 03o 02d`) |
| `src/hashlib.rs` | `hashlib.sha256(data).digest()`/`.hexdigest()` |
| `src/datetime.rs` | `date`/`datetime` (naive or with a fixed offset): `isoformat` (`auto`, `microseconds`), the C `fromisoformat` of 3.13 (week dates, any single-character separator, `Z` and `±HH[:MM[:SS[.ffffff]]]`) and its error texts |
| `src/uuid.rs` | `str(UUID)`, `UUID(text)` (the `urn:`/`uuid:`/`{}`/`-` rules, then `int(hex, 16)`); `uuid4().hex` |
| `src/os.rs` | `os.urandom`: the operating system's CSPRNG (Linux `getrandom(2)`, Windows `ProcessPrng`) |
| `src/threading.rs` | `threading.Thread` under `threading.stack_size(n)`: a call on a stack of a chosen size, or on the caller's own where a limit of the address space leaves no room for it |
| `src/path.rs` | `PurePosixPath`: `str(p)`, `p.parts`, `p.is_absolute()`, the component-wise path order (unlike the code point order of `PyStr`) |
| `src/unicode.rs` | `unicodedata.category`, `str.is*`, `lower` (with Final_Sigma)/`upper`/`casefold`, `split()`/`strip()`/`splitlines()`, the `\w`/`\d`/`\s` of `re` |
| `src/unicode_tables.rs` | Generated: tables read code point by code point from the oracle interpreter (CPython 3.13.13, unicodedata 15.1.0) |
| `tests/differential.rs`, `tests/support/mod.rs` | Deterministic generators (SplitMix64, fixed seeds) and the A/B differential |
| `tools/oracle_eval.py` | The oracle side: standard library only, no network, no subprocesses, run with `python -I` |
| `tools/gen_unicode_tables.py` | Generates `src/unicode_tables.rs` |
| `tools/scan_value_layer.py` | An `ast` census of the value-layer call sites in the oracle's tree (it neither imports nor runs the code it scans) |
| `inventory/value-layer-sites.md` | The census (191f0eed): 874 call sites, `file:line` by category |

## 2. Running

```bash
# PIETTO_SANDBOX: the Rust rebuild sandbox, which holds oracle/.
# PYVALUE_ORACLE_PYTHON: the oracle interpreter, CPython 3.13.13 of the oracle venv.
export PYVALUE_ORACLE_PYTHON="$PIETTO_SANDBOX/oracle/venv-191f0eed/bin/python"
cd rust
cargo clippy --offline -p pyvalue --all-targets -- -D warnings
cargo test --offline --release -p pyvalue
# Ten times the generated cases (about 5 million cells, about 90 s): add PYVALUE_CASES_SCALE=10.
# Without PYVALUE_ORACLE_PYTHON each suite is still judged, not skipped, against tests/oracle.sha256
# (the digests of the cases and Rust results last found equal to the oracle's, cell for cell); a
# scale other than 1 needs the oracle. oracle_eval.py accepts CPython 3.13.13 only.
# After changing the case generation or the result encoding: run with the oracle to 0 divergences,
# then write the new digest from the failure message back into tests/oracle.sha256.
# Each differential writes its divergences to $CARGO_TARGET_DIR/tmp/divergences-<suite>.txt
# (CARGO_TARGET_TMPDIR).

# Regenerate (with the oracle interpreter and -I, from crates/pyvalue):
"$PYVALUE_ORACLE_PYTHON" -I tools/gen_unicode_tables.py > src/unicode_tables.rs
"$PYVALUE_ORACLE_PYTHON" -I tools/scan_value_layer.py "$PIETTO_SANDBOX/oracle/src-191f0eed/src/pietto" --markdown > inventory/value-layer-sites.md
```

## 3. Value-layer inventory: the Python behaviour Pietto's bytes depend on

The full `file:line` table is `inventory/value-layer-sites.md` (paths relative to `src/pietto`, 191f0eed). The example line numbers below come from 90333319; the inventory holds the current ones. The main points:

| Behaviour | Pietto call sites (examples; the total in parentheses) | Kit |
|---|---|---|
| `json.dumps` with the default arguments (`ensure_ascii=True`, `(", ", ": ")`, `allow_nan=True`, NaN written as `NaN`) | `cli_json.py:145` and `_project/json_v2.py:97` (the stdout of CLI JSON), `_project/project_sql_emission_cli.py:1089`, `_project_explain/relation_columns.py:308` (48) | All 16 combinations tested |
| `json.dumps`, `ensure_ascii=False` | `_project/module_graph.py:1984`, `_project/source_selection.py:186/188`, `semantic/relationship_predicates.py:245`, `_project/project_sql_emission_paired.py:555` | As above |
| `json.dumps`, compact `(",", ":")` (± `ensure_ascii`, `sort_keys`, `allow_nan=False`) | `_lsp.py:1157`, `_project_explain/json_v1.py:118`, `_project/project_job_chunks.py:74`, `_project/project_sql_emission_contract.py:54`, `_project/project_query_block_ir_inspection.py` (12 sites) and others | As above; no site passes `indent`, `default`, `cls` or `skipkeys` |
| `json.dumps(..., sort_keys=True)` with the default separators | `_project/project_result_contract_pure_boundary.py:394/432/837/906`, `_project/project_completed_semantics.py:6476/6481` | str keys sort by code point; non-str keys: section 6 |
| `json.loads` | Default arguments at 101 sites; hooks at 10: `object_pairs_hook` (`unique_pairs`, `_unique`, `_pairs`), `parse_float`/`parse_int`/`parse_constant` (`_finite`, `_nonfinite`, `_no_float`, `_integer`, `_raw_float`…) (111) | Every behaviour of reading a `str`; the hooks are closures, with their depth cost |
| `repr(float)` (SQL literals) | `sql/render.py:53`, `sql/mysql_render.py:57`, `sql/sqlite_render.py:42`, `_project/project_sql_emission_parameters.py:403`, `_project/project_sql_emission_portable_schema.py:1225`, `_project/project_sqlite_sql.py:327`, `_project/project_duckdb_sql.py:442` (`{value!r}`) | `float::repr` |
| `float.hex()` / `float.fromhex()` (the wire format and round-trip checks) | hex: `_project/project_compiled_schema.py:302`, `_project/project_sql_emission_parameters.py:473`, `_project/project_sql_plan_pure_boundary.py:79`; fromhex: `_project/project_compiled_schema.py:320`, `_project/project_job_chunks.py:109`, `_project/project_result_contract_pure_boundary.py:228`, `_project/project_sql_plan_pure_boundary.py:76` | `float::hex`, `float::fromhex` (step by step as `float_fromhex`) |
| `float(text)` (numeric literals) | `ast_builder.py:2339` (at most 4096 characters), `semantic/constants.py:130`, `_project/project_sql_emission_contract.py:71` | The grammar leaves only ASCII literals (the lexer and a regex reject the rest first), and Rust's `str::parse::<f64>` rounds correctly too; verified indirectly through the `float(Decimal)` and JSON number suites |
| `str(int)` and the 4300-digit limit | `sql/render.py:49`, `sql/mysql_render.py:53`, `_project/project_sql_emission_parameters.py:401`, every int in JSON | `PyInt::repr` |
| `Decimal` | `_project/project_sql_emission_parameters.py:485-525` (`quantize`, `normalize`, `format(…, "f")`), `_project/project_duckdb_sql.py:425-450`, `_project/project_duckdb_emission.py:909-926`, `_project/project_job_chunks.py:111` (17) | `decimal::PyDecimal` |
| `repr(str)` and `{x!r}` | `repr()` at 12 sites, `!r` at 66, for example `execution/_access.py:49-113`, `interop/_common.py:189-294`, `_project/package_rejection.py:155-166` | `repr::repr_str`, `ascii_str` (for `str` only) |
| `unicodedata.category` | `parser_api.py:811` (`Zs`), `_project_explain/model.py:157` and `sql/mysql_render.py:69` (`Cc`) | `unicode::category` |
| `str.isidentifier` / `isprintable` / `isspace` and others | `_editor_completion.py:64`, `_project/project_compiled_verification.py:1234`; `sql/render.py:23`, `execution/_r2.py:243` and 4 job modules | Table-driven |
| `casefold` (34), `lower` (35), `upper` (47) | `sql/relations.py` (10 sites), `sql/mysql_relations.py` (4), `ir/lowering.py:822`, `_generated_names.py:22/23` and others | The full mappings plus CPython's Final_Sigma |
| `split()`/`strip()` (42), `splitlines()` | `_output_file.py:219` and others | Python's definitions of whitespace and line breaks |
| `\w`, `\d`, `\s` of `re` (without `re.ASCII`) | `sql/mysql_paired.py:64`, `_project/project_sql_emission_paired.py:386`, `_project/project_postgres_source_assurance.py:42` | `is_re_word`/`is_re_digit`/`is_re_space` |
| Codecs | `encode("utf-8")` at 98 sites; `utf-16-le`: `_lsp.py:1192/1244`; `surrogatepass`: `parser_api.py:963`; `backslashreplace`: `_project/project_sql_emission_cli.py:1082`, `_project_explain/relation_columns.py:388` | `codec` |
| Standard streams | Measured under E0 (`LANG=C.UTF-8`): `sys.stdout` is UTF-8 with `surrogateescape`, `sys.stderr` UTF-8 with `backslashreplace` (`cli.py:1950-2049` writes the streams directly) | The two handlers of `codec::encode_utf8` |
| `str` ordering | `sorted`/`min`/`max` at 570 sites | The `Ord` of `PyStr` is code point order |

## 4. Differential results (first run against 90333319 on 2026-11-29; rerun against `oracle/venv-191f0eed` after the move into the Stage 2 workspace on 2026-12-02; the same day lane pyvalue2 added the last eight suites and the new loads and strings cells; CPython 3.13.13)

| Suite | Content | Cells (scale 1 / 10) | Divergent |
|---|---|---|---|
| scalars | Floats (every power of 10 and of 2 with its neighbours, subnormals, `-0.0`, the `1e16`/`1e-5` boundaries, NaN payloads, random bits): `repr`/`hex`/both `json.dumps`/the `fromhex` round trip; malformed `fromhex` inputs; ints (4299–4302 and 14341 digits included) | 268,415 / 2,635,415 | 0 |
| strings | 21 operations on random strings (ASCII, control characters, Latin, Greek Σ contexts, combining marks, lone surrogates, DC80–DCFF, non-BMP, private use); UTF-8 decoding of byte strings (strict, surrogateescape, surrogatepass) | 60,016 / 600,016 | 0 |
| json | 16 `dumps` combinations on random trees, plus 9998 and 9999 levels of nesting | 4,004 / 40,004 | 0 (another 1,776 / 16,676 fields not compared: `sort_keys` with non-str keys) |
| loads | Random and corrupted documents, hand-written edge cases, 9996–9999 levels of nesting, with the default and the pairs hook; the same documents as `bytes` (with a BOM, a double BOM, bad bytes, a leading NUL) | 25,036 / 249,521 | 0 (another 620 / 6,078 cells not compared: UTF-16/32 `bytes`) |
| decimals | `Decimal((sign, digits, exp))` and numeric literals | 50,018 / 500,018 | 0 |
| unicode | All 1,114,112 code points: 13 predicates, the category, three case mappings | 1,114,112 | 0 |
| sha256 | Every length from 0 to 300 bytes, random lengths up to 4,000 bytes | 2,301 / 20,301 | 0 |
| intparse | `int(str)`: digits, signs, underscores, ASCII and Unicode whitespace, every Unicode decimal digit, NUL, lone surrogates, 4299–4302 digits, the 200-character truncation | 30,704 / 300,704 | 0 |
| intformat | `format(int, spec)`: 18 specs × both signs and magnitudes up to 2^100 | 20,000 / 200,000 | 0 |
| repr | Random composite objects (tuple, list, dict, dataclass, enum, nested 3 deep, ints over 4300 digits included) | 10,000 / 100,000 | 0 |
| dectext | `Decimal(str)` (underscores, whitespace, Unicode digits, NaN/sNaN/Infinity, libmpdec's exponent bounds), 3 `quantize` calls, one comparison | 30,063 / 300,063 | 0 |
| isoformat | `date`/`datetime.fromisoformat` and both `isoformat` forms: extended, basic and week dates, every kind of separator, fractions, offsets, random corruption | 30,032 / 300,032 | 0 |
| uuid | `UUID(text)`: hyphens, braces, `urn:uuid:`, case, the whitespace, signs, underscores and Unicode digits that `int(_, 16)` accepts | 20,004 / 200,004 | 0 |
| paths | `str`, `parts` and `is_absolute` of `PurePosixPath`, path order and string order; ASCII `title` | 22,016 / 202,016 | 0 |

At scale 10 there are 6,762,206 cells in all (scale 1: 1,686,721), byte-identical (`max-abs-error` recorded as `0 (byte-identical)`). The self-healing loops are entries 831–836 of the ledger's `test_iterations`/`parity_iterations` (numbered clear of other lanes): three failures, each fixed in 1–2 iterations and each within 15 minutes.

## 5. Differences found between CPython and Rust (the kit follows CPython)

1. **Ties in the shortest float string**: when the exact value of a double lies exactly halfway between the two shortest candidates (for example `2**-25 = 2.98023223876953125e-08`), CPython (Gay's dtoa, mode 0) rounds the last digit to even, `...312e-08`; Rust's `{:e}` rounds up, `...313e-08`. About one random bit pattern in ten thousand (14 of the first round's 200,000). `float::tie_to_even` corrects it.
2. **Unicode version**: the `char` of Rust std is Unicode 18.0.0; CPython 3.13.13 is 15.1.0 (3.12.13 is 15.0.0, 3.14.5 is 16.0.0). The kit uses no `char` method of std; its tables are read from the oracle.
3. **Lone surrogates**: a Rust `String` cannot hold them; `PyStr` keeps surrogatepass bytes, so `"😀"` (two code points) stays distinct from `"\U0001f600"`.
4. **UTF-8 encoding error ranges**: CPython treats a run of consecutive surrogates as one range (`can't encode characters in position 2-3`); `surrogateescape` first writes the DC80–DCFF at the start of the range, then reports the error on the rest.
5. **Depth limits**: `json.dumps` and `json.loads` both stop at 9998 containers (the C recursion budget); calling a hook at the innermost level costs `loads` extra units: a C callable (a class, or the default `parse_constant`, which is `dict.__getitem__`, so a `NaN` inside 9998 nested arrays fails too) costs 1 more, with a message ending in `while calling a Python object`; a Python function costs 2 more, with a bare `maximum recursion depth exceeded`. Pietto's hooks are all Python functions, so `loads` with hooks really stops at 9996. The limit follows the C stack at the call site; the kit's numbers were measured with direct calls from the Python level.
6. **New texts in 3.13**: `Illegal trailing comma before end of array/object` (3.12.13 reports `Expecting value` for the same input, at another position); the digit-limit message of `str→int` includes `value has N digits`, that of `int→str` does not.
7. **A test-tooling trap**: CPython 3.13 joins a surrogate pair in a source literal into one code point (`'\U000103ff'`), so `oracle_eval.py` always passes strings as the hex of their surrogatepass bytes and never writes surrogates in source.

None of these is a divergence in the register's sense (`divergence-register-format.md`): the kit's output equals the oracle's. Items 2, 5 and 6 are R-CPY candidates: on `pure-3.12.13~current` and `pure-3.14.5~current`, the reference output of the corpus cells that reach these code points, depths or errors changes with the interpreter.

## 6. What is left

Lane pyvalue2 (2026-12-02) did most of what this section used to list: `hashlib.sha256`, `int(str)`, format specs, composite `repr`, `Decimal(str)`/`quantize`/comparison, `isoformat`/`fromisoformat` of `date`/`datetime`, UUID, `PurePosixPath` with both path orders, `str.title` (ASCII), `json.loads(bytes)` (both UTF-8 paths) and UTF-8 surrogatepass decoding, each with an oracle differential (the suites `sha256`, `intparse`, `intformat`, `repr`, `dectext`, `isoformat`, `uuid` and `paths` of section 4, and the new cells of `loads` and `strings`). Still not done:

- `sort_keys=True` with non-str keys: `KitUnsupported`. Read one by one, the 20 `sort_keys=True` call sites of 191f0eed all take a `json.loads` result or a literal dict with str keys (`project_result_contract_pure_boundary`, `project_sql_emission_levels`/`sum_forms`/`paired`/`verification`, `project_completed_semantics`, `project_job_*`, `project_result_ipc`, `project_execution_source`); none was found that can meet a non-str key. To be done if a corpus cell reaches one.
- The UTF-16 and UTF-32 paths of `json.loads(bytes)` (`detect_encoding` sees a BOM or a NUL in the first two bytes): `KitUnsupported`. The bytes entry points (`project_compiled_verification.py:5024`, `project_compiled_lowering.py:97`, `project_sql_emission.py:1142/1158`, `project_sql_emission_verification.py:194/1220`, `project_sql_emission_cli.py:298/1130`) read UTF-8 that Pietto itself produced with `.encode()`; only a tampered file takes those paths. `object_hook` has no call site.
- `Decimal` arithmetic: no call site (the 8 modules of 191f0eed that import `Decimal` only construct, compare, `quantize`, `normalize` and format). `normalize` beyond the default `Emin`/`Emax` is still `KitUnsupported`.
- `str.title` is ASCII only (its one call site, `semantic/capability_inventory.py:681`, titles internal ASCII names); non-ASCII is `KitUnsupported` (it needs the titlecase and cased tables).
- `PureWindowsPath` (`_lsp.py:1202/1203`, `semantic/extension_catalog.py:41`) is not done: a matter for the Windows cells.
- `datetime.isoformat` has only the `auto` and `microseconds` values of `timespec` (the only two Pietto passes); `fold` does not change the text and is not modelled.
- The depth limits follow the call site's C stack: they must be measured at Pietto's real call sites in corpus cells (the depth facts of r19 8.1 item 3).
- The Unicode tables are pinned to CPython 3.13.13 / Unicode 15.1.0: if the freeze moves to another patch release, regenerate them and rerun the differentials (every 3.13.x should be 15.1.0).
- `PYTHONHASHSEED` changes set iteration order; whether any output carries such an order is not a value-layer matter but belongs to the Stage 1 audit.
- The numbers were first taken against 90333319 and retaken against 191f0eed on 2026-12-02: the same interpreter, 3.13.13, a byte-identical regenerated `unicode_tables.rs`, 0 divergences. Retake them when the oracle changes.
