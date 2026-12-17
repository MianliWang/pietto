### Validate both arguments to `string_agg` after a JOIN

Project checks now retain the delimiter and each internal ordering key when
a scalar expression wraps `string_agg`. Queries such as
`lower(string_agg(orders.status, c.name, order by orders.id))` no longer
interrupt analysis. A non-Text value or delimiter, including a bare `None`,
gets PIE-S2104. Unknown fields in the delimiter and keys keep their own
locations. The value alone still determines which JOIN inputs contribute
to the aggregate's fan-out check.
