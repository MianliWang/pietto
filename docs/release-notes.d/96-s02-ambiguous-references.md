### Hold migration plans with ambiguous column references

Regenerate offline `review-plan` observations for queries using unqualified
SQLite `TRUE` or `FALSE`, MySQL `UTC_DATE`, `UTC_TIME`, `UTC_TIMESTAMP`
or double quotes, or ambiguous whitespace on any target.
These forms can hide a column read or be mistaken for one. The tool now
reports `unresolved_query` and keeps the plan on hold.
