### Less work during semantic analysis

When checking expressions, Pietto collects a node's children in one pass
over its fields. It still visits repeated arguments in order and keeps a
function name separate from any parameter or `any` binding of the same name.
