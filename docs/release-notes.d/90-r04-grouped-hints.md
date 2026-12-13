### Hints for repeated aggregates

When HAVING or ORDER BY repeats a selected aggregate in a simple grouped
query, Pietto suggests its alias if exactly one matches. For example,
after `select revenue = sum(amount)`, the hint suggests writing
`having revenue > 0`. The editor, the CLI and its JSON `suggestion` field
share the hint. Diagnostic codes and source ranges stay the same.
