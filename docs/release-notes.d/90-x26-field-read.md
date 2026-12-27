### Checking source fields during SQL emission

`emit-sql --project` reuses the decoded representation of a source field
when checking its storage, enum labels and premises. It still reports
premise conflicts when the same field also fails a representation check.
