-- depends_on: {{ source('shop_sales', 'lines') }}
WITH "p0" AS (SELECT "s0"."order_id" AS "c0", (ARRAY_AGG("s0"."amount" ORDER BY "s0"."LineNo" ASC))[1] AS "c1" FROM "sales"."lines" AS "s0" GROUP BY "s0"."order_id") SELECT "t1"."c0" AS "order_id", "t1"."c1" AS "amount" FROM "p0" AS "t1"
