### Lower memory use when publishing project SQL

`pietto emit-sql --project --all --output` writes each artifact directly
from the batch it has already built. PostgreSQL and MySQL emission also
avoids duplicating the entire contract when building each JSON document.
The manifest, artifacts and checks before publication stay the same.
