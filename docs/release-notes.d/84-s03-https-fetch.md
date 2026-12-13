### `pietto fetch` over HTTPS

`pietto fetch` now also takes https locations, `--from
https://pkgs.example/streams --ca-file ca.crt`, and with `--sources` fetches
a dependency that is in no `--from` location from the `source` of the entry
that declares it. Each GET is `GET <location>/<pin>`, one per connection and
one at a time, over TLS 1.3 or 1.2 verified against the CA file alone, with
no proxy, credential, cookie, compression, retry or redirect; only a 200 with
one `Content-Length` of at most 64 MiB is taken, a 404 or 410 moves on to the
next location, and the stream must still match its pin before any of it is
decoded. A GET has 60 seconds and the run 10 minutes, counted only while
fetch waits on the network. A `source` may name only a DNS name on port 443;
the CA file is the boundary for what it may reach
([Fetching dependencies](../project-package.md#fetching-dependencies)).
GitHub release assets answer with a redirect, which fetch does not follow:
download them with `gh release download` or `curl -L` and pass the directory
with `--from DIR`.

| Case | Before | After |
| --- | --- | --- |
| `pietto fetch --from https://... --ca-file FILE` | usage error: `pietto: error: argument command: invalid choice: 'fetch' (choose from check, emit-sql, explain, migrate, fmt, lsp)`, exit 2 | the GETs described above; without `--ca-file`, `fetch_location`: `Location <LOCATION> is an https location; pass --ca-file.`, exit 2 |
| `pietto fetch --sources --ca-file FILE ...` | the same usage error | each dependency in no `--from` location comes from its declarer's `source` |
| a transport failure of `pietto fetch` | the same usage error | `fetch_transport`: the host is not resolved or connected, TLS fails (`certificate` or `handshake`), another HTTP status (3xx included), a malformed response (with its stage), the time limit, or an unusable CA file; exit 2, and nothing of the run is left |
