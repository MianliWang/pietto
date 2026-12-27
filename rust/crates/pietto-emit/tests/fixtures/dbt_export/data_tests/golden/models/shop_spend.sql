-- depends_on: {{ source('shop_sales', 'lines') }}
-- depends_on: {{ source('shop_sales', 'customers') }}
WITH "p0" AS (SELECT "m0"."amount" AS "c4", "m1"."region" AS "c6" FROM "sales"."lines" AS "m0" LEFT JOIN "sales"."customers" AS "m1" ON ("m0"."customer_id" = "m1"."CustomerID")), "p1" AS (SELECT "t0"."c6" AS "c0", CAST(COALESCE(SUM(CAST("t0"."c4" AS pg_catalog.int8)), 0) AS pg_catalog.int8) AS "c1" FROM "p0" AS "t0" GROUP BY "t0"."c6") SELECT "t1"."c0" AS "region", "t1"."c1" AS "spent" FROM "p1" AS "t1"
