### `pietto fetch` places a package around another one

On Linux, `pietto fetch` now places a package around another one that came first, whichever
packages declare the two. The outer one may have modules in a folder on the way to the
inner one. Before, only a package that the root declares could come second, and any other
was refused with `Package manifest file does not exist or is not accessible.`
