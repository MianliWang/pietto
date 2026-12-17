### Read names directly from typed nodes

The semantic checker now reads names and join filters directly from their
syntax tree variants when checking `any(...)` and generators. This removes
repeated type checks and unchecked conversions without changing the order
or visibility of names.
