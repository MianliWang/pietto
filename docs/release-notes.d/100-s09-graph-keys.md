### Text and composite vertices, paths and distances

[Graph walks](../language.md#recursive-relation-lets) accept one to four
components, each consistently `Int` or `Text`. A tuple exposes
`vertex_1`, `vertex_2` and so on. Text equality is exact. A NULL in any
component prevents an edge match. Table walks require access to every
seed and edge field in the walk, even at limit 0 or when selecting only
`depth`.

Use `all limit N as paths` through depth 8 to retain each visit's
sequence of vertices, with NULLs after the last step. Use `all limit N
as distances` to return the minimum depth per reached vertex within the
bound. For shortest distances across a complete literal graph use
`distinct as distances`. The latter form refuses table inputs. Offline
warehouse dialects accept only integer literal graphs.

In PostgreSQL projects, `union all` now preserves a text column's
collation beside `None`. This lets `lower` and `upper` use that collation
even when a path has missing steps.
