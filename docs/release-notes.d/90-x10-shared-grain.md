### Project checks share the inputs to layered JOINs

When a query joins two earlier queries with common inputs, project checking
and editor analysis can now keep each JOIN once. A plain projection no
longer builds a separate list of row-grain factors for every path through
those inputs. Each JOIN still distinguishes its left and right uses,
including their NULL extensions. A consumer that needs individual paths,
such as a grouped aggregate or IR verification, still reads the full
ordered list. Its size can grow exponentially with the number of layers.
