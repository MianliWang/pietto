# pietto._native is the compiled extension: the glue reads its names, which the type checker
# cannot see without this stub.
from typing import Any

def __getattr__(name: str) -> Any: ...
