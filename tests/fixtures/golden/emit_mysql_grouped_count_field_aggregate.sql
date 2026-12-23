-- order_completeness_by_status
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
    `status` AS `status`,
    COUNT(`amount`) AS `known_amounts`,
    COUNT(`orders`.`score`) AS `known_scores`
FROM `orders` AS `orders`
WHERE `status` = 'paid'
GROUP BY
    `status`;
