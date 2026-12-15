### Reuse expression analysis and prepare only the requested test inputs

The expression tests now read types and diagnostics from the same analysis.
The row execution tests prepare only the examples under test when checking
the result judge. Full database runs still prepare every case, and the
judge still reports missing cases independently of the supplied results.
