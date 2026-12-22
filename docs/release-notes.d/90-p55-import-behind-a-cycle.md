### Report an import cycle in place of a crash

A project with an import cycle could end `check --project` and the other
project commands with a Python traceback
(`ValueError: Imported nominal target must precede its importer`). It
happened when a module of the cycle re-exports a declaration of a module
outside it, and a third module imports that declaration through another
facade.

These commands now report the cycle, `PIE-S2703`, as for every other
import cycle. Projects without a cycle keep their output.
