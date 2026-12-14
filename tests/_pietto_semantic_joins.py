"""Shared fixtures for single-file and project JOIN tests."""

# Ends with a newline; the first relation of a program starts on line 18.
JOIN_PREFIX = """shape Order:
    id: Int
    customer_id: Int | None
    amount: Int
shape Customer:
    id: Int
    name: Text
    region_id: Int | None
    active: Bool | None
shape Region:
    id: Int
    label: Text
source orders: Order = postgres.table("shop.orders")
source customers: Customer = postgres.table("shop.customers")
source regions: Region = postgres.table("shop.regions")
relationship order_customer(order: Order, customer: Customer): order.customer_id == customer.id
relationship customer_region(customer: Customer, region: Region): customer.region_id == region.id
"""


def left_join_warning(binding: str) -> str:
    return (
        f"`{binding}` is None where `left join {binding.split('.')[0]}` finds no "
        "match, so this WHERE test is never True on those rows and drops them, as "
        f"`inner join {binding.split('.')[0]}` would; to keep them, move the test "
        "into the JOIN's `on`, or write "
        f"`inner join {binding.split('.')[0]}` if only matched rows are wanted"
    )
