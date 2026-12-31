"""PostgreSQL tables with row security for `_pietto_execution_rows_public`, which reads each as
`pietto_query`: whom the server binds, which policies hold for him, and what Pietto refuses.

Every table holds the ids 1 to 4. `who` names the reader for the odd ones, and no query reads it."""

from __future__ import annotations

from collections.abc import Iterator
from contextlib import contextmanager
import json
import threading

READER = "pietto_query"
TABLES = (
    "secured",
    "secured_forced",
    "secured_called",
    "secured_closed",
    "secured_loop",
    "secured_twice",
    "secured_checked",
    "secured_chosen",
    "secured_below",
    "secured_listed",
    "secured_named",
    "secured_far",
    "secured_changed",
)
VIEWS = ("owner", "past", "super")
SETUP = f"""
CREATE ROLE secured_owner; CREATE ROLE secured_past BYPASSRLS; CREATE ROLE secured_super SUPERUSER;
CREATE ROLE secured_other;
GRANT USAGE, CREATE ON SCHEMA public TO secured_owner, secured_past;
CREATE FUNCTION public.secured_call(bigint) RETURNS boolean LANGUAGE sql STABLE AS 'SELECT true';
CREATE TABLE public.secured_rows (id BIGINT PRIMARY KEY, who TEXT NOT NULL);
INSERT INTO public.secured_rows VALUES (1, '{READER}'), (2, 'other'), (3, '{
    READER
}'), (4, 'other');
CREATE VIEW public.secured_first AS SELECT id FROM public.secured_rows ORDER BY id LIMIT 2;
CREATE SCHEMA secured_away; GRANT USAGE ON SCHEMA secured_away TO PUBLIC;
CREATE TABLE secured_away.members AS TABLE public.secured_rows;
{
    "".join(
        f"CREATE TABLE public.{table} (id BIGINT PRIMARY KEY, who TEXT NOT NULL, doc JSONB, kind TEXT"
        " GENERATED ALWAYS AS (json_value(doc, '$.kind')) VIRTUAL);"
        f" INSERT INTO public.{table} TABLE public.secured_rows;"
        f" ALTER TABLE public.{table} ENABLE ROW LEVEL SECURITY, OWNER TO secured_owner;"
        for table in TABLES
    )
}
CREATE TABLE public.secured_whole (id BIGINT PRIMARY KEY, who TEXT NOT NULL) PARTITION BY RANGE (id);
CREATE TABLE public.secured_part PARTITION OF public.secured_whole FOR VALUES FROM (0) TO (9);
INSERT INTO public.secured_whole TABLE public.secured_rows;
ALTER TABLE public.secured_part ENABLE ROW LEVEL SECURITY;
CREATE TABLE public.secured_sliced (id BIGINT PRIMARY KEY, who TEXT NOT NULL) PARTITION BY RANGE (id);
CREATE TABLE public.secured_slice PARTITION OF public.secured_sliced FOR VALUES FROM (0) TO (9);
INSERT INTO public.secured_sliced TABLE public.secured_rows;
ALTER TABLE public.secured_sliced ENABLE ROW LEVEL SECURITY;
{
    "".join(
        f"CREATE VIEW public.secured_by_{role} AS SELECT id FROM public.secured;"
        f" ALTER VIEW public.secured_by_{role} OWNER TO secured_{role};"
        for role in VIEWS
    )
}
CREATE VIEW public.secured_by_caller WITH (security_invoker = true) AS SELECT id FROM public.secured;
CREATE VIEW public.secured_by_force AS SELECT id FROM public.secured_forced;
CREATE VIEW public.secured_all AS SELECT id FROM public.secured_twice;
CREATE VIEW public.secured_both WITH (security_invoker = true) AS
SELECT a.id FROM public.secured_all a JOIN public.secured_twice t ON t.id = a.id;
CREATE VIEW public.secured_over AS SELECT id FROM public.secured_checked;
ALTER VIEW public.secured_by_force OWNER TO secured_owner;
ALTER VIEW public.secured_all OWNER TO secured_owner;
ALTER VIEW public.secured_over OWNER TO secured_owner;
ALTER TABLE public.secured_forced FORCE ROW LEVEL SECURITY;
ALTER TABLE public.secured_twice FORCE ROW LEVEL SECURITY;
ALTER TABLE public.secured_checked FORCE ROW LEVEL SECURITY;
GRANT SELECT ON ALL TABLES IN SCHEMA public, secured_away TO secured_past;
{
    "".join(
        f"CREATE POLICY {name} ON public.{table} {rule};"
        for name, table, rule in (
            ("own", "secured", f"FOR SELECT TO {READER} USING (who = current_user)"),
            (
                "others",
                "secured",
                "TO secured_other USING (public.secured_call(id))",
            ),
            (
                "changes",
                "secured",
                f"FOR UPDATE TO {READER} USING (public.secured_call(id))",
            ),
            (
                "adds",
                "secured",
                f"FOR INSERT TO {READER} WITH CHECK (public.secured_call(id))",
            ),
            ("low", "secured_forced", "TO secured_owner USING (id < 3)"),
            ("called", "secured_called", "USING (public.secured_call(id))"),
            ("others", "secured_closed", "TO secured_other USING (true)"),
            (
                "again",
                "secured_loop",
                "USING (id IN (SELECT id FROM public.secured_loop))",
            ),
            (
                "again",
                "secured_twice",
                f"TO {READER} USING (id IN (SELECT id FROM public.secured_all))",
            ),
            (
                "asks",
                "secured_twice",
                "TO secured_owner USING (EXISTS (SELECT 1 FROM public.secured_rows))",
            ),
            (
                "again",
                "secured_checked",
                f"TO {READER} USING (id IN (SELECT id FROM public.secured_over))",
            ),
            (
                "asks",
                "secured_checked",
                "TO secured_owner USING (id < 9)"
                " WITH CHECK (EXISTS (SELECT 1 FROM public.secured_rows))",
            ),
            (
                "few",
                "secured_chosen",
                "USING (id IN (SELECT id FROM public.secured_rows ORDER BY id LIMIT 2))",
            ),
            (
                "slice",
                "secured_sliced",
                "USING (EXISTS (SELECT 1 FROM public.secured_first f WHERE f.id = public.secured_sliced.id))",
            ),
            (
                "first",
                "secured_below",
                "USING (id IN (SELECT id FROM public.secured_first))",
            ),
            (
                "listed",
                "secured_listed",
                "USING (id = ANY (ARRAY(SELECT id FROM public.secured_rows WHERE who = current_user))"
                " AND EXISTS (SELECT 1 FROM public.secured_rows LIMIT 1))",
            ),
            ("kind", "secured_named", "USING (kind IS NULL)"),
            ("changed", "secured_changed", "USING (id < 3)"),
            (
                "away",
                "secured_far",
                "USING (id IN (SELECT id FROM secured_away.members))",
            ),
            (
                "top",
                "secured_part",
                "USING (id < (SELECT max(id) FROM public.secured_whole))",
            ),
        )
    )
}
{
    "".join(
        f"GRANT SELECT ON public.{relation} TO {READER};"
        for relation in (
            "secured_rows",
            "secured_first",
            "secured_whole",
            "secured_part",
            "secured_sliced",
            "secured_all",
            "secured_both",
            "secured_over",
            *TABLES[:-1],
            *("secured_by_" + of for of in (*VIEWS, "caller", "force")),
        )
    )
}
GRANT SELECT ON secured_away.members TO {READER};
GRANT SELECT (id, who) ON public.secured_changed TO {READER};
"""


