-- depends_on: {{ source('shop_sales', 'customers') }}
SELECT "s0"."region" AS "region" FROM "sales"."customers" AS "s0"
