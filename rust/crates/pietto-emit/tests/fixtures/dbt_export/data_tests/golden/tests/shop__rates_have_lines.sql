-- depends_on: {{ source('shop_sales', 'rates') }}
SELECT "s"."customer_id" AS "customer_id", "s"."since" AS "since", "s"."rate" AS "rate" FROM "sales"."rates" AS "s" WHERE NOT EXISTS (SELECT 1 FROM "sales"."lines" AS "q" WHERE "q"."customer_id" = "s"."customer_id" AND "q"."placed_on" = "s"."since")
