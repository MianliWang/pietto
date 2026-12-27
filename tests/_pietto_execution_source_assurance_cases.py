"""Named S06 source inputs; independent result expectations live in the checker."""

import json

import _pietto_sql_emission as emission
from _pietto_execution_rows_cases import CASES as ORIGINAL_CASES

CASES = (
    ORIGINAL_CASES
    + (
        ("R2_mixed", "joint"),
        ("R2_repeated", "tied_limit"),
    )
    + tuple(
        ("R2_seven", f"{precision}_{state}")
        for precision in (39, 65)
        for state in ("values", "empty", "null")
    )
)

R2_BOUND_RELATION = "phase66 r2 bound"
R2_BOUND_MAX = 2147483645
R2_BOUND_IDS = (1, R2_BOUND_MAX, R2_BOUND_MAX)

MIXED = """query result:
    from rows
    select:
        record_id = id
        rn = row_number() window(order by flag, id)
        previous = lag(id, 1, 9007199254740995) window(order by flag, id)
        peer_rank = rank() window(order by flag)
        fraction = percent_rank() window(order by flag)
        cumulative = cume_dist() window(order by flag)
        bucket = ntile(3) window(order by flag, id)
        rows_first = first_value(id) window(
            order by flag, id rows between 1 preceding and current row
        )
        peer_last = last_value(id) window(order by flag, id)
    qualify lead(id) window(order by flag, id) is not None or rn == 4
    order by:
        rn
    limit 4
"""

REPEATED = """table ranked:
    from rows
    select:
        record_id = id
        rn = row_number() window(order by flag, id)
        previous = lag(id, 1, 9007199254740995) window(order by flag, id)
    order by:
        flag
        id
    limit 2
query result:
    union all ranked, ranked
"""


BOUND = """query result:
    from rows
    where id > 0
    select:
        record_id = id
        shifted = id + 1
    order by:
        id
    limit 4
"""


def r2_bound_setup(target):
    if target == "postgres":
        relation = '"public"."' + R2_BOUND_RELATION + '"'
        columns = (
            '"order.id" INTEGER NOT NULL, "flag value" BOOLEAN, '
            '"text `""é" TEXT COLLATE "C" NOT NULL, '
            '"amount value" NUMERIC(9,2) NOT NULL, '
            '"ratio value" DOUBLE PRECISION NOT NULL'
        )
    elif target == "mysql":
        relation = "`phase66`.`" + R2_BOUND_RELATION + "`"
        columns = (
            "`order.id` INT NOT NULL, `flag value` TINYINT, "
            '`text ``"é` VARCHAR(64) CHARACTER SET utf8mb4 '
            "COLLATE utf8mb4_0900_bin NOT NULL, "
            "`amount value` DECIMAL(9,2) NOT NULL, `ratio value` DOUBLE NOT NULL"
        )
    else:
        raise ValueError("R2_BOUND_TARGET")
    rows = ",".join(f"({identifier},NULL,'r2',0.00,0.0)" for identifier in R2_BOUND_IDS)
    return (
        (f"CREATE TABLE {relation} ({columns})", ()),
        (
            "INSERT INTO "
            + relation
            + ' ("order.id","flag value","text `""é","amount value","ratio value") '
            + "VALUES "
            + rows,
            (),
        )
        if target == "postgres"
        else (
            "INSERT INTO "
            + relation
            + ' (`order.id`,`flag value`,`text ``"é`,`amount value`,`ratio value`) '
            + "VALUES "
            + rows,
            (),
        ),
    )


def fixture(target, case, variant):
    if case not in ("R2_mixed", "R2_repeated", "R2_bound"):
        return emission.fixture(target, case, variant)
    base = emission.fixture(target)
    header = base["source"].split("table result:", 1)[0]
    contract = json.loads(base["contract"])
    contract["environment"].append(
        {
            "key": "identifier_case",
            "scope": "statement",
            "value": "quoted_exact"
            if target == "postgres"
            else "lower_case_table_names=0",
        }
    )
    if case == "R2_bound":
        source = contract["sources"][0]
        source["relation"]["name"] = R2_BOUND_RELATION
        source["fields"][0]["representation"] = {
            "storage": {"kind": "pg_int4" if target == "postgres" else "my_int"},
            "nullable": False,
            "domain": {
                "kind": "int_range",
                "min": "1",
                "max": str(R2_BOUND_MAX),
            },
        }
        contract["environment"].append(
            dict(
                key="parameter_protocol",
                scope="statement",
                value="postgres_extended" if target == "postgres" else "mysql_prepared",
            )
        )
    return {
        "source": header
        + (MIXED if case == "R2_mixed" else BOUND if case == "R2_bound" else REPEATED),
        "contract": emission.encoded(contract).decode(),
        "policy": "bind_safe_literals" if case == "R2_bound" else "preserve_literals",
    }
