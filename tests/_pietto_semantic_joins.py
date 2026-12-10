"""The shared program prefix of the single-file semantic JOIN tests."""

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
