### Release shared inputs when a project check ends

Project checks and editor analyses now release intermediate inputs when
the last JOIN using them goes away. This prevents repeated checks of
queries with shared inputs from retaining earlier JOINs and their proofs.
The compiler still checks that each consumer uses the original input and
its exact properties.