@contextmanager
def changing(resource) -> Iterator[None]:
    """Another session changes the policy of `secured_changed` whenever an attempt opens over it,
    and commits once the attempt waits for the table, so after its snapshot."""
    import psycopg

    def connect() -> psycopg.Connection:
        return psycopg.connect(
            host=resource.host,
            port=resource.port,
            dbname="phase66",
            user="pietto_manager",
            password=resource._passwords[0],
            sslmode="disable",
            autocommit=True,
        )

    ended = threading.Event()
    waits = (
        "SELECT EXISTS (SELECT 1 FROM pg_locks WHERE NOT granted"
        " AND relation = 'public.secured_changed'::regclass)"
    )

    def change() -> None:
        with connect() as writer, connect() as watcher:
            while not ended.is_set():
                writer.execute("BEGIN")
                writer.execute(
                    "ALTER POLICY changed ON public.secured_changed USING (id < 3)"
                )
                while not (ended.wait(0.05) or watcher.execute(waits).fetchall()[0][0]):
                    pass
                writer.execute("COMMIT")

    session = threading.Thread(target=change)
    session.start()
    try:
        yield
    finally:
        ended.set()
        session.join()


def _saw(table: str, of: str = READER, active: bool = True) -> list[list]:
    return [["public." + table, READER, of, active]]


