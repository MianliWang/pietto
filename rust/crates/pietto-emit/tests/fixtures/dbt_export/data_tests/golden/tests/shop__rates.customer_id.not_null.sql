-- depends_on: {{ source('shop_sales', 'rates') }}
SELECT "s"."customer_id" AS "customer_id", "s"."since" AS "since", "s"."rate" AS "rate" FROM "sales"."rates" AS "s" WHERE "s"."customer_id" IS NULL
