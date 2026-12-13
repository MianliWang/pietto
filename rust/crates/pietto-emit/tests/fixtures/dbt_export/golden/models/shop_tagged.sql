-- depends_on: {{ source('shop_sales', 'orders') }}
SELECT "s0"."id" AS "id", CAST(E'\173\173\040\156\157\164\040\152\151\156\152\141\040\175\175' AS pg_catalog.text) COLLATE "C" AS "tag" FROM "sales"."orders" AS "s0"
