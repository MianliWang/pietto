# Check and compile review

The [skill](../../../skills/pietto-review/SKILL.md) passed structural
validation. A separate reviewer used the CLI with a customer query and
the PostgreSQL project. The reviewer identified the right-side WHERE
filter, explained the missing customer, and reported the project SQL
and the limits of the evidence. No database was needed.

The Linux x86-64 release wheel for 0.2.6 and the development wheel for
`07d02bbd8` were installed separately. The same twelve CLI invocations
gave identical exits and JSON bytes. They included the four commands in
the skill, omission of the contract option, a missing contract file,
and checking and emitting the three customer filters. The two contract
errors returned exit 2 and `INPUT_REJECTED`. Filtering after the left
join produced warning `PIE-S2383` at line 17, columns 11–28. Both
alternatives compiled without the warning. Running the same commands
against the existing development installation supplied a control for
the installation step. These checks cover this client workflow only.

In another test, both wheels accepted a second copy of the module in
the project. The contract named only the first module. Selecting the copy
returned `BLOCKED` with `PIE-B1001` and exit 1 on both wheels.

## Handoff

In a separate example, change the order declaration to `amount: Int | None`.
The development wheel checked and compiled this variant with the filter
in ON. Suppose the first customer has two orders of 10 and 20, the second
has none and the third has one order of unknown amount. A positive-amount
filter in ON preserves all three customers. The two without positive
orders each have a count of zero and a NULL sum. A post-join WHERE keeps
only the first customer.
This follows from the query's semantics. It is not an execution receipt.
Preserve the distinction when evaluating the separate MCP direction.
An assistant's explanation grants no permission to change the query.
