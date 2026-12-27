-- depends_on: {{ source('shop_sales', 'rates') }}
SELECT "s"."customer_id" AS "customer_id", "s"."since" AS "since", COUNT(*) AS "rows" FROM "sales"."rates" AS "s" WHERE "s"."customer_id" IS NOT NULL AND "s"."since" IS NOT NULL GROUP BY "s"."customer_id", "s"."since" HAVING COUNT(*) > 1
