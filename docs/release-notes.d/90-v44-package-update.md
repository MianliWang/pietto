### Update a dependency package

- `pietto package update --project ROOT NAMESPACE/NAME --version V --from
  LOCATION` replaces one dependency by the version that you name. It finds the
  package's stream in a local directory, or at an https location with `--pin`
  and `--ca-file`, and writes the new version and pins into every manifest up to
  the root.
- The old package is removed only after the project checks. If it does not
  check, or the run is interrupted before then, every file is as it was. The
  warnings of the check are printed.
- A package with changes that its pin does not cover, or a directory with files
  that are not the package's, stops the run, and nothing changes. A package
  inside that directory stays, and the report names it when nothing declares it
  any more.
- It also places the packages that the new version declares and the project does not
  have, and those that these declare in their turn, from the same `--from` locations,
  each by the pin in the manifest that declares it. The report has a line
  `placed NAMESPACE/NAME@V at PATH PIN` for each, and the JSON a member `placed`. If a
  stream is missing, nothing is written, and the message names every missing package
  with its pin.
- If the project already holds a different version of a required package, update that dependency first.
- A package outside the directory that holds the root's own dependency still needs an
  entry in the root manifest, as for `pietto fetch`, and the entry stays there. The same
  holds for a package that the project has already, if the old version did not lead to
  it. See [Updating a dependency](../project-package.md#updating-a-dependency).
- The command is alpha and unavailable on Windows.