# (the relation, the role that the contract names, the ids with the relations of
# `Outcome.row_security`, or the word of the refusal and what its text says)
CASES: dict[str, tuple[str, str | None, tuple]] = {
    # Only the policies for SELECT that name the reader count.
    "reader": ("secured", READER, ([1, 3], _saw("secured"))),
    "owner": (
        "secured_by_owner",
        READER,
        ([1, 2, 3, 4], _saw("secured", "secured_owner", False)),
    ),
    "past": (
        "secured_by_past",
        READER,
        ([1, 2, 3, 4], _saw("secured", "secured_past", False)),
    ),
    "super": (
        "secured_by_super",
        READER,
        ([1, 2, 3, 4], _saw("secured", "secured_super", False)),
    ),
    "caller": ("secured_by_caller", READER, ([1, 3], _saw("secured"))),
    "forced": (
        "secured_by_force",
        READER,
        ([1, 2], _saw("secured_forced", "secured_owner")),
    ),
    # A parent that the role does not see is no parent.
    "hidden_parent": ("secured_rows", READER, ([1, 3], _saw("secured"))),
    # The policy of a partition does not hold for the table that it reads.
    "partition": ("secured_part", READER, ([1, 2, 3], _saw("secured_part"))),
    # No reader sees the order of the array, or which row EXISTS finds.
    "listed": ("secured_listed", READER, ([1, 3], _saw("secured_listed"))),
    "unnamed": (
        "secured",
        None,
        ("source_row_security_not_admitted", "public.secured has row security"),
    ),
    # The contract names a role for the first of two sources over the table alone.
    "unnamed_beside": (
        "secured",
        READER,
        ("source_row_security_not_admitted", "public.secured has row security"),
    ),
    "wrong_role": (
        "secured",
        "secured_other",
        ("source_row_security_role_mismatch", "the connection's role is pietto_query"),
    ),
    "closed": (
        "secured_closed",
        READER,
        ("source_row_security_policy_missing", "write a policy for pietto_query"),
    ),
    "called": (
        "secured_called",
        READER,
        ("policy_call_not_admitted", "policy called of public.secured_called calls"),
    ),
    # A policy that chooses rows chooses once in one read, and not in two.
    "chosen": ("secured_chosen", READER, ([1, 2], _saw("secured_chosen"))),
    "chosen_below": ("secured_below", READER, ([1, 2], _saw("secured_below"))),
    "chosen_twice": (
        "secured_chosen",
        READER,
        (
            "view_read_twice_not_admitted",
            "reads public.secured_chosen twice, and the LIMIT of policy few of public.secured_chosen",
        ),
    ),
    "chosen_parted": (
        "secured_sliced",
        READER,
        (
            "view_read_twice_not_admitted",
            "by two plans, and the LIMIT of view public.secured_first",
        ),
    ),
    # The role has SELECT on some columns only, so no lock comes before the snapshot.
    "changed": (
        "secured_changed",
        READER,
        ("source_relation_conflict", '"secured_changed"'),
    ),
    # The policy alone reads the column, whose form no route reads.
    "generated": (
        "secured_named",
        READER,
        (
            "view_expression_not_admitted",
            "the generated column kind of public.secured_named",
        ),
    ),
    "loop": (
        "secured_loop",
        READER,
        ("view_cycle_found", "the policies of public.secured_loop read"),
    ),
    "loop_of_two_roles": (
        "secured_twice",
        READER,
        ("view_cycle_found", "the policies of public.secured_twice read"),
    ),
    # PostgreSQL counts a subquery in the WITH CHECK of a policy too.
    "loop_by_check": (
        "secured_checked",
        READER,
        ("view_cycle_found", "the policies of public.secured_checked read"),
    ),
    # The view reads the other one before a policy of the table asks for it.
    "loop_read_before": (
        "secured_both",
        READER,
        ("view_cycle_found", "the policies of public.secured_twice read"),
    ),
    "away": (
        "secured_far",
        READER,
        (
            "premise_scope_mismatch",
            "policy away of public.secured_far reads secured_away.members,",
        ),
    ),
}


