### Order the modules of a large project without a cubic scan

Project commands place modules dependencies first. For each module they
placed, they looked through all modules again, which is cubic in the
number of modules. `check --project` on 2,000 modules of one shape each
took 13 seconds and 3,000 took more than 40. `explain`, `emit-sql`,
`emit-change`, `capabilities`, `export-dbt` and `export-cube` paid the
same.

The order is unchanged and is now found with a heap. The same projects
take 0.6 and 0.7 seconds, and 8,000 modules take 4 seconds. Diagnostics
keep their order. Other work in these commands still grows with the square
of the number of modules.
