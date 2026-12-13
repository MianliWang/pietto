### Fetching a shared dependency

`pietto fetch` places a shared dependency once and checks every declaration
against the installed bytes. For a directory declared by the root it uses
the root's pin and, after all `--from` locations, only the root's `source`
with `--sources`. A conflicting coordinate or pin fails as `project_path`.

For a dependency declared only by other packages, the first declaration
reached supplies the source hint. Every root dependency leading to that
directory must allow its placement. A violation gives `fetch_destination`
and fetch cleans up its new entries. The
[shared model example](../project-package.md#sharing-the-model-between-two-packages)
shows how to keep the pins aligned.

On Linux a missing parent declared by the root can also follow a nested
dependency using the [creation check](../project-package.md#fetching-dependencies).
Fetch leaves pre-existing package directories untouched.
