### Reuse alternating model requests

With a Python `ProjectSession`, switching from one model request to another
and back can reuse the first analysis and verified plan. This also works
when a CLI session rereads an edited `--request` file. The two analyses
share the existing plan budget. Each compilation checks the current project,
package pins and contract and reports the current request's source locations.
