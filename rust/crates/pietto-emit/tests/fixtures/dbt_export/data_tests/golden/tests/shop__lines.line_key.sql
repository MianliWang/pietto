-- depends_on: {{ source('shop_sales', 'lines') }}
SELECT "s"."order_id" AS "order_id", "s"."LineNo" AS "line_no", COUNT(*) AS "rows" FROM "sales"."lines" AS "s" WHERE "s"."order_id" IS NOT NULL AND "s"."LineNo" IS NOT NULL GROUP BY "s"."order_id", "s"."LineNo" HAVING COUNT(*) > 1
