### Compute a numeric row value inside min or max

You can write `min(amount + tax)` and `max(score * weight)` directly in a
grouped or ungrouped projection over one input of known shape. They follow
the numeric argument rules of `sum` and `avg`. The SQL target still checks
the expression's range. JOIN and window argument rules stay the same.
