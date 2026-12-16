# Reviewing Pietto with an assistant

Use the [review skill](../../../skills/pietto-review/SKILL.md) as plain
instructions or copy the `skills/pietto-review` directory into a client's
skill directory. It needs a compatible installed Pietto CLI and the files
the user chose to review. It ships no executable helper and requires no
server, database or driver.

Use the [customers example](../../../examples/README.md#which-customers-should-stay)
and a project with an explicit emission contract. A reviewer should be
able to find the dropped customer, explain the warning, distinguish an
invalid selector or missing contract from a language error, and identify
what remains untested. Review against the release and development wheels
independently. The source of truth for a diagnostic is the selected
compiler's response for the selected input.

Read [the evaluation](completion-audit.md) before extending this skill to
a new tool. Any new ability to modify files, execute SQL or change a
deployment requires a separate decision.
