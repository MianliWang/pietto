//! `pietto fetch` (Phase84): places each absent dependency package of a project at its mount,
//! from a stream whose SHA-256 equals the declaring entry's pin, verified and validated before
//! any byte is written. The shell (`pietto-native`) runs it for `ShellEnd::Fetch`.
#![forbid(unsafe_code)]