def fixture(variant: str) -> tuple[str, str]:
    """The source text and the contract of one case."""
    import _pietto_sql_emission as emission

    relation, role, _ = CASES[variant]
    contract = json.loads(emission.fixture("postgres")["contract"])
    contract["environment"].append(
        dict(key="identifier_case", scope="statement", value="quoted_exact")
    )
    wide = dict(low=-(1 << 63), high=(1 << 63) - 1)
    field = emission._int_field("postgres", "id", "id", nullable=False, **wide)
    names = {"rows": relation}
    source = (
        "shape Row:\n    id: Int\nshape Parent:\n    id: Int\n    one = unique(id)\n"
    )
    source += f'source rows: Row = postgres.table("{relation}")\n'
    body = "    from rows\n    select id\n"
    if variant in ("hidden_parent", "unnamed_beside"):
        names["parents"] = "secured"
        source += 'source parents: Parent = postgres.table("secured")\n'
        body = (
            "    from rows\n    left join parents on rows.id == parents.id\n"
            "    select id = parents.id\n"
        )
    if variant == "unnamed_beside":
        body = body.replace("left", "inner").replace("id = parents.id", "rows.id")
    if variant == "chosen_twice":
        body = (
            "    from rows\n    let again = rows\n    left join again on rows.id == again.id\n"
            "    select rows.id\n"
        )
    contract["sources"] = [
        emission._declared_source("postgres", name, table, [field])
        for name, table in names.items()
    ]
    for declared in contract["sources"]:
        if role is not None:
            declared["premises"].append(
                dict(key="row_security", scope="source", value=role)
            )
    if variant == "unnamed_beside":
        contract["sources"][1]["premises"].pop()
    return source + "query result:\n" + body, json.dumps(contract)


def refused(variant: str) -> bool:
    return isinstance(CASES[variant][2][0], str)


def expected(variant: str) -> list[tuple]:
    ids, _ = CASES[variant][2]
    if variant == "hidden_parent":
        return [(i if i in ids else None,) for i in range(1, 5)]
    return [(i,) for i in ids]


def judge(variant: str, route: dict) -> list[str]:
    """What is wrong with the facts of one route beside its rows, or of a refusal."""
    found = CASES[variant][2]
    if not refused(variant):
        return [] if route["outcome"]["row_security"] == found[1] else ["row security"]
    raised = route.get("raised") or {}
    named = (raised.get("code"), raised.get("detail")) == ("PIE-R2007", found[0])
    ended = route.get("rows") == [] and route.get("outcome", {}).get("end") == "FAILED"
    return [] if named and ended and found[1] in raised.get("text", "") else ["refusal"]
