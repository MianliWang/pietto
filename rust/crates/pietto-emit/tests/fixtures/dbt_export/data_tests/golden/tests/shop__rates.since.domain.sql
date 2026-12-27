-- depends_on: {{ source('shop_sales', 'rates') }}
SELECT "s"."customer_id" AS "customer_id", "s"."since" AS "since", "s"."rate" AS "rate" FROM "sales"."rates" AS "s" WHERE "s"."since" IS NOT NULL AND ("s"."since" < DATE '1000-01-01' OR "s"."since" > DATE '9999-12-31')
