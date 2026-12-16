### Review legacy SQL and dbt reports offline

The standalone Linux tool `pietto-import` inventories SQL and dbt projects.
For a small PostgreSQL SELECT with an explicit source contract it can
create a separate Pietto candidate, check it and generate SQL. The original
report stays in place. Database comparison and cutover remain manual.
