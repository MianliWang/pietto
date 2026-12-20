### Order and find the modules of a large project in less time

Project commands place modules dependencies first. For each module they
placed, they looked through all modules again, which is cubic in the
number of modules, and they searched all modules and all imports again for
each import and export. `check --project` on 2,000 modules of one shape
each took 13 seconds and 3,000 took more than 40. `explain`, `emit-sql`,
`emit-change`, `capabilities`, `export-dbt` and `export-cube` paid the
same.

The order is unchanged and is now found with a heap, and modules,
declarations and imports are found by name. The same projects take about a
second, and 1,000 modules that import shapes, sources, tables and functions
from each other take 3 seconds in place of more than 10. Diagnostics keep
their order.
