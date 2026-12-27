### Pack a package and re-pin edited ones

- `pietto package pack DIR --output FILE` writes the stream of one package
  directory, the file that `pietto fetch --from` reads, and prints its pin.
  The two Python scripts of the [package page](../project-package.md#laying-out-a-package-root-project)
  are gone; the streams and pins are the same.
- `pietto package repin --project ROOT NAMESPACE/NAME ...` writes the new pins
  of the packages that you edited into every manifest that declares them, up to
  the root's own pin in `pietto.toml`, and then checks the project. If the
  project does not check, every file gets its old bytes back.
- A package that has changes and is not named stops the run before it writes
  anything. See [Re-pinning edited packages](../project-package.md#re-pinning-edited-packages).
- `pietto --help` and the usage line of the main parser list `package`. Both
  commands are alpha.
