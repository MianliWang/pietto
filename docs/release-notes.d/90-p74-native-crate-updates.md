### Update the Rust crates of the native wheels

The native wheels now build with arrow-rs 60.2.0 instead of 60.1.0, all
thirteen of its crates at once, and with postgres-protocol 0.6.13, sha2
0.11.3 and regex 1.13.2; in the Windows wheel, pietto-winfs moves to
windows-sys 0.101.0 (rustix and errno keep 0.61.2). postgres-protocol 0.6.13 uses base64 0.23, so the wheels no longer
contain base64 0.22.1. `LICENSES/Rust-crates.txt` lists the new versions.
The Rust tests and the review tools in `tools/pietto-review` move to
serde_json 1.0.157, and the review tools also to sha2 0.11.3 and getrandom
0.4.4.

SQL output, diagnostics, result values and Arrow IPC bytes are unchanged.
