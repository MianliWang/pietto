//! The keys that the proofs of a file's tables and queries rely on, in the order of their use.

use pietto_semantic::semantic::analyzer::analyze;
use pietto_semantic::semantic::premises::{PremiseRole, rely};
use pietto_syntax::parser_api::parse_source;

const SOURCES: &str = r#"shape Customer:
    id: Int
    code: Text
    region: Text | None
    id_key = unique(id)
    both_key = unique(id, code)
    code_key = unique(code)

shape Order:
    id: Int
    customer_id: Int
    amount: Int | None
    placed: Date
    order_key = unique(id)
    placed_key = unique(customer_id, placed)

shape Price:
    customer_id: Int
    since: Date
    price: Int | None
    loose_key = unique(customer_id, since, price)
    price_key = unique(since, customer_id)

source customers: Customer = postgres.table("customers")

source orders: Order = postgres.table("orders")

source prices: Price = postgres.table("prices")

query q:
"#;

/// The keys that a query of this body relies on, as `source.key roles`, and the codes of its errors.
fn relied(body: &str) -> (Vec<String>, Vec<String>) {
    let parsed = parse_source(&format!("{SOURCES}{body}"), None);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let mut ast = parsed.nodes;
    let result = analyze(&mut ast, parsed.ast.expect("a script"), None);
    let found = (result.model.reliances.values().flatten())
        .map(|item| {
            let (source, key) = item.subject;
            let roles: Vec<&str> = item.roles.iter().map(|role| role.value()).collect();
            let key = &ast.get(key).name;
            format!("{}.{key} {}", ast.get(source).name, roles.join(" "))
        })
        .collect();
    let codes = result.diagnostics.iter().map(|d| d.code.clone()).collect();
    (found, codes)
}

#[test]
fn the_roles_of_a_fact_stand_in_one_order_whichever_came_first() {
    let mut last_first = Vec::new();
    for role in PremiseRole::ALL.into_iter().rev().chain(PremiseRole::ALL) {
        rely(&mut last_first, "a key", role);
    }
    let roles: Vec<_> = last_first.into_iter().map(|fact| fact.roles).collect();
    assert_eq!(roles, [PremiseRole::ALL]);
}

#[test]
fn an_aggregate_over_a_join_relies_on_the_keys_that_keep_its_rows_apart() {
    let joined = "    from orders\n    left join customers on orders.customer_id == customers.id\n";
    for (body, keys) in [
        // The first key in the shape that the condition covers.
        (
            "    select n = avg(orders.amount)\n",
            &["customers.id_key fan_out"][..],
        ),
        // A value for each distinct input row or value needs no key.
        ("    select n = max(orders.amount)\n", &[]),
        ("    select n = count_distinct(orders.amount)\n", &[]),
        ("    select n = count()\n", &[]),
        // Two aggregates of one proof are one reliance.
        (
            "    select n = avg(orders.amount), m = sum(orders.id)\n",
            &["customers.id_key fan_out"],
        ),
    ] {
        let expected = keys.iter().map(|key| (*key).to_owned()).collect();
        assert_eq!(
            relied(&format!("{joined}{body}")),
            (expected, vec![]),
            "{body}"
        );
    }

    // Neither key of `customers` is covered, but the one row for each order is a group.
    let grouped = "    from customers\n    inner join orders on orders.customer_id == customers.id\n    \
                   group by orders.id\n    select id = orders.id, n = avg(customers.id)\n";
    let expected = vec!["orders.order_key fan_out".to_owned()];
    assert_eq!(relied(grouped), (expected, vec![]));

    // A group holds one part of a key and `on` the other.
    let parted = grouped.replace(
        "orders.id\n    select id = orders.id",
        "orders.placed\n    select d = orders.placed",
    );
    let expected = vec!["orders.placed_key fan_out".to_owned()];
    assert_eq!(relied(&parted), (expected, vec![]));

    // The rows that a RIGHT JOIN keeps stay apart by the key of its other side.
    let kept = "    from customers\n    right join orders on orders.customer_id == customers.id\n    \
                select n = avg(orders.amount)\n";
    let expected = vec!["customers.id_key fan_out".to_owned()];
    assert_eq!(relied(kept), (expected, vec![]));

    // An aggregate whose proof fails relies on nothing.
    let refused = grouped.replace(
        "orders.id\n    select id = orders.id",
        "orders.amount\n    select d = orders.amount",
    );
    assert_eq!(relied(&refused), (vec![], vec!["PIE-S2381".to_owned()]));
}

#[test]
fn an_ordered_value_and_an_asof_join_rely_on_the_first_key_that_they_cover() {
    let first = |order: &str| {
        relied(&format!(
            "    from orders\n    group by customer_id\n    select customer_id, n = first(amount, order by {order})\n"
        ))
    };
    for (order, key) in [
        ("placed", "orders.placed_key ordered_value"),
        ("id", "orders.order_key ordered_value"),
        ("placed, id", "orders.order_key ordered_value"),
    ] {
        assert_eq!(first(order), (vec![key.to_owned()], vec![]), "{order}");
    }
    assert_eq!(first("amount"), (vec![], vec!["PIE-S2104".to_owned()]));

    // `loose_key` has a field that the JOIN does not compare.
    let asof = "    from orders\n    asof left join prices on orders.customer_id == prices.customer_id and orders.placed >= prices.since\n    select id = orders.id, price = prices.price\n";
    assert_eq!(
        relied(asof),
        (vec!["prices.price_key asof".to_owned()], vec![])
    );
}
