-- depends_on: {{ source('shop_public', 'customer') }}
SELECT "s0"."c_custkey" AS "c_custkey", "s0"."c_nationkey" AS "c_nationkey", "s0"."c_mktsegment" AS "c_mktsegment" FROM "public"."customer" AS "s0"
