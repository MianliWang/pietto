### `pietto fetch` places pinned dependency packages

A new command, `pietto fetch --project ROOT --from DIR`, places each
dependency package of a `schema_version = 4` project whose directory is
missing, from the package's stream in a local directory: the file that
`package_pack.py` writes, named by the package's pin. `--from` may be given
more than once and is tried in order. Each stream must match its pin and
pass every rule that loading the package checks before anything is written;
fetch only creates, never overwrites, and on any refusal removes what the run
created. After the project loads as `check --project` loads it, fetch prints
`placed NS/NAME@VER at <mount> from <location>` or
`present NS/NAME@VER at <mount>` for each package. It writes text only, is
refused on Windows, and is kept alpha with the stream format and the
manifest's `source` key
([Fetching dependencies](../project-package.md#fetching-dependencies)).

| Case | Before | After |
| --- | --- | --- |
| `pietto fetch ...` | usage error: `pietto: error: argument command: invalid choice: 'fetch' (choose from check, emit-sql, explain, migrate, fmt, lsp)`, exit 2 | the run described above; a refusal prints `pietto fetch: error: <kind>: <text>` (`fetch_location`, `fetch_content` or `fetch_destination`) or the loader's errors as `check --project` prints them, exit 2 |
| `pietto fetch --sources ...` without `--ca-file` | the same usage error | usage error: `pietto fetch: error: --sources needs --ca-file`, exit 2 |
| `pietto fetch` on Windows | the same usage error | `fetch_destination`: `pietto fetch is unavailable on Windows; place each package directory by hand.`, exit 2 |
| `pietto --help`, and the usage line of every error of the main parser | `{check,emit-sql,explain,migrate,fmt,lsp}` | `{check,emit-sql,explain,migrate,fmt,lsp,fetch}`; `--help` also lists `fetch` with its help line |
