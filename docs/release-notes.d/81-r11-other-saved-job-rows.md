### Other saved-job rows nested too deeply

The bound of 32 levels that "Emission contracts and saved-job rows nested
too deeply" puts on six kinds of saved-result workspace row now also holds
for every other row that is decoded: no saved-job row is now decoded deeper
than 32 levels. The rows newly bounded are a closing attempt's outcome as a
publication reads it, the failure and the cleanup that its closing
observation recorded, a retention's scope, the files that a decided
collection pinned, and a delivery stream's row layout with the coordinate
scheme that it records, which the reference sink checks with each effect's
row. No Pietto store holds one of them deeper than 32 levels either, so
only a damaged or edited `store.sqlite` does. Such a row nested deeper than
32 levels is now refused before it is decoded, exactly as a row that is not
JSON is: `publish_saved_generation` raises `PIE-R1009` with cause
`JSONDecodeError`; the reference sink's check refuses the effect as
`SINK_EFFECT` when its layout or row nests that deep, as when either is not
JSON, and lets `JSONDecodeError` out when the coordinate scheme in the
layout does, as when that scheme is not JSON; and the other readers of
these rows refuse it as they refuse one that is not JSON. Until now the
interpreter and the caller's stack decided (measured as above, by each
reader over a damaged store): each of these readers read such a row up to
json's limit, just under 10,000 levels on 3.12.13 and 3.13.13 and about
40,000 on 3.14.5, where it also moved between identical runs, and failed on
a deeper one with `RecursionError`, which the sink's check reports as
`SINK_EFFECT` for a layout or row but lets out for the scheme. So a
publication refused a closing failure 10,000 levels deep as
`PUBLICATION_PRIMARY` on 3.14.5 but with cause `RecursionError` on the
other two, and the reference sink's check accepted an effect whose layout
nested 10,000 levels on 3.14.5 but refused it on the other two. After: such
rows are refused from 33 levels on each of the three, and a row at most 32
levels deep reads as before. The reference sink loads the store's reader
only when it checks an effect, so `create_reference_sink` and
`ReferenceSinkDescriptor` still import without the POSIX `fcntl` module,
which Windows CPython lacks, as
[the execution guide](../execution.md#known-limitations) says. No PIE code
or public shape changes.
