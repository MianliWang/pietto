### Reject inconsistent project evidence without unwinding

Project SQL generation now uses the same resource-limit reader for all
four targets. A positive limit above the built-in maximum keeps that
maximum, including values larger than a signed 64-bit integer. Such a
limit could previously interrupt PostgreSQL or MySQL compilation.
Invalid stored evidence fails validation. Module attribution also returns
errors for inconsistent origins and dependencies.
