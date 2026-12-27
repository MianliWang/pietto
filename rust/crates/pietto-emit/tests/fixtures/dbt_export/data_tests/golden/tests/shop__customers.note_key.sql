-- depends_on: {{ source('shop_sales', 'customers') }}
SELECT "s"."note" COLLATE "C" AS "note", COUNT(*) AS "rows" FROM "sales"."customers" AS "s" WHERE "s"."note" IS NOT NULL GROUP BY "s"."note" COLLATE "C" HAVING COUNT(*) > 1
