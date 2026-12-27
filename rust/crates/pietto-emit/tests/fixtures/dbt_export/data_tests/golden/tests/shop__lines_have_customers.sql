-- depends_on: {{ source('shop_sales', 'lines') }}
SELECT "s"."order_id" AS "order_id", "s"."LineNo" AS "line_no", "s"."customer_id" AS "customer_id", "s"."placed_on" AS "placed_on", "s"."amount" AS "amount" FROM "sales"."lines" AS "s" WHERE NOT EXISTS (SELECT 1 FROM "sales"."customers" AS "q" WHERE "q"."CustomerID" = "s"."customer_id")
