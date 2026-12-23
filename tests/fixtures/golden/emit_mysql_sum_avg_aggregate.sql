-- paid_order_stats
SELECT
    COUNT(*) AS `total`,
    SUM(`amount`) AS `revenue`,
    SUM(`score`) * 1e0 AS `score_total`,
    AVG(CAST(`amount` AS DOUBLE)) AS `average_amount`,
    AVG(`score`) * 1e0 AS `average_score`
FROM `orders`
WHERE `status` = 'paid';
