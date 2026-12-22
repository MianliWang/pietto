"""Pietto compiler package."""

import os

# AWS-LC, the extension's TLS library, reads OPENSSL_ia32cap on x86-64 and OPENSSL_armcap on
# ARM64 as it loads: a value, even an empty one, can abort the process, and any value changes
# which of its code runs, which Pietto does not qualify. Both are refused on every platform.
for name in ("OPENSSL_ia32cap", "OPENSSL_armcap"):
    if name in os.environ:
        raise ImportError(
            f"pietto does not load its native extension pietto._native while {name} is"
            " set: AWS-LC, the extension's TLS library, reads OPENSSL_ia32cap on x86-64"
            " and OPENSSL_armcap on ARM64 as a CPU capability override, which can abort"
            f" the process, and pietto refuses both on every platform; unset {name}"
        )
del name, os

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
