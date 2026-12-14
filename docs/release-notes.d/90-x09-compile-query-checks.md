### Reuse successful plan checks within one compile_query call

`compile_query` now shares one verification scope across SQL emission,
live template preparation and serialization. Only a successful check of the
same objects can be reused. A changed input or a new call requires a fresh
check. Execution attempts still have their own verification boundaries.
