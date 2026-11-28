### A keyless `count()` window's project refusal is documented

The language reference and the capability page now say that project
PostgreSQL SQL refuses a `count()` window with no partition or order key,
and with no frame, a ROWS frame or a RANGE frame without an offset, with
PIE-B1004 `window_result_anchor_missing`, as it has since `0.1.10`, while
a single file emits it, unframed as `COUNT(*) OVER ()`. With no order key
a RANGE offset is refused first, with PIE-B1003
`offset_range_requires_exactly_one_order_key`, and a GROUPS frame is
PIE-S2104 at `check`. Project MySQL refuses each such window with
PIE-B1003, as every aggregate window outside its eleven paired forms.
Nothing a program checks or emits changes.
