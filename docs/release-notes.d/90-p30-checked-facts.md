### Check row keys and joined aggregates before using their evidence

Project analysis and compiled-plan replay now return validation errors for
inconsistent row keys, JOIN bindings and aggregate dependencies. Cyclic
expressions and missing operand records stop the affected check. Repeated
reads keep their order and individual paths, and projections without
aggregates keep JOIN paths deferred.
