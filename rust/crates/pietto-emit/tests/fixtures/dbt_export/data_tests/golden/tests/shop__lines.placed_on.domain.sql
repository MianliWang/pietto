-- depends_on: {{ source('shop_sales', 'lines') }}
SELECT "s"."order_id" AS "order_id", "s"."LineNo" AS "line_no", "s"."customer_id" AS "customer_id", "s"."placed_on" AS "placed_on", "s"."amount" AS "amount" FROM "sales"."lines" AS "s" WHERE "s"."placed_on" IS NOT NULL AND ("s"."placed_on" < DATE '1000-01-01' OR "s"."placed_on" > DATE '9999-12-31')
