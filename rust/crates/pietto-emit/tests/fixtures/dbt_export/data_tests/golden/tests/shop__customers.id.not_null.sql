-- depends_on: {{ source('shop_sales', 'customers') }}
SELECT "s"."CustomerID" AS "id", "s"."region" AS "region", "s"."note" AS "note" FROM "sales"."customers" AS "s" WHERE "s"."CustomerID" IS NULL
