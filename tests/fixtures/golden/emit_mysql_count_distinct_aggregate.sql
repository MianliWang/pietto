-- unique_order_values
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */
    COUNT(DISTINCT `customer_id`) AS `unique_customers`,
    COUNT(DISTINCT `orders`.`status`) AS `unique_statuses`
FROM `orders` AS `orders`
WHERE `status` = 'paid';
