"""Independent literal results and fresh-root reconsumption of native records.

Extraction workers do not import this owner or receive its complete oracles.
Rebuilding legitimate test inputs here is not a source-free product loader.
"""

from datetime import datetime
from decimal import Decimal
from uuid import UUID
import struct


def value(item):
    kind = item["kind"]
    if kind == "null":
        return None
    if kind == "int":
        return int(item["value"])
    if kind == "bool":
        return item["value"]
    if kind == "float":
        return struct.unpack(">d", bytes.fromhex(item["bits"]))[0]
    if kind == "decimal":
        coefficient = item["coefficient"]
        return Decimal(
            (
                int(coefficient.startswith("-")),
                tuple(int(c) for c in coefficient.lstrip("-")),
                -item["scale"],
            )
        )
    if kind == "text":
        return item["value"]
    if kind == "bytes":
        return bytes.fromhex(item["value"])
    if kind == "uuid":
        return UUID(item["value"])
    if kind == "datetime":
        return datetime.fromisoformat(item["value"])
    raise ValueError("unknown native scalar record")
