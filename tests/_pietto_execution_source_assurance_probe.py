"""Explicit bounded native acquisition; no database work during pytest/import."""

from pathlib import Path
import importlib
import importlib.util
import json
import time

ROOT = Path(__file__).resolve().parents[1]
_spec = importlib.util.spec_from_file_location(
    "_s06_transport", ROOT / "scripts/phase68_executor_premise.py"
)
assert _spec is not None and _spec.loader is not None
s01 = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(s01)


def quoted(name, target):
    q = '"' if target == "postgres" else "`"
    return q + name.replace(q, q * 2) + q


def manager(resources, sql, arguments=()):
    if resources.target == "postgres":
        with resources.manager.cursor() as cursor:
            cursor.execute(sql, arguments or None)
            return cursor.fetchall() if cursor.description else []
    if arguments:
        from _pietto_mysql_native_prepared import NativeStatement

        statement = NativeStatement(resources.manager)
        try:
            statement.prepare(sql)
            statement.execute(arguments)
            if statement.columns:
                rows, _ = resources.manager.get_rows(
                    binary=True, columns=statement.columns
                )
                return rows
            return []
        finally:
            statement.close()
    with resources.manager.cursor() as cursor:
        cursor.execute(sql)
        return cursor.fetchall() if cursor.description else []


def setup(resources):
    """Existing literal fixtures, with owned retained views and composite tokens."""
    import _pietto_target_conformance_cases as fixtures
    import _pietto_execution_rows_probe as previous
    import _pietto_execution_source_assurance_cases as cases

    target = resources.target
    for sql, args in (
        fixtures.emission_setup(target)
        + fixtures.native_setup(target)
        + fixtures.row_domain_setup(target)
        + cases.r2_bound_setup(target)
    ):
        manager(resources, sql, args)
    previous.setup_seven(resources)
    relations = set()
    for case, variant in cases.CASES:
        if case == "R2_seven":
            relations.add(
                ("public" if target == "postgres" else "phase66", "p68seven" + variant)
            )
            continue
        item = cases.fixture(target, case, variant)
        for source in json.loads(item["contract"])["sources"]:
            relations.add((source["relation"]["namespace"], source["relation"]["name"]))
    relations.add(
        ("public" if target == "postgres" else "phase66", cases.R2_BOUND_RELATION)
    )
    if target == "postgres":
        manager(
            resources,
            "CREATE FUNCTION public.p68_r2_immutable() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'immutable owned source'; END $$",
        )
    providers = []
    for index, (namespace, name) in enumerate(sorted(relations)):
        relation = quoted(namespace, target) + "." + quoted(name, target)
        backing = "p68_r2_base_" + str(index)
        registry = "p68_r2_registry_" + str(index)
        if target == "postgres":
            manager(
                resources,
                f"ALTER TABLE {relation} ADD COLUMN p68_raw_id BIGINT GENERATED ALWAYS AS IDENTITY",
            )
            manager(
                resources, f"ALTER TABLE {relation} RENAME TO {quoted(backing, target)}"
            )
            body = f"SELECT b.*,((p68_raw_id-1)%2)::bigint AS p68_part,((p68_raw_id-1)/2)::bigint AS p68_lid FROM {quoted(namespace, target)}.{quoted(backing, target)} AS b"
            if name == "phase66 part":
                body = f"SELECT b.*,CAST(id AS BIGINT) AS p68_part,p68_raw_id AS p68_lid FROM {quoted(namespace, target)}.{quoted(backing, target)} AS b"
            manager(resources, f"CREATE VIEW {relation} AS {body}")
            manager(
                resources,
                f"CREATE TRIGGER p68_r2_immutable BEFORE INSERT OR UPDATE OR DELETE ON {quoted(namespace, target)}.{quoted(backing, target)} FOR EACH ROW EXECUTE FUNCTION public.p68_r2_immutable()",
            )
            manager(resources, "SET search_path=pg_catalog")
            definition = manager(
                resources,
                "SELECT pg_catalog.pg_get_viewdef($1::regclass,true)",
                (relation,),
            )[0][0]
        else:
            manager(
                resources,
                f"ALTER TABLE {relation} ADD COLUMN p68_raw_id BIGINT NOT NULL AUTO_INCREMENT, ADD KEY p68_r2_source_key(p68_raw_id)",
            )
            manager(
                resources,
                f"RENAME TABLE {relation} TO {quoted(namespace, target)}.{quoted(backing, target)}",
            )
            body = f"SELECT b.*,CAST((p68_raw_id-1)%2 AS SIGNED) AS p68_part,CAST((p68_raw_id-1) DIV 2 AS SIGNED) AS p68_lid FROM {quoted(namespace, target)}.{quoted(backing, target)} AS b"
            if name == "phase66 part":
                body = f"SELECT b.*,CAST(id AS SIGNED) AS p68_part,p68_raw_id AS p68_lid FROM {quoted(namespace, target)}.{quoted(backing, target)} AS b"
            manager(resources, f"CREATE VIEW {relation} AS {body}")
            for action in ("INSERT", "UPDATE", "DELETE"):
                trigger = f"p68_r2_{index}_{action.lower()}"
                manager(
                    resources,
                    f"CREATE TRIGGER {quoted(trigger, target)} BEFORE {action} ON {quoted(namespace, target)}.{quoted(backing, target)} FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='immutable owned source'",
                )
            definition = manager(resources, "SHOW CREATE VIEW " + relation)[0][1]
        qualified_registry = quoted(namespace, target) + "." + quoted(registry, target)
        manager(
            resources,
            "CREATE TABLE "
            + qualified_registry
            + "(provider VARCHAR(64),version_tag VARCHAR(32),active INTEGER,revision VARCHAR(32))",
        )
        provider = "p68-provider-" + str(index)
        manager(
            resources,
            "INSERT INTO " + qualified_registry + f" VALUES('{provider}','v1',1,'r1')",
        )
        providers.append(
            dict(
                namespace=namespace,
                name=name,
                backing=backing,
                registry=registry,
                provider=provider,
                version="v1",
                revision="r1",
                definition=definition,
                view_sql=body,
                tokens=["p68_part", "p68_lid"],
            )
        )
    for sql, _ in resources.role_statements():
        manager(resources, sql)
    if target == "mysql":
        manager(resources, "GRANT SHOW VIEW ON phase66.* TO 'pietto_query'@'%'")
    return providers


def session_gone(resources, session):
    observations = []
    for _ in range(20):
        sql = (
            "SELECT COUNT(*) FROM pg_catalog.pg_stat_activity WHERE pid=$1"
            if resources.target == "postgres"
            else "SELECT COUNT(*) FROM information_schema.PROCESSLIST WHERE ID=?"
        )
        found = manager(resources, sql, (session,))[0][0]
        observations.append(int(found))
        if found == 0:
            return observations
        time.sleep(0.1)
    raise ValueError("owned native session did not close")
