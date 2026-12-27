-- depends_on: {{ source('shop_public', 'nation') }}
SELECT "s0"."n_nationkey" AS "n_nationkey", "s0"."n_name" AS "n_name", upper("s0"."n_name") AS "country" FROM "public"."nation" AS "s0"
