### Sort grouped reports by an aggregate and review ties

`pietto import convert` and `pietto import dbt` can sort ordinary groups by an aggregate
outside the displayed columns, such as `ORDER BY sum(amount) DESC`, when the query has no
`DISTINCT`. For a grouped report where ties can change the rows kept by `LIMIT`,
`PIE-S2389` can suggest SQL column positions to review. The author still chooses how to
break ties. See [the worked examples](../import.md#choose-which-rows-survive-a-tie).

The text summary also flags the `quotient_places` premise in `review.json` when
rounding can affect an average or division. [Compare exact results](../import.md#compare-the-numbers)
before deciding whether any difference in precision is acceptable.
