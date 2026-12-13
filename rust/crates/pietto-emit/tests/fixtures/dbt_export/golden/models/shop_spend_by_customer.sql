-- depends_on: {{ source('shop_sales', 'orders') }}
WITH "p0" ("c0", "c1", "c2") AS (SELECT "s0"."customer_id" AS "c0", COUNT(*) AS "c1", CAST(SUM("s0"."amount") AS pg_catalog.numeric(31, 2)) AS "c2" FROM "sales"."orders" AS "s0" GROUP BY "s0"."customer_id") SELECT "t1"."c0" AS "customer_id", "t1"."c1" AS "orders_count", "t1"."c2" AS "spent" FROM "p0" AS "t1"
