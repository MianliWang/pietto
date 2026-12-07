### `mysql_rows` trusts only the caller's CA file

This is a fail-open repair: as the
[compatibility policy](../spec/compatibility-policy-v1.md#correctness-and-fail-open-repairs)
asks, the release notes list it at the top (PL.100 (iii), PL.147).

`MySQLAccess.ca_file` is the one trust anchor that `mysql_rows` promises.
On a pure install the pinned `mysql-connector-python` also trusted the
system's default CAs (OpenSSL's default store, which `SSL_CERT_FILE` and
`SSL_CERT_DIR` can name), so it sent the handshake response, with the
account's credentials, to a server whose certificate chained only to one of
them. The connection's TLS context now trusts only `ca_file`, as a native
install already did. The TLS versions, the certificate and host name
checks and the refusal of a `ca_file` that cannot be read are unchanged.

| Code | Case | Before | After |
| --- | --- | --- | --- |
| PIE-R2004 | `mysql_rows` against a server whose certificate chains to a system CA and not to `ca_file` | connects | PIE-R2004 `CONNECTION_FAILED` in the TLS handshake |
