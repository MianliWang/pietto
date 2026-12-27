-- depends_on: {{ source('shop_public', 'orders') }}
-- depends_on: {{ source('shop_public', 'customer') }}
WITH "p0" AS (SELECT "m0"."o_totalprice" AS "c2", "m1"."c_mktsegment" AS "c7" FROM "public"."orders" AS "m0" LEFT JOIN "public"."customer" AS "m1" ON ("m0"."o_custkey" = "m1"."c_custkey")), "p1" AS (SELECT "t0"."c7" AS "c0", CAST(SUM("t0"."c2") AS pg_catalog.numeric(34, 2)) AS "c1" FROM "p0" AS "t0" GROUP BY "t0"."c7") SELECT "t1"."c0" AS "segment", "t1"."c1" AS "order_total" FROM "p1" AS "t1"
