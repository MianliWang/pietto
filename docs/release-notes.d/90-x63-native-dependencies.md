### Native dependencies in the wheels

The wheels now use rustls 0.23.49, aws-lc-rs 1.20.0 with aws-lc-sys
0.48.0, and indexmap 2.15.0. These updates require no changes to Pietto
programs.

### Upgrading Arrow and execution extras

The `arrow`, `analytics` and `execute-*` extras now install PyArrow 27.0.0.
Reinstall the extras you use when upgrading Pietto. For example, run
`python -m pip install -U "pietto[execute-duckdb]"` for DuckDB. Keeping
PyArrow 26.0.1 causes the route to refuse execution with `PIE-R2002`
before opening a connection or reading an input.

The Matplotlib installation now locks pyparsing 3.3.4. Wheel builds use
maturin 1.17.0 and development checks use Ruff 0.17.8.
