### MySQL compares each bound in its own enum order

In a file, `lo <= "z" <= hi` now uses each column's
[enum order](../language.md#enum-order). With `enum First: z, a` for
`lo` and `enum Second: a, z` for `hi`, the row `(z, a)` now fails the
second comparison. It used to pass because both tests used `First`.

In a project, `None <= stage <= "ok"` and `"ok" <= stage <= None` for an
enum field now give false when the other comparison fails and NULL
otherwise. These ranges used to stop with PIE-B1008.
