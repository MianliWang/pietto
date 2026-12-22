### TLS through AWS-LC with a post-quantum key exchange

The TLS clients of `postgres_rows`, `mysql_rows` and `pietto fetch` now run
rustls on AWS-LC (`aws-lc-rs` 1.19.0 with `aws-lc-sys` 0.47.0) instead of
*ring* 0.17.14. They offer the hybrid post-quantum key exchange
X25519MLKEM768 first, with X25519, P-256 and P-384 after it, which protects
a recorded connection against decryption by a future quantum computer when
the server selects it. A PostgreSQL 18 server selects it only when its
OpenSSL is 3.5 or later and its `ssl_groups` lists it, for example
`ssl_groups = 'X25519MLKEM768:X25519:prime256v1'`; the default,
`'X25519:prime256v1'`, keeps X25519. No MySQL server has been measured with
it.

Certificate signatures with ECDSA P-521, ECDSA with SHA-512 or ML-DSA, and
handshake signatures with ECDSA P-521 or ML-DSA, now verify where these
clients refused them. The channel binding of `postgres_rows` still needs a
server certificate signed with RSA or ECDSA, so one signed with ML-DSA fails
with `PIE-R2004`, as one signed with Ed25519 or Ed448 does. TLS 1.3 and 1.2,
the cipher suites, the trusted roots, certificate and host-name verification,
`sslmode="require"` without a CA, channel binding and the error messages are
unchanged. `postgres_adbc` keeps the TLS of the installed driver's libpq.

The new key share makes the first message of each handshake about 1.2 KB
larger, so over a network it usually takes two TCP segments: a firewall or
proxy that cannot read a ClientHello split that way now fails the
connection.

New refusal: importing `pietto`, and so every `pietto` command, fails with
`ImportError` before the extension loads while `OPENSSL_ia32cap` or
`OPENSSL_armcap` is set, even to an empty value, on every platform; unset
both. AWS-LC reads `OPENSSL_ia32cap` on x86-64 and `OPENSSL_armcap` on ARM64
when the extension loads, as an override of the CPU capabilities it detects,
and stops the process with `abort()` for a capability that the CPU lacks or
for an empty value; any other value changes which of its code runs
([Effects](../execution.md#effects)). Until this release Pietto imported
with them set.

The native wheels compile AWS-LC from the locked `aws-lc-sys` crate and no
longer contain *ring*; `LICENSES/Rust-crates.txt` lists the new crates.
