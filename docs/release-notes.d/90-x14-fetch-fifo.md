### Build the package fetch tests on macOS

The Unix tests for `pietto fetch` now use `mkfifo` to create named pipes.
This fixes a macOS test build failure and keeps both checks. Fetch refuses
a named pipe as a package stream and skips it when the package is already
present. The command's behavior is unchanged.

A focused macOS workflow builds these tests and runs the two named-pipe
cases when their build inputs change.
