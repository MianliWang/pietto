### Checking which fields a project key determines

When a join has many candidate keys, Pietto reuses the set of fields
each key determines as it follows dependencies. It also skips repeated
lookups for fields that appear in row order. The same keys and
dependencies remain available to later joins and projections.
