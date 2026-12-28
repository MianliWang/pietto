### Smaller native builds

Release builds use one code generation unit for six packages. SQL import,
contract handling and their shared SQL parser also use size optimization.
This changes the native binary and build identity. The package contents,
platforms, dependencies and Python ABI are unchanged by these settings.
