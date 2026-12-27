-- depends_on: {{ source('shop_sales', 'customers') }}
SELECT "s"."CustomerID" AS "id", COUNT(*) AS "rows" FROM "sales"."customers" AS "s" WHERE "s"."CustomerID" IS NOT NULL GROUP BY "s"."CustomerID" HAVING COUNT(*) > 1
