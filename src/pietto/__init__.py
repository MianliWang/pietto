"""Pietto compiler package."""

# The compiler, the CLI, execution and interop are the native extension pietto._native; the
# Python modules here are its glue. An install or a checkout without the extension fails here,
# at import: there is no Python implementation to fall back to (R-L5-2).

try:
    from pietto import _native as _native
except ImportError as error:
    raise ImportError(
        "pietto needs its native extension pietto._native, which is missing or"
        " cannot be loaded; install a pietto wheel, or build the extension in a"
        " checkout with maturin"
    ) from error
