### Fewer temporary field lists

The shared traversal that finds child nodes during semantic analysis now
reads fields in order without building a temporary field list for each node.
