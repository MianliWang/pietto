### The Windows wheel's C++ names no longer depend on the runner image

The release build of the Windows x86-64 wheel now compiles its C++ with
MSVC's `-experimental:deterministic`. Without it the compiler hashed a
value of the runner image into the names it gives anonymous namespaces
and the lambdas inside them, so two builds of one commit on two Windows
images could link DuckDB's C++ in another order and differ, and the
release workflow's check that each platform's two wheels are equal byte
for byte failed for Windows. The flag changes only those internal names,
not the code: `pietto` behaves as before.
