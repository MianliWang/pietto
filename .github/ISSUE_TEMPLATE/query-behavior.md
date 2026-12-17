---
name: Unexpected query behavior or a migration blocker
about: Share a small, reproducible example of a wrong result, refusal or documentation mismatch.
---

## What should the report mean?

Describe one row of the intended result. Explain whether unmatched rows,
duplicate keys and NULL values should be kept.

## How can we reproduce it?

- Pietto version or commit, OS, interpreter and installation method
- Single file or project, command, SQL target and engine version
- Minimal Pietto source, or a small input SQL statement for a migration
- Only the required project files, with synthetic table and column names
- A few invented input rows and the result you expected

## What happened?

Give the exit code and any diagnostic codes, unexpected SQL or different rows.
Say whether the difference appeared during checking, generation, execution or
replay. Include a link to the relevant guide if it led you to expect something
else. If a previous version worked, give the version and the same input.

Keep this report public-safe. Remove credentials, hostnames, personal
information and private schema details. Do not attach real data, environment
dumps, production logs or saved query packages.
