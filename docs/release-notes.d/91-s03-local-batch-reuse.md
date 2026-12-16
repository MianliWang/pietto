### Inspect repeated SQL batches locally

The optional Linux developer tool `pietto-cache` rechecks an explicit-module
project on each request and can reuse the last successful batch JSON in
a session or private local directory. The CLI and Python APIs keep their
fresh-call behavior. The tool is built separately from the wheel.
