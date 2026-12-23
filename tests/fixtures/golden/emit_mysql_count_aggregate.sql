-- paid_order_stats
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
    COUNT(*) AS `total`
FROM `orders`
WHERE `status` = 'paid';
