### Package manifests are checked in linear time

Every command that loads a package, `check --project` and `pietto fetch`
among them, now checks the `[[assets]]`, `[[dependencies]]`,
`[[capability_requirements.entries]]` and `[[extension_signature_selectors]]`
entries of a package manifest, and the capability profile, fact, target and
overlay entries of a project's `pietto.toml`, in time that grows with their
number, where `0.2.5` took time that grew with its square: a manifest near
its 1 MiB limit, with about 18,000 assets, took seconds each time it was
read. The diagnostics do not change.
