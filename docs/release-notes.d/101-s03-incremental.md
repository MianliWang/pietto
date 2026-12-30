### Incremental SQL compilation within a module

Named queries and tables in a schema-2 project can share upstream analysis
and keep their verified plans after edits to private projections in the
same module or its imports. For example, changing an integer filter can
leave a sibling query's plan intact even when a chain of private
projections reads the filtered rows. Selecting one of those readers
compiles it with the new filter. Python and CLI sessions report the
current source digests, byte counts and diagnostics.
