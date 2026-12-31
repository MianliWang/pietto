//! Mirror of `pietto._project.project_postgres_source_assurance_verification` (`src/pietto/_project/project_postgres_source_assurance_verification.py`, 668 lines; Pietto 191f0eed).
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::collections::{BTreeSet, HashMap};
use std::mem::{replace, take};
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_contract::BoundSource;
use pietto_plan::_project::project_sql_emission_parameters::{DecimalValue, PyValue, same_value};
use pietto_plan::_project::project_sql_plan::Raised;
use pyvalue::PyInt;

use crate::_project::project_execution::{ExecutionError, RowSecurity};
use crate::_project::project_execution_postgres::int as whole;
use crate::_project::project_execution_postgres_adbc_native::{CONTEXT_SQL, SETTINGS};
use crate::_project::project_postgres_source_assurance::{
    CatalogNative, CatalogReply, MAX_DEPTH, MAX_OBJECTS, Named, Native, Node, SQL, all_read,
    by_name, is_checked, join_named, name_only, outputs_read, parse_native, policy_reads, sql_of,
    view_reads,
};
use crate::_project::project_postgres_view_admission::{
    ARRAY_QUERY, Choice, Function, Holder, Named as Of, Reason, Refused, Unsteady, form, is_own,
    names_objects, reads_as_caller, search_name, word, written,
};
use crate::_project::project_refinement_enumeration::{Atom, atom};
use crate::py::ValueError;

/// The fields of each node kind that a view may hold, by the major release whose catalog writes them
/// so. A field that a release adds or takes away is a new row here, never a silent pass: it may hold
/// a call.
pub const NODE_FIELDS: &[(i64, &[(&str, &[&str])])] = &[(18, NODE_FIELDS_18)];

const NODE_FIELDS_18: &[(&str, &[&str])] = &[
    (
        "AGGREF",
        &[
            "aggfnoid aggtype aggcollid inputcollid aggtranstype aggargtypes aggdirectargs args aggorder aggdistinct aggfilter aggstar aggvariadic aggkind aggpresorted agglevelsup aggsplit aggno aggtransno location",
        ],
    ),
    ("ALIAS", &["aliasname colnames"]),
    (
        "ARRAYCOERCEEXPR",
        &["arg elemexpr resulttype resulttypmod resultcollid coerceformat location"],
    ),
    (
        "ARRAYEXPR",
        &[
            "array_typeid array_collid element_typeid elements multidims list_start list_end location",
        ],
    ),
    ("BOOLEANTEST", &["arg booltesttype location"]),
    ("BOOLEXPR", &["boolop args location"]),
    (
        "CASEEXPR",
        &["casetype casecollid arg args defresult location"],
    ),
    ("CASETESTEXPR", &["typeId typeMod collation"]),
    ("CASEWHEN", &["expr result location"]),
    (
        "COALESCEEXPR",
        &["coalescetype coalescecollid args location"],
    ),
    (
        "COERCETODOMAIN",
        &["arg resulttype resulttypmod resultcollid coercionformat location"],
    ),
    (
        "COERCEVIAIO",
        &["arg resulttype resultcollid coerceformat location"],
    ),
    ("COLLATEEXPR", &["arg collOid location"]),
    (
        "COMMONTABLEEXPR",
        &[
            "ctename aliascolnames ctematerialized ctequery search_clause cycle_clause location cterecursive cterefcount ctecolnames ctecoltypes ctecoltypmods ctecolcollations",
        ],
    ),
    (
        "CONST",
        &["consttype consttypmod constcollid constlen constbyval constisnull location constvalue"],
    ),
    (
        "DISTINCTEXPR",
        &["opno opfuncid opresulttype opretset opcollid inputcollid args location"],
    ),
    ("FROMEXPR", &["fromlist quals"]),
    (
        "FUNCEXPR",
        &[
            "funcid funcresulttype funcretset funcvariadic funcformat funccollid inputcollid args location",
        ],
    ),
    ("GROUPINGFUNC", &["args refs cols agglevelsup location"]),
    ("GROUPINGSET", &["kind content location"]),
    (
        "JOINEXPR",
        &["jointype isNatural larg rarg usingClause join_using_alias quals alias rtindex"],
    ),
    (
        "MINMAXEXPR",
        &["minmaxtype minmaxcollid inputcollid op args location"],
    ),
    ("NAMEDARGEXPR", &["arg name argnumber location"]),
    (
        "NULLIFEXPR",
        &["opno opfuncid opresulttype opretset opcollid inputcollid args location"],
    ),
    ("NULLTEST", &["arg nulltesttype argisrow location"]),
    (
        "OPEXPR",
        &["opno opfuncid opresulttype opretset opcollid inputcollid args location"],
    ),
    (
        "PARAM",
        &["paramkind paramid paramtype paramtypmod paramcollid location"],
    ),
    (
        "QUERY",
        &[
            "commandType querySource canSetTag utilityStmt resultRelation hasAggs hasWindowFuncs hasTargetSRFs hasSubLinks hasDistinctOn hasRecursive hasModifyingCTE hasForUpdate hasRowSecurity hasGroupRTE isReturn cteList rtable rteperminfos jointree mergeActionList mergeTargetRelation mergeJoinCondition targetList override onConflict returningOldAlias returningNewAlias returningList groupClause groupDistinct groupingSets havingQual windowClause distinctClause sortClause limitOffset limitCount limitOption rowMarks setOperations constraintDeps withCheckOptions stmt_location stmt_len",
        ],
    ),
    (
        "RANGETBLENTRY",
        &[
            "alias eref rtekind relid inh relkind rellockmode perminfoindex tablesample lateral inFromCl securityQuals",
            "alias eref rtekind subquery security_barrier relid inh relkind rellockmode perminfoindex lateral inFromCl securityQuals",
            "alias eref rtekind jointype joinmergedcols joinaliasvars joinleftcols joinrightcols join_using_alias lateral inFromCl securityQuals",
            "alias eref rtekind functions funcordinality lateral inFromCl securityQuals",
            "alias eref rtekind values_lists coltypes coltypmods colcollations lateral inFromCl securityQuals",
            "alias eref rtekind ctename ctelevelsup self_reference coltypes coltypmods colcollations lateral inFromCl securityQuals",
            "alias eref rtekind groupexprs lateral inFromCl securityQuals",
        ],
    ),
    (
        "RANGETBLFUNCTION",
        &[
            "funcexpr funccolcount funccolnames funccoltypes funccoltypmods funccolcollations funcparams",
        ],
    ),
    ("RANGETBLREF", &["rtindex"]),
    (
        "RELABELTYPE",
        &["arg resulttype resulttypmod resultcollid relabelformat location"],
    ),
    (
        "ROWCOMPAREEXPR",
        &["cmptype opnos opfamilies inputcollids largs rargs"],
    ),
    ("ROWEXPR", &["args row_typeid row_format colnames location"]),
    (
        "RTEPERMISSIONINFO",
        &["relid inh requiredPerms checkAsUser selectedCols insertedCols updatedCols"],
    ),
    (
        "SCALARARRAYOPEXPR",
        &["opno opfuncid hashfuncid negfuncid useOr inputcollid args location"],
    ),
    (
        "SETOPERATIONSTMT",
        &["op all larg rarg colTypes colTypmods colCollations groupClauses"],
    ),
    (
        "SORTGROUPCLAUSE",
        &["tleSortGroupRef eqop sortop reverse_sort nulls_first hashable"],
    ),
    ("SQLVALUEFUNCTION", &["op type typmod location"]),
    (
        "SUBLINK",
        &["subLinkType subLinkId testexpr operName subselect location"],
    ),
    (
        "SUBSCRIPTINGREF",
        &[
            "refcontainertype refelemtype refrestype reftypmod refcollid refupperindexpr reflowerindexpr refexpr refassgnexpr",
        ],
    ),
    (
        "TARGETENTRY",
        &["expr resno resname ressortgroupref resorigtbl resorigcol resjunk"],
    ),
    (
        "VAR",
        &[
            "varno varattno vartype vartypmod varcollid varnullingrels varlevelsup varreturningtype varnosyn varattnosyn location",
        ],
    ),
    (
        "WINDOWCLAUSE",
        &[
            "name refname partitionClause orderClause frameOptions startOffset endOffset startInRangeFunc endInRangeFunc inRangeColl inRangeAsc inRangeNullsFirst winref copiedOrder",
        ],
    ),
    (
        "WINDOWFUNC",
        &[
            "winfnoid wintype wincollid inputcollid args aggfilter runCondition winref winstar winagg location",
        ],
    ),
];

/// The fields of a node that hold a function, an operator, a type or a collation, or a list of them:
/// what the acquisition reads and the verifier asks for.
pub const FUNCTION_KEYS: &[&str] = &[
    "funcid",
    "opfuncid",
    "hashfuncid",
    "negfuncid",
    "aggfnoid",
    "winfnoid",
    "startInRangeFunc",
    "endInRangeFunc",
];
pub const OPERATOR_KEYS: &[&str] = &["opno", "opnos", "eqop", "sortop"];
pub const TYPE_KEYS: &[&str] = &[
    "vartype",
    "consttype",
    "funcresulttype",
    "opresulttype",
    "resulttype",
    "type",
    "paramtype",
    "aggtype",
    "wintype",
    "casetype",
    "coalescetype",
    "minmaxtype",
    "array_typeid",
    "element_typeid",
    "refcontainertype",
    "refelemtype",
    "refrestype",
    "typeId",
    "row_typeid",
    "colTypes",
];
pub const COLLATION_KEYS: &[&str] = &[
    "varcollid",
    "constcollid",
    "funccollid",
    "opcollid",
    "inputcollid",
    "inputcollids",
    "resultcollid",
    "collOid",
    "aggcollid",
    "wincollid",
    "casecollid",
    "coalescecollid",
    "minmaxcollid",
    "array_collid",
    "refcollid",
    "collation",
    "inRangeColl",
    "colCollations",
];

/// Whether `node` has the fields of an admitted kind on the release that a contract accepts. The
/// fields of another may mean anything.
pub fn is_known(node: &Node) -> bool {
    let major = pietto_emit::release::POSTGRES_VERSION_NUM / 10_000;
    let names: Vec<&str> = node.fields.iter().map(|(key, _)| key.as_str()).collect();
    let names = names.join(" ");
    (NODE_FIELDS.iter())
        .filter(|(release, _)| *release == major)
        .flat_map(|(_, kinds)| *kinds)
        .any(|(tag, layouts)| *tag == node.tag && layouts.contains(&names.as_str()))
}

/// The OIDs that the fields `keys` of `node` hold, none of them 0.
pub fn named_oids(node: &Node, keys: &[&str]) -> Vec<i128> {
    let mut found = Vec::new();
    for (key, value) in &node.fields {
        if !keys.contains(&key.as_str()) {
            continue;
        }
        match value {
            Native::Int(oid) => found.push(*oid),
            // `(o 23 25)`
            Native::List(items) => found.extend(items.iter().filter_map(native_int)),
            _ => {}
        }
    }
    found.retain(|oid| *oid != 0);
    found
}

/// py: `_project/project_postgres_source_assurance_verification.py:92`
pub const TYPE_PROFILE: &[(i64, &str, [&str; 4])] = &[
    (16, "bool", ["boolin", "boolout", "boolrecv", "boolsend"]),
    (
        17,
        "bytea",
        ["byteain", "byteaout", "bytearecv", "byteasend"],
    ),
    (19, "name", ["namein", "nameout", "namerecv", "namesend"]),
    (20, "int8", ["int8in", "int8out", "int8recv", "int8send"]),
    (21, "int2", ["int2in", "int2out", "int2recv", "int2send"]),
    (23, "int4", ["int4in", "int4out", "int4recv", "int4send"]),
    (25, "text", ["textin", "textout", "textrecv", "textsend"]),
    (26, "oid", ["oidin", "oidout", "oidrecv", "oidsend"]),
    (
        114,
        "json",
        ["json_in", "json_out", "json_recv", "json_send"],
    ),
    (
        700,
        "float4",
        ["float4in", "float4out", "float4recv", "float4send"],
    ),
    (
        701,
        "float8",
        ["float8in", "float8out", "float8recv", "float8send"],
    ),
    (
        1042,
        "bpchar",
        ["bpcharin", "bpcharout", "bpcharrecv", "bpcharsend"],
    ),
    (
        1043,
        "varchar",
        ["varcharin", "varcharout", "varcharrecv", "varcharsend"],
    ),
    (
        1082,
        "date",
        ["date_in", "date_out", "date_recv", "date_send"],
    ),
    (
        1114,
        "timestamp",
        [
            "timestamp_in",
            "timestamp_out",
            "timestamp_recv",
            "timestamp_send",
        ],
    ),
    (
        1184,
        "timestamptz",
        [
            "timestamptz_in",
            "timestamptz_out",
            "timestamptz_recv",
            "timestamptz_send",
        ],
    ),
    (
        1700,
        "numeric",
        ["numeric_in", "numeric_out", "numeric_recv", "numeric_send"],
    ),
    (
        2950,
        "uuid",
        ["uuid_in", "uuid_out", "uuid_recv", "uuid_send"],
    ),
    (
        3802,
        "jsonb",
        ["jsonb_in", "jsonb_out", "jsonb_recv", "jsonb_send"],
    ),
];

/// What the checks raise: their `ExecutionError`, or another Python exception the oracle lets
/// propagate (`atom`'s `ValueError("REFINEMENT_CARRIER")`; the class name otherwise).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyError {
    Execution(ExecutionError),
    Value(ValueError),
    Python(&'static str),
    /// The attempt ended before the check did.
    Ended(Raised),
}
impl From<ExecutionError> for VerifyError {
    fn from(error: ExecutionError) -> Self {
        Self::Execution(error)
    }
}
impl From<ValueError> for VerifyError {
    fn from(error: ValueError) -> Self {
        Self::Value(error)
    }
}

/// py: `_project/project_postgres_source_assurance_verification.py:118` (the default code is
/// `POSTGRES_SOURCE_NOT_QUALIFIED`).
///
/// # Errors
/// `code` when `condition` is false.
pub fn need(condition: bool, code: &str) -> Result<(), ExecutionError> {
    if condition {
        Ok(())
    } else {
        Err(ExecutionError::new(code))
    }
}

/// The default `need` code.
pub const NOT_QUALIFIED: &str = "POSTGRES_SOURCE_NOT_QUALIFIED";

/// py: `_project/project_postgres_source_assurance_verification.py:123`
///
/// # Errors
/// `atom`'s `REFINEMENT_CARRIER`.
pub fn values(rows: &[Vec<PyValue>]) -> Result<Vec<Vec<Atom>>, ValueError> {
    rows.iter()
        .map(|row| row.iter().map(atom).collect())
        .collect()
}

/// `values((row,))`.
fn row_values(row: &[PyValue]) -> Result<Vec<Vec<Atom>>, ValueError> {
    Ok(vec![row.iter().map(atom).collect::<Result<_, _>>()?])
}

/// The result column type oids of each catalog query.
fn expected_types(kind: &str) -> Option<&'static [i64]> {
    Some(match kind {
        "resolve" => &[20],
        "reloaded" => &[16],
        "relation" => &[20, 25, 25, 25, 25, 20, 16, 16, 25, 20, 25, 20, 16],
        "attributes" => &[23, 25, 20, 20, 25, 25],
        "column_types" => &[25, 20, 23, 25, 25],
        "children" => &[20, 23, 16],
        "rewrite" => &[20, 25, 25, 16, 25, 25],
        "function" => &[20, 25, 25, 25, 25, 25, 25, 20, 25, 16, 25, 16, 25, 20, 16],
        "type" => &[20, 25, 25, 25, 20, 20, 20, 20, 20, 20, 16],
        "operator" => &[20, 25, 25, 20, 20, 20, 20, 16],
        "collation" => &[20, 25, 25, 25, 16, 23, 16],
        "role" => &[20, 25, 16, 16, 16],
        "members" => &[20, 20, 20, 16, 16, 16],
        "not_null" => &[25],
        "unique_indexes" => &[20, 25],
        "collations" => &[25, 25],
        "populated" | "row_security" => &[16],
        "policies" => &[25, 25, 16, 16],
        "depends" => &[25, 20],
        "function_name" | "operator_name" | "type_name" | "relation_name" | "serial" => &[25],
        _ => return None,
    })
}

const CONTEXT_TYPES: &[i64] = &[
    23, 25, 25, 25, 20, 20, 23, 25, 25, 25, 25, 25, 25, 25, 25, 25, 25, 23, 25,
];

/// py: `_project/project_postgres_source_assurance_verification.py:127`
///
/// # Errors
/// The oracle's `ExecutionError` codes, or `atom`'s carrier `ValueError`.
pub fn verify_native_reply(
    reply: &CatalogNative,
    sql: &str,
    arguments: &[PyValue],
    rows: &[Vec<PyValue>],
) -> Result<(), VerifyError> {
    const REPLY: &str = "POSTGRES_SOURCE_NATIVE_REPLY";
    need(
        reply.sql() == sql.as_bytes()
            && row_values(reply.arguments())? == row_values(arguments)?
            && reply.terminal() == "NORMAL"
            && values(reply.rows())? == values(rows)?,
        REPLY,
    )?;
    let CatalogNative::Catalog(reply) = reply else {
        return Ok(());
    };
    let expected = if sql == CONTEXT_SQL {
        Some(CONTEXT_TYPES)
    } else {
        SQL.iter()
            .find(|(_, v)| *v == sql)
            .and_then(|(k, _)| expected_types(k))
    };
    let Some(expected) = expected else {
        return Err(ExecutionError::new("POSTGRES_SOURCE_NATIVE_SCHEMA").into());
    };
    need(
        reply
            .metadata
            .iter()
            .enumerate()
            .all(|(i, m)| m.0 == i as i64)
            && reply
                .metadata
                .iter()
                .map(|m| m.2)
                .eq(expected.iter().copied()),
        "POSTGRES_SOURCE_NATIVE_SCHEMA",
    )?;
    need(
        reply.status.starts_with(b"SELECT "),
        "POSTGRES_SOURCE_NATIVE_TERMINAL",
    )?;
    for row in &reply.rows {
        need(row.len() == expected.len(), "POSTGRES_SOURCE_NATIVE_SCHEMA")?;
        for (value, oid) in row.iter().zip(expected) {
            let typed = match oid {
                16 => matches!(value, PyValue::Bool(_)),
                20 | 23 => matches!(value, PyValue::Int(_)),
                _ => matches!(value, PyValue::Str(_)),
            };
            need(
                matches!(value, PyValue::None) || typed,
                "POSTGRES_SOURCE_NATIVE_TYPE",
            )?;
        }
    }
    Ok(())
}

/// py: `_project/project_postgres_source_assurance_verification.py:205`
///
/// No acquisition call or constructor-derived safe verdict is consumed. An error about one of
/// `roots` leaves in `at` where it is. `named` holds the columns of each of `sources` that the
/// attempt names: of a source, and of each relation below it, no other column is checked.
/// `checkpoint` is asked before each relation.
///
/// # Errors
/// The oracle's `ExecutionError` codes, or the Python exception it lets propagate; `checkpoint`'s.
pub fn verify_catalog(
    roots: &[(String, String)],
    root_oids: &[PyValue],
    replies: &[CatalogReply],
    context: &[PyValue],
    schemas: &[String],
    context_native: Option<&CatalogNative>,
    sources: &[Arc<BoundSource>],
    named: &[BTreeSet<String>],
    checkpoint: &dyn Fn() -> Result<(), Raised>,
    at: &mut Option<Fault>,
) -> Result<Closure, VerifyError> {
    need(
        roots.len() == root_oids.len()
            && sources.len() <= roots.len()
            && sources.len() == named.len()
            && sources
                .iter()
                .zip(roots)
                .all(|(s, r)| s.namespace == r.0 && s.name == r.1),
        NOT_QUALIFIED,
    )?;
    let context_row = [context.to_vec()];
    need(
        match context_native {
            None => false,
            Some(native) => {
                native.sql() == CONTEXT_SQL.as_bytes()
                    && native.arguments().is_empty()
                    && native.terminal() == "NORMAL"
                    && values(native.rows())? == values(&context_row)?
            }
        },
        "POSTGRES_SOURCE_NATIVE_CONTEXT",
    )?;
    verify_native_reply(
        context_native.expect("checked"),
        CONTEXT_SQL,
        &[],
        &context_row,
    )?;
    need(
        context.len() == 19
            && is_int(&context[0], pietto_emit::release::POSTGRES_VERSION_NUM)
            && context[9..16]
                .iter()
                .zip(SETTINGS)
                .all(|(v, s)| s.iter().any(|s| is_str(v, s)))
            && (is_str(&context[8], "repeatable read") || is_str(&context[8], "serializable")),
        "POSTGRES_SOURCE_NATIVE_CONTEXT",
    )?;
    let mut check = Catalog {
        index: Vec::new(),
        places: HashMap::new(),
        used: Vec::new(),
        checkpoint,
        schemas,
        context,
        checked_roles: Vec::new(),
        paths: Vec::new(),
        stack: Vec::new(),
        column: None,
        holder: Holder::default(),
        known: BTreeSet::new(),
        collations: Vec::new(),
        refused: None,
        computes: false,
        roots: Vec::new(),
        reads: RootReads::default(),
        below: Vec::new(),
        unread: Vec::new(),
        judged: Vec::new(),
        named_role: false,
        asks_role: false,
        exists: false,
        secured: Vec::new(),
        settled: Vec::new(),
        renamed: Vec::new(),
        shared: false,
        splits: true,
    };
    for reply in replies {
        let Some(sql) = sql_of(&reply.kind) else {
            return Err(ExecutionError::new(NOT_QUALIFIED).into());
        };
        need(
            check.find(&reply.kind, &reply.arguments).is_none(),
            "POSTGRES_SOURCE_DUPLICATE_REPLY",
        )?;
        let native = &reply.native;
        need(
            native.sql() == sql.as_bytes()
                && row_eq(native.arguments(), &reply.arguments)
                && native.terminal() == "NORMAL"
                && values(native.rows())? == values(&reply.rows)?,
            "POSTGRES_SOURCE_NATIVE_REPLY",
        )?;
        verify_native_reply(native, sql, &reply.arguments, &reply.rows)?;
        let place = lookup(&reply.kind, &reply.arguments);
        check.places.insert(place, check.index.len());
        check.index.push((
            reply.kind.clone(),
            reply.arguments.clone(),
            reply.rows.clone(),
        ));
        check.used.push(false);
    }
    let session = context[4].clone();
    check.role(&session, 0)?;
    for (i, (root, oid)) in roots.iter().zip(root_oids).enumerate() {
        let fault = |column, refused| Fault {
            root: i,
            column,
            refused,
        };
        *at = Some(fault(None, None));
        let root_args = [
            PyValue::Str(root.0.as_str().into()),
            PyValue::Str(root.1.as_str().into()),
        ];
        let resolved = check.rows("resolve", &root_args)?;
        need(
            resolved.len() == 1 && row_eq(&resolved[0], std::slice::from_ref(oid)),
            "POSTGRES_SOURCE_ROOT",
        )?;
        let r = check.one("relation", oid, 13)?;
        need(
            is_str(&r[1], &root.0) && is_str(&r[2], &root.1),
            "POSTGRES_SOURCE_ROOT",
        )?;
        // The registries follow the sources, one for each in the same order: its role reads both.
        let source = sources.get(i.checked_sub(sources.len()).unwrap_or(i));
        let role = source.and_then(|s| s.row_security.as_deref());
        let below = Below {
            holder: Holder::default(),
            oid: oid.clone(),
            inherit: PyValue::Bool(true),
            path: vec![text("root"), int(i as i128)],
            role: session.clone(),
            named: named.get(i).map(all_read),
            inherited: false,
            place: Place::Merged,
            shared: false,
            renamed: false,
        };
        let visited = check
            .reader(root, role)
            .and_then(|()| check.visit(below))
            .and_then(|()| {
                let collations = take(&mut check.collations);
                collations.iter().try_for_each(|oid| check.collation(oid))
            });
        visited.inspect_err(|_| *at = Some(fault(check.column.take(), check.refused.take())))?;
        check.roots.push(take(&mut check.reads));
        if i < sources.len() {
            const IDENTITY: &str = "POSTGRES_SOURCE_CATALOG_IDENTITY";
            let types = check.rows("column_types", std::slice::from_ref(oid))?;
            let mut names: Vec<&PyValue> = Vec::new();
            for row in &types {
                let first = row.first().ok_or(VerifyError::Python("IndexError"))?;
                if !names.iter().any(|n| py_eq(n, first)) {
                    names.push(first);
                }
            }
            need(
                names.len() == types.len()
                    && types.iter().all(|row| {
                        row.len() == 5
                            && matches!(row[0], PyValue::Str(_))
                            && matches!(row[1], PyValue::Int(_))
                            && matches!(row[2], PyValue::Int(_))
                            && matches!(row[3], PyValue::Str(_))
                            && matches!(row[4], PyValue::Str(_) | PyValue::None)
                    }),
                IDENTITY,
            )?;
            let mut attributes: Vec<(PyValue, PyValue)> = Vec::new();
            for row in check.rows("attributes", std::slice::from_ref(oid))? {
                let (Some(name), Some(typ)) = (row.get(1), row.get(2)) else {
                    return Err(VerifyError::Python("IndexError"));
                };
                match attributes.iter_mut().find(|(k, _)| py_eq(k, name)) {
                    Some(slot) => slot.1 = typ.clone(),
                    None => attributes.push((name.clone(), typ.clone())),
                }
            }
            need(
                types.iter().all(|row| {
                    attributes
                        .iter()
                        .find(|(k, _)| py_eq(k, &row[0]))
                        .is_some_and(|(_, v)| py_eq(v, &row[1]))
                }),
                IDENTITY,
            )?;
        }
    }
    *at = None;
    need(check.used.iter().all(|u| *u), "POSTGRES_SOURCE_EXTRA_REPLY")?;
    Ok(Closure {
        paths: check.paths,
        computes: check.computes,
        roots: check.roots,
        row_security: check.secured,
    })
}

/// Which root an error is about, with the column at fault where it is one of the root's own, and
/// what of a view or a virtual generated column is refused.
#[derive(Debug, Clone, PartialEq)]
pub struct Fault {
    pub root: usize,
    pub column: Option<String>,
    pub refused: Option<Refused>,
}

/// What the verifier says of the relations below the roots.
#[derive(Debug, Clone, Default)]
pub struct Closure {
    pub paths: Vec<CatalogPath>,
    /// Whether a view or a generated column calls a function that can itself fail with SQLSTATE
    /// 22003 or 22012.
    pub computes: bool,
    pub roots: Vec<RootReads>,
    /// Whose rows the attempt sees of each relation whose rows depend on the role.
    pub row_security: Vec<RowSecurity>,
}

/// What another read of one root may answer otherwise.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RootReads {
    /// Also in the same snapshot, the first of each relation, apart where it is copied.
    pub unsteady: Vec<Choice>,
    /// In another transaction: the first call that is not immutable.
    pub later: Option<Unsteady>,
    /// Whether a relation of it has partitions or children.
    pub parted: bool,
    /// Whether it reads a table with row security, for which the contract names the role.
    pub secured: bool,
    /// The OIDs of the tables whose policies ask for other relations.
    pub asking: BTreeSet<String>,
}

/// One security path: `(path, oid, inherit, permission role, child role, session role)`, and the
/// columns of the relation that were checked.
pub type CatalogPath = (
    Vec<PyValue>,
    PyValue,
    PyValue,
    PyValue,
    PyValue,
    PyValue,
    Vec<String>,
);

fn text(s: &str) -> PyValue {
    PyValue::Str(s.into())
}

fn int(n: i128) -> PyValue {
    PyValue::Int(PyInt::from(n))
}

/// Python `==` of two carrier values (`True == 1`; same type and value otherwise).
fn py_eq(a: &PyValue, b: &PyValue) -> bool {
    match (a, b) {
        (PyValue::Bool(x), PyValue::Int(n)) | (PyValue::Int(n), PyValue::Bool(x)) => {
            *n == PyInt::from(i64::from(*x))
        }
        _ => same_value(a, b).unwrap_or(false),
    }
}

/// Tuple `==`.
fn row_eq(a: &[PyValue], b: &[PyValue]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| py_eq(x, y))
}

fn is_int(value: &PyValue, n: i64) -> bool {
    py_eq(value, &PyValue::Int(PyInt::from(n)))
}

fn is_str(value: &PyValue, s: &str) -> bool {
    matches!(value, PyValue::Str(t) if t.as_str() == Some(s))
}

/// `value is False` / `value is True`.
fn is_bool(value: &PyValue, b: bool) -> bool {
    matches!(value, PyValue::Bool(x) if *x == b)
}

/// Python truthiness.
fn truthy(value: &PyValue) -> bool {
    match value {
        PyValue::None => false,
        PyValue::Bool(b) => *b,
        PyValue::Int(n) => *n != PyInt::from(0),
        PyValue::Float(f) => *f != 0.0,
        PyValue::Str(s) => !s.is_empty(),
        PyValue::Decimal(DecimalValue::Finite(d)) => d.as_tuple().1.iter().any(|&x| x != 0),
        _ => true,
    }
}

fn native_truthy(value: &Native) -> bool {
    match value {
        Native::None => false,
        Native::Bool(b) => *b,
        Native::Int(n) => *n != 0,
        Native::Str(s) => !s.is_empty(),
        Native::List(items) => !items.is_empty(),
        Native::Node(_) => true,
    }
}

/// A node value as the carrier value it is compared or looked up as.
fn to_py(value: &Native) -> PyValue {
    match value {
        Native::None => PyValue::None,
        Native::Bool(b) => PyValue::Bool(*b),
        Native::Int(n) => int(*n),
        Native::Str(s) => text(s),
        // shortcut: a tuple or node never equals a catalog value; lookups with one miss.
        Native::List(_) | Native::Node(_) => PyValue::Other,
    }
}

/// `value is False` on a node value.
fn native_false(value: &Native) -> bool {
    matches!(value, Native::Bool(false))
}

/// `a is b` of two decoded values: `None` and bools are singletons, CPython caches the ints
/// -5..=256 and the one-character Latin-1 strings; any other decoded object is fresh.
fn native_is(a: &Native, b: &Native) -> bool {
    match (a, b) {
        (Native::None, Native::None) => true,
        (Native::Bool(x), Native::Bool(y)) => x == y,
        (Native::Int(x), Native::Int(y)) => x == y && (-5..=256).contains(x),
        (Native::Str(x), Native::Str(y)) => {
            x == y && x.chars().count() <= 1 && x.chars().all(|c| (c as u32) < 256)
        }
        _ => false,
    }
}

/// `type(value) is int` and its value.
fn native_int(value: &Native) -> Option<i128> {
    match value {
        Native::Int(n) => Some(*n),
        _ => None,
    }
}

/// `str(v)` of a catalog value (`" ".join(str(v) for v in op[3:5] if v)`).
fn py_str(value: &PyValue) -> String {
    match value {
        PyValue::Int(n) => n.decimal_unlimited(),
        PyValue::Bool(b) => (if *b { "True" } else { "False" }).to_owned(),
        PyValue::Str(s) => s.as_str().unwrap_or_default().to_owned(),
        PyValue::None => "None".to_owned(),
        // shortcut: no other carrier reaches an operator's type oids.
        _ => String::new(),
    }
}

/// `row[k]`, IndexError past the end.
fn at(row: &[PyValue], k: usize) -> Result<&PyValue, VerifyError> {
    row.get(k).ok_or(VerifyError::Python("IndexError"))
}

/// Whether a contract's storage describes the type `oid`, whose functions are then checked too.
pub fn is_profiled(oid: &PyValue) -> bool {
    TYPE_PROFILE.iter().any(|(known, ..)| is_int(oid, *known))
}

/// Whether the catalog row `row` of a type is that of an array which PostgreSQL made for a type of
/// the user (`array_in`): its element's type then decides.
pub fn is_own_array(row: &[PyValue]) -> bool {
    matches!(row, [oid, .., input, _, _, _, _] if !is_own(oid) && is_int(input, 750))
}

/// The type of the value that `node` computes, where its kind says it.
pub fn type_of(node: &Native) -> Option<PyValue> {
    let Native::Node(node) = node else {
        return None;
    };
    let field = |key: &str| node.get(key).ok();
    let key = match node.tag.as_str() {
        "SUBLINK" if *field("subLinkType")? == Native::Int(4) => {
            let Native::Node(query) = field("subselect")? else {
                return None;
            };
            let Native::List(outputs) = query.get("targetList").ok()? else {
                return None;
            };
            return type_of(outputs.first()?);
        }
        "TARGETENTRY" => return type_of(field("expr")?),
        "COLLATEEXPR" | "NAMEDARGEXPR" => return type_of(field("arg")?),
        "AGGREF" => "aggtype",
        "ARRAYEXPR" => "array_typeid",
        "CASEEXPR" => "casetype",
        "CASETESTEXPR" => "typeId",
        "COALESCEEXPR" => "coalescetype",
        "CONST" => "consttype",
        "FUNCEXPR" => "funcresulttype",
        "MINMAXEXPR" => "minmaxtype",
        "OPEXPR" | "NULLIFEXPR" => "opresulttype",
        "PARAM" => "paramtype",
        "SQLVALUEFUNCTION" => "type",
        "SUBSCRIPTINGREF" => "refrestype",
        "VAR" => "vartype",
        "WINDOWFUNC" => "wintype",
        "ARRAYCOERCEEXPR" | "COERCEVIAIO" | "RELABELTYPE" => "resulttype",
        _ => return None,
    };
    field(key).map(to_py)
}

/// Whether the aggregate `n` reads its values in their own order, so that rows which tie there give
/// it equal values: `string_agg(name, ', ' ORDER BY name)`, `array_agg(DISTINCT id)`. Only types
/// whose equal values have one text count.
fn sorts_itself(n: &Node) -> bool {
    const EXACT: &[i64] = &[16, 20, 21, 23, 25, 1043, 1082, 1114, 1184, 2950];
    let list = |key: &str| match n.get(key) {
        Ok(Native::List(items)) => &items[..],
        _ => &[],
    };
    let of = |item: &Native, key: &str| match item {
        Native::Node(item) => item.get(key).ok().cloned(),
        _ => None,
    };
    let sorted: Vec<_> = (list("aggorder").iter().chain(list("aggdistinct")))
        .filter_map(|clause| of(clause, "tleSortGroupRef"))
        .collect();
    let steady = |value: &Native| {
        let constant = matches!(of(value, "expr"), Some(Native::Node(e)) if e.tag == "CONST");
        constant
            || of(value, "ressortgroupref").is_some_and(|by| sorted.contains(&by))
                && type_of(value).is_some_and(|oid| EXACT.iter().any(|known| is_int(&oid, *known)))
    };
    let own = |value: &&Native| of(value, "resjunk") == Some(Native::Bool(false));
    !sorted.is_empty() && list("args").iter().filter(own).all(steady)
}

/// How often PostgreSQL computes what a query holds, for one read of the source above it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// In a query that it merges with the one that reads it: an output is computed where it is
    /// named.
    Merged,
    Once,
    /// In a condition of WHERE or of an inner JOIN, whose EXISTS and IN become joins.
    Condition,
    /// In a query that it merges with one that may name an output of it twice.
    Doubled,
    /// In a subquery of such an output, of which each place has a copy: what reads the source decides
    /// how many there are, but for `Twice`.
    Copied,
    Twice,
    /// In another EXISTS, for which PostgreSQL has two plans (`AlternativeSubPlan`).
    Split,
}

/// The entries of `table`, the range table of `query`, and its WITH queries of which it may name one
/// output in two places: PostgreSQL then computes an output that is a subquery twice, where it merges
/// the relation with the query. It stores a WITH query that is read twice, or that says so.
fn named_twice(query: &Node, table: &[Native]) -> Vec<Arc<Node>> {
    fn count(value: &Native, level: i128, seen: &mut HashMap<(i128, i128), usize>) {
        match value {
            Native::List(items) => items.iter().for_each(|item| count(item, level, seen)),
            Native::Node(n) => {
                let of = |key: &str| n.get(key).ok().and_then(native_int);
                if n.tag == "VAR" && of("varlevelsup") == Some(level) {
                    let var = (of("varno").unwrap_or(0), of("varattno").unwrap_or(0));
                    *seen.entry(var).or_default() += 1;
                }
                let level = level + i128::from(n.tag == "QUERY");
                // A JOIN lists each column that somebody could name.
                (n.fields.iter().filter(|(key, _)| key != "joinaliasvars"))
                    .for_each(|(_, child)| count(child, level, seen));
            }
            _ => {}
        }
    }
    let mut seen = HashMap::new();
    (query.fields.iter()).for_each(|(_, child)| count(child, 0, &mut seen));
    let of = |entry: &Native, key: &str| match entry {
        Native::Node(entry) => entry.get(key).ok().cloned(),
        _ => None,
    };
    // A column of a JOIN itself may stand for one of either side.
    let joins = |place: i128| {
        let entry = usize::try_from(place - 1).ok().and_then(|at| table.get(at));
        entry.is_some_and(|entry| of(entry, "rtekind") == Some(Native::Int(2)))
    };
    let any = seen.keys().any(|(place, _)| joins(*place));
    let twice = |place: usize| {
        any || (seen.iter()).any(|((of, _), times)| *of == place as i128 + 1 && *times > 1)
    };
    let entries = (table.iter().enumerate()).filter(|(place, _)| twice(*place));
    let mut found: Vec<Native> = entries.map(|(_, entry)| entry.clone()).collect();
    if let Ok(Native::List(queries)) = query.get("cteList") {
        for with in queries {
            let stored = of(with, "ctematerialized") == Some(Native::Int(1))
                || of(with, "ctematerialized") == Some(Native::Int(0))
                    && of(with, "cterefcount") != Some(Native::Int(1));
            // One that another query below reads is not among the entries.
            let own = |entry: &Native| {
                of(entry, "ctename") == of(with, "ctename")
                    && of(entry, "ctelevelsup") == Some(Native::Int(0))
            };
            let read = table.iter().position(own);
            if !stored && read.is_none_or(twice) {
                found.push(with.clone());
            }
        }
    }
    let node = |entry| match entry {
        Native::Node(entry) => Some(entry),
        _ => None,
    };
    found.into_iter().filter_map(node).collect()
}

/// Whether an EXISTS or an IN below `n`, a node of a condition, still becomes a join
/// (`pull_up_sublinks_qual_recurse`).
fn joins_below(n: &Node) -> bool {
    let exists = |value: &Native| matches!(value, Native::Node(n) if n.tag == "SUBLINK" && n.get("subLinkType") == Ok(&Native::Int(0)));
    let (op, args) = (n.get("boolop"), n.get("args"));
    match (op, args) {
        (Ok(Native::Str(op)), _) if op == "and" => true,
        (Ok(Native::Str(op)), Ok(Native::List(args))) if op == "not" => args.iter().all(exists),
        _ => false,
    }
}

/// Adds to `settled` what gives the elements of the array `value` in an order of its own, where no
/// reader asks for the order.
fn elements(value: &Native, settled: &mut Vec<Arc<Node>>) {
    let Native::Node(n) = value else {
        return;
    };
    let field = |key: &str| n.get(key).unwrap_or(&Native::None);
    let list = |value: &Native| match value {
        Native::List(items) => items.clone(),
        _ => Vec::new(),
    };
    match n.tag.as_str() {
        "RELABELTYPE" | "ARRAYCOERCEEXPR" => elements(field("arg"), settled),
        "TARGETENTRY" => elements(field("expr"), settled),
        "COALESCEEXPR" => (list(field("args")).iter()).for_each(|arg| elements(arg, settled)),
        "SUBLINK" if *field("subLinkType") == Native::Int(4) => {
            if let Native::Node(query) = field("subselect") {
                let outputs = query.get("targetList").map_or_else(|_| Vec::new(), list);
                outputs.iter().for_each(|output| elements(output, settled));
            }
        }
        "SUBLINK" | "AGGREF" => settled.push(n.clone()),
        _ => {}
    }
}

/// Whether PostgreSQL may merge the query `n` with the one that reads it (`is_simple_subquery`, and
/// for the operands of a UNION ALL `is_simple_union_all`).
fn merges(n: &Node) -> bool {
    const KEPT: &[&str] = &[
        "hasAggs",
        "hasWindowFuncs",
        "hasTargetSRFs",
        "cteList",
        "groupClause",
        "groupingSets",
        "havingQual",
        "distinctClause",
        "sortClause",
        "limitOffset",
        "limitCount",
    ];
    !KEPT.iter().any(|key| n.get(key).is_ok_and(native_truthy))
}

/// A relation that a definition reads: its OID and `inh`, where, the role that reads it, and what
/// the definition, `holder`, names of it.
struct Below {
    holder: Holder,
    oid: PyValue,
    inherit: PyValue,
    path: Vec<PyValue>,
    role: PyValue,
    named: Option<Named<String>>,
    inherited: bool,
    place: Place,
    /// Whether each parallel worker may read it for itself.
    shared: bool,
    /// Whether the query that reads it may name one of its outputs twice.
    renamed: bool,
}

/// A relation, its `inh`, the role that reads it, whether a parent hands it down, and whether it is
/// a source itself.
type Judged = (PyValue, PyValue, PyValue, bool, bool);

/// The step of a path that goes into a row security policy.
pub const POLICY: &str = "policy";

/// The range table entry of an expression over the columns of the relation `oid` alone: a virtual
/// column's or a policy's.
fn own_entry(oid: &PyValue) -> Native {
    let relid = match oid {
        PyValue::Int(n) => Native::Int(n.decimal_unlimited().parse().unwrap_or_default()),
        PyValue::Bool(b) => Native::Bool(*b),
        _ => Native::None,
    };
    Native::Node(Arc::new(Node {
        tag: "RANGETBLENTRY".to_owned(),
        fields: vec![("relid".to_owned(), relid)],
    }))
}

/// The text by which a reply is looked up; no argument holds a NUL.
fn lookup(kind: &str, arguments: &[PyValue]) -> String {
    let arguments: Vec<String> = arguments.iter().map(py_str).collect();
    format!("{kind}\0{}", arguments.join("\0"))
}

struct Catalog<'a> {
    index: Vec<(String, Vec<PyValue>, Vec<Vec<PyValue>>)>,
    /// Where `index` holds a reply, by [`lookup`].
    places: HashMap<String, usize>,
    used: Vec<bool>,
    checkpoint: &'a dyn Fn() -> Result<(), Raised>,
    schemas: &'a [String],
    context: &'a [PyValue],
    checked_roles: Vec<PyValue>,
    paths: Vec<CatalogPath>,
    /// The relations that are open, each with the role that reads it, and whether a policy with a
    /// subquery holds for it: a policy may read its own table again through a view of another role,
    /// for whom no such policy holds.
    stack: Vec<(PyValue, PyValue, bool)>,
    /// The arrays whose order no reader can see.
    settled: Vec<Arc<Node>>,
    /// The relations of a query of which it may name one output twice.
    renamed: Vec<Arc<Node>>,
    /// Whether each parallel worker may compute for itself what is being walked.
    shared: bool,
    /// Whether what is being walked may filter a table with partitions.
    splits: bool,
    /// The column of the root itself that is being verified.
    column: Option<String>,
    /// What is being read.
    holder: Holder,
    /// The functions, operators, types and collations that are admitted already.
    known: BTreeSet<(&'static str, i128)>,
    /// The collations of values that a definition does not name itself.
    collations: Vec<PyValue>,
    refused: Option<Refused>,
    computes: bool,
    roots: Vec<RootReads>,
    /// What the relation that is being judged, and those below it, may answer otherwise.
    reads: RootReads,
    /// The relations that the definition reads that is being judged.
    below: Vec<Below>,
    /// The outputs of the view that is being judged that nobody reads.
    unread: Vec<i128>,
    /// Each relation that is judged, with the columns for which it is; `None` for all.
    judged: Vec<(Judged, Option<Named<String>>, RootReads)>,
    /// Whether the contract names the role that reads the root.
    named_role: bool,
    /// Whether the view that is being judged names the current user.
    asks_role: bool,
    /// Whether the next query is the one of an EXISTS.
    exists: bool,
    secured: Vec<RowSecurity>,
}

impl Catalog<'_> {
    fn find(&self, kind: &str, arguments: &[PyValue]) -> Option<usize> {
        let place = *self.places.get(&lookup(kind, arguments))?;
        let (known, given, _) = self.index.get(place)?;
        (known == kind && row_eq(given, arguments)).then_some(place)
    }

    fn rows(
        &mut self,
        kind: &str,
        arguments: &[PyValue],
    ) -> Result<Vec<Vec<PyValue>>, VerifyError> {
        let Some(i) = self.find(kind, arguments) else {
            return Err(ExecutionError::new("POSTGRES_SOURCE_MISSING_REPLY").into());
        };
        self.used[i] = true;
        Ok(self.index[i].2.clone())
    }

    fn one(
        &mut self,
        kind: &str,
        oid: &PyValue,
        width: usize,
    ) -> Result<Vec<PyValue>, VerifyError> {
        let mut record = self.rows(kind, std::slice::from_ref(oid))?;
        need(
            record.len() == 1
                && record[0].len() == width
                && matches!(record[0][0], PyValue::Int(_))
                && py_eq(&record[0][0], oid),
            "POSTGRES_SOURCE_CATALOG_IDENTITY",
        )?;
        Ok(record.swap_remove(0))
    }

    fn role(&mut self, oid: &PyValue, depth: i64) -> Result<(), VerifyError> {
        const LIMIT: &str = "POSTGRES_SOURCE_RESOURCE_LIMIT";
        need(depth <= MAX_DEPTH, LIMIT)?;
        if self.checked_roles.iter().any(|r| py_eq(r, oid)) {
            return Ok(());
        }
        need((self.checked_roles.len() as i64) < MAX_OBJECTS, LIMIT)?;
        self.checked_roles.push(oid.clone());
        let r = self.one("role", oid, 5)?;
        need(
            matches!(r[1], PyValue::Str(_)) && r[2..].iter().all(|v| matches!(v, PyValue::Bool(_))),
            NOT_QUALIFIED,
        )?;
        for membership in self.rows("members", std::slice::from_ref(oid))? {
            need(
                membership.len() == 6
                    && py_eq(&membership[1], oid)
                    && membership[..3].iter().all(|v| matches!(v, PyValue::Int(_)))
                    && membership[3..]
                        .iter()
                        .all(|v| matches!(v, PyValue::Bool(_))),
                NOT_QUALIFIED,
            )?;
            self.role(&membership[0], depth + 1)?;
        }
        Ok(())
    }

    /// An input or output function of a type of [`TYPE_PROFILE`], or the handler of the heap.
    fn proc(&mut self, oid: &PyValue, io: Option<(&str, usize, i64)>) -> Result<(), VerifyError> {
        let p = self.one("function", oid, 15)?;
        need(
            self.schemas.iter().any(|s| s == "pg_catalog"),
            "POSTGRES_ADBC_DEPLOYMENT_PREMISE_SCOPE",
        )?;
        need(
            is_str(&p[1], "pg_catalog")
                && is_str(&p[3], "internal")
                && matches!(p[5], PyValue::None)
                && is_bool(&p[9], false)
                && is_str(&p[10], "f")
                && is_bool(&p[11], false)
                && matches!(p[12], PyValue::None)
                && is_int(&p[13], 0)
                && is_bool(&p[14], false),
            "POSTGRES_SOURCE_CALLABLE_NOT_QUALIFIED",
        )?;
        if let Some((name, kind, tid)) = io {
            let PyValue::Str(args_text) = &p[6] else {
                return Err(VerifyError::Python("AttributeError"));
            };
            let mut args = Vec::new();
            for token in pyvalue::unicode::split_whitespace(args_text) {
                let n =
                    PyInt::parse(&token).map_err(|e| VerifyError::Value(ValueError(e.message)))?;
                args.push(n);
            }
            let is = |values: &[i64]| {
                args.len() == values.len()
                    && args.iter().zip(values).all(|(a, &v)| *a == PyInt::from(v))
            };
            let valid = match kind {
                0 => (is(&[2275]) || is(&[2275, 26, 23])) && is_int(&p[7], tid),
                1 => is(&[tid]) && is_int(&p[7], 2275),
                2 => (is(&[2281]) || is(&[2281, 26, 23])) && is_int(&p[7], tid),
                _ => is(&[tid]) && is_int(&p[7], 17),
            };
            need(
                is_str(&p[4], name)
                    && is_str(&p[2], name)
                    && (is_str(&p[8], "i") || is_str(&p[8], "s"))
                    && valid,
                "POSTGRES_SOURCE_TYPE_IO_NOT_QUALIFIED",
            )?;
        } else {
            need(
                is_str(&p[4], "heap_tableam_handler")
                    && is_str(&p[6], "2281")
                    && is_int(&p[7], 269)
                    && is_str(&p[2], "heap_tableam_handler")
                    && is_str(&p[8], "v"),
                NOT_QUALIFIED,
            )?;
        }
        Ok(())
    }

    /// The refusal of what the holder has, for the caller to raise.
    fn refuse(&mut self, of: Of, why: Reason) -> VerifyError {
        let holder = self.holder.clone();
        let refused = Refused { holder, of, why };
        let label = refused.label();
        self.refused = Some(refused);
        ExecutionError::new(label).into()
    }

    /// Compares the role that the contract names for the source `root` with the connection's: the
    /// route has found that `current_user` and `session_user` are both the user that it connects as.
    fn reader(&mut self, root: &(String, String), role: Option<&str>) -> Result<(), VerifyError> {
        self.named_role = role.is_some();
        let user = &self.context[2];
        let Some(role) = role.filter(|role| !is_str(user, role)) else {
            return Ok(());
        };
        let (role, other) = (word(role), word(&py_str(user)));
        let said = format!(
            "the contract says that {role} reads {}, but the connection's role is {other}: connect \
             as {role}, or write another contract",
            written(root)
        );
        Err(self.refuse(Of::Word(said), Reason::Role))
    }

    /// Records whose rows the attempt sees of `relation`.
    fn depends_on_role(
        &mut self,
        relation: &(String, String),
        policies_of: Option<String>,
        active: bool,
    ) {
        let row = RowSecurity {
            relation: relation.clone(),
            role: py_str(&self.context[2]),
            policies_of,
            active,
        };
        if !self.secured.contains(&row) {
            self.secured.push(row);
        }
    }

    /// Judges the policies that the server applies to the table `oid`, `relation`, which `role`
    /// reads, and gives `named` with the columns that they read: a virtual one is computed for them.
    fn policies(
        &mut self,
        oid: &PyValue,
        relation: &(String, String),
        role: &PyValue,
        path: &[PyValue],
        mut named: Option<Named<String>>,
    ) -> Result<Option<Named<String>>, VerifyError> {
        if !self.named_role {
            self.holder = Holder {
                relation: relation.clone(),
                ..Holder::default()
            };
            return Err(self.refuse(Of::Word(String::new()), Reason::Secured));
        }
        self.reads.secured = true;
        let both = [oid.clone(), role.clone()];
        let active = match &self.rows("row_security", &both)?[..] {
            [row] if matches!(row[..], [PyValue::Bool(_)]) => is_bool(&row[0], true),
            _ => return Err(ExecutionError::new(NOT_QUALIFIED).into()),
        };
        let owner = self.one("role", role, 5)?;
        self.depends_on_role(relation, Some(py_str(&owner[1])), active);
        if !active {
            return Ok(named);
        }
        let policies = self.rows("policies", &both)?;
        // PostgreSQL shows a row only where a permissive policy does.
        if !(policies.iter()).any(|policy| policy.get(2).is_some_and(|p| is_bool(p, true))) {
            self.holder = Holder {
                relation: relation.clone(),
                ..Holder::default()
            };
            return Err(self.refuse(Of::Word(word(&py_str(&owner[1]))), Reason::Shut));
        }
        let attributes = self.rows("attributes", std::slice::from_ref(oid))?;
        self.splits = !self.rows("children", std::slice::from_ref(oid))?.is_empty();
        for policy in policies {
            let [
                PyValue::Str(name),
                PyValue::Str(expression),
                PyValue::Bool(_),
                PyValue::Bool(checks),
            ] = &policy[..]
            else {
                return Err(ExecutionError::new(NOT_QUALIFIED).into());
            };
            // PostgreSQL counts a subquery of WITH CHECK too, whatever the statement does.
            if *checks && let Some((.., queries)) = self.stack.last_mut() {
                *queries = true;
            }
            let tree = parse_native(expression.as_str().unwrap_or_default())?;
            let (tree, relations, read) = policy_reads(&tree);
            let holder = Holder {
                relation: relation.clone(),
                policy: Some(name.as_str().unwrap_or_default().to_owned()),
                ..Holder::default()
            };
            let mut next = path.to_vec();
            next.extend([text(POLICY), policy[0].clone()]);
            let outer = replace(&mut self.holder, holder);
            let own = [vec![own_entry(oid)]];
            self.walk(&tree, &next, role, &own, &relations, Place::Once)?;
            self.holder = outer;
            name_only(&mut named, &by_name(&attributes, &read));
        }
        self.splits = true;
        // PostgreSQL asks for the relation alone (`fireRIRrules`).
        if let [open @ .., (_, _, true)] = &self.stack[..] {
            if open.iter().any(|(o, _, queries)| *queries && py_eq(o, oid)) {
                return Err(self.cycle(relation));
            }
            self.reads.asking.insert(py_str(oid));
        }
        Ok(named)
    }

    /// The refusal of a table whose policies read it again.
    fn cycle(&mut self, relation: &(String, String)) -> VerifyError {
        let said = format!(
            "the policies of {0} read {0} again, and PostgreSQL ends each query of it with \"infinite \
             recursion detected in policy\": let them read another table, or this one through a view of \
             an owner whom no policy with a subquery binds",
            written(relation)
        );
        self.refuse(Of::Word(said), Reason::Cycle)
    }

    fn form(&mut self, name: &str) -> VerifyError {
        self.refuse(Of::Word(name.to_owned()), Reason::Form)
    }

    /// Records what another scan of the holder's tables may answer otherwise.
    fn unsteady(&mut self, of: Of, place: Place) {
        let Some((PyValue::Int(relation), ..)) = self.stack.last() else {
            return;
        };
        // The array of a query is a subquery itself.
        let array = matches!(&of, Of::Word(word) if word == ARRAY_QUERY);
        let choice = Choice {
            relation: whole(relation).unwrap_or_default(),
            unsteady: (self.holder.clone(), of),
            copied: place == Place::Copied,
            twice: place == Place::Twice,
            split: place == Place::Split,
            shared: self.shared || array,
        };
        self.choice(choice);
    }

    fn is_settled(&self, node: &Arc<Node>) -> bool {
        self.settled.iter().any(|known| Arc::ptr_eq(known, node))
    }

    fn renamed(&self, node: &Arc<Node>) -> bool {
        self.renamed.iter().any(|known| Arc::ptr_eq(known, node))
    }

    fn choice(&mut self, choice: Choice) {
        let place = |c: &Choice| (c.relation, c.copied, c.twice, c.split);
        let same = |c: &Choice| place(c) == place(&choice);
        match self.reads.unsteady.iter_mut().find(|known| same(known)) {
            Some(known) => known.shared |= choice.shared,
            None => self.reads.unsteady.push(choice),
        }
    }

    fn later(&mut self, of: Of) {
        let holder = self.holder.clone();
        self.reads.later.get_or_insert((holder, of));
    }

    /// Adds what one read, by `below`, of a relation with the verdict `reads` may answer otherwise.
    fn read(&mut self, reads: RootReads, below: &Below) {
        for mut choice in reads.unsteady {
            choice.shared |= below.shared;
            choice.twice |= choice.copied && (below.renamed || below.place == Place::Doubled);
            match below.place {
                Place::Merged => {}
                Place::Once | Place::Condition | Place::Doubled => choice.copied = false,
                Place::Twice => choice.twice = true,
                Place::Split => (choice.copied, choice.split) = (false, true),
                Place::Copied => choice.copied = true,
            }
            self.choice(choice);
        }
        self.reads.parted |= reads.parted;
        self.reads.secured |= reads.secured;
        self.reads.asking.extend(reads.asking);
        if self.reads.later.is_none() {
            self.reads.later = reads.later;
        }
    }

    /// The function `at` of the row of the type `oid` that a cast from or to text calls: its input
    /// or its output. Each is the server's own where the type is admitted.
    fn converts(&mut self, oid: &PyValue, at: usize) -> Result<(), VerifyError> {
        let function = self.one("type", oid, 11)?.swap_remove(at);
        let p = self.one("function", &function, 15)?;
        if Function(&p).is_stable() {
            self.later(Of::object(Of::Function, &function));
        }
        Ok(())
    }

    /// A function that the holder calls, by name, by an operator or to sort: its catalog row.
    fn called(&mut self, oid: &PyValue) -> Result<Vec<PyValue>, VerifyError> {
        let p = self.one("function", oid, 15)?;
        let of = || Of::object(Of::Function, oid);
        let function = Function(&p);
        if let Some(why) = function.refused() {
            return Err(self.refuse(of(), why));
        }
        if function.is_other_series() {
            return Err(self.refuse(of(), Reason::Form));
        }
        self.computes |= function.computes();
        if function.is_stable() {
            self.later(of());
        }
        Ok(p)
    }

    fn operator(&mut self, oid: &PyValue) -> Result<Vec<PyValue>, VerifyError> {
        let op = self.one("operator", oid, 8)?;
        if !(is_own(oid) && is_str(&op[1], "pg_catalog") && is_bool(&op[7], false)) {
            return Err(self.refuse(Of::object(Of::Operator, oid), Reason::Foreign));
        }
        self.called(&op[6])?;
        Ok(op)
    }

    /// The type of a value that the holder reads or computes: PostgreSQL's own, an enum, or an array
    /// of one. A domain may call anything in its CHECK.
    fn value(&mut self, oid: &PyValue) -> Result<(), VerifyError> {
        if is_profiled(oid) {
            return self.typ(oid);
        }
        let t = self.one("type", oid, 11)?;
        if is_own_array(&t) {
            return self.value(&t[5]);
        }
        let own = is_own(oid) && is_str(&t[1], "pg_catalog") && is_bool(&t[10], false);
        let of = || Of::object(Of::Type, oid);
        // `to_json` and its like would call the cast to json that the user gave an enum, and the last
        // SELECT of a statement the one to text.
        if !own && !(is_str(&t[3], "e") && is_bool(&t[10], false)) {
            return Err(self.refuse(of(), Reason::Foreign));
        }
        if names_objects(oid) {
            return Err(self.refuse(of(), Reason::Server));
        }
        Ok(())
    }

    /// Admits each function, operator, type and collation that `n` holds, each once.
    fn objects(&mut self, n: &Node) -> Result<(), VerifyError> {
        for (kind, keys) in [
            ("function", FUNCTION_KEYS),
            ("operator", OPERATOR_KEYS),
            ("type", TYPE_KEYS),
            ("collation", COLLATION_KEYS),
        ] {
            for oid in named_oids(n, keys) {
                if self.known.contains(&(kind, oid)) {
                    continue;
                }
                let value = int(oid);
                match kind {
                    "function" => drop(self.called(&value)?),
                    "operator" => drop(self.operator(&value)?),
                    "type" => self.value(&value)?,
                    _ => self.collations.push(value),
                }
                self.known.insert((kind, oid));
            }
        }
        Ok(())
    }

    /// The type of a column that the statement itself reads, which a contract states.
    fn typ(&mut self, oid: &PyValue) -> Result<(), VerifyError> {
        let t = self.one("type", oid, 11)?;
        let profile = TYPE_PROFILE
            .iter()
            .find(|(k, _, _)| is_int(oid, *k) && matches!(oid, PyValue::Int(_)));
        let Some(&(tid, name, io)) = profile else {
            // Each enum type has the functions of `anyenum`, the server's own.
            if is_str(&t[3], "e") && is_bool(&t[10], false) {
                return Ok(());
            }
            return Err(ExecutionError::new("POSTGRES_SOURCE_TYPE_NOT_QUALIFIED").into());
        };
        // name's char element is storage, not a callable array source.
        need(
            is_str(&t[1], "pg_catalog")
                && is_str(&t[2], name)
                && is_str(&t[3], "b")
                && is_int(&t[4], 0)
                && (is_int(&t[5], 0) || is_int(&t[5], 18))
                && is_bool(&t[10], false),
            NOT_QUALIFIED,
        )?;
        for (kind, f) in t[6..10].iter().enumerate() {
            need(
                matches!(f, PyValue::Int(n) if !n.decimal_unlimited().starts_with('-') && *n != PyInt::from(0)),
                NOT_QUALIFIED,
            )?;
            self.proc(f, Some((io[kind], kind, tid)))?;
        }
        Ok(())
    }

    fn collation(&mut self, oid: &PyValue) -> Result<(), VerifyError> {
        if !truthy(oid) {
            return Ok(());
        }
        let c = self.one("collation", oid, 7)?;
        // A premise proves the name of a deterministic one; no declared name is another's.
        need(is_bool(&c[4], true), "POSTGRES_SOURCE_COLLATION_MISMATCH")?;
        need(
            is_str(&c[1], "pg_catalog") && is_bool(&c[6], false),
            "POSTGRES_SOURCE_COLLATION_NOT_QUALIFIED",
        )?;
        Ok(())
    }

    /// The collation of a COLLATE of the holder.
    fn collates(&mut self, oid: &PyValue) -> Result<(), VerifyError> {
        let c = self.one("collation", oid, 7)?;
        if is_str(&c[1], "pg_catalog") && is_bool(&c[6], false) {
            return self.collation(oid);
        }
        let name = written(&(py_str(&c[1]), py_str(&c[2])));
        Err(self.refuse(Of::Word(format!("the collation {name}")), Reason::Foreign))
    }

    /// Judges what the holder's definition holds, and leaves the relations that it reads in `below`.
    fn walk(
        &mut self,
        value: &Native,
        path: &[PyValue],
        permission_role: &PyValue,
        query_stack: &[Vec<Native>],
        relations: &[(Arc<Node>, Named<i128>)],
        place: Place,
    ) -> Result<(), VerifyError> {
        let n = match value {
            Native::List(items) => {
                for (i, child) in items.iter().enumerate() {
                    let mut next = path.to_vec();
                    next.push(int(i as i128));
                    self.walk(child, &next, permission_role, query_stack, relations, place)?;
                }
                return Ok(());
            }
            Native::Node(n) => n.clone(),
            _ => return Ok(()),
        };
        if !is_known(&n) {
            // The entry of JSON_TABLE and XMLTABLE.
            let table = n.get("tablefunc").is_ok();
            return Err(self.form(&form(if table { "TABLEFUNC" } else { &n.tag })));
        }
        let field = |key: &str| -> Result<&Native, VerifyError> {
            n.fields
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v)
                .ok_or(VerifyError::Python("KeyError"))
        };
        let holds = |key: &str| Ok::<_, VerifyError>(!matches!(field(key)?, Native::None));
        let mut stack: Vec<Vec<Native>> = query_stack.to_vec();
        // An output of the view itself that nobody reads is computed nowhere.
        let unread = query_stack.len() == 1
            && n.tag == "TARGETENTRY"
            && native_int(field("resno")?).is_some_and(|output| self.unread.contains(&output));
        let place = match (n.tag.as_str(), place) {
            ("TARGETENTRY", Place::Merged) if unread => Place::Once,
            ("QUERY", Place::Merged | Place::Doubled) if !merges(&n) => Place::Once,
            ("SUBLINK", Place::Merged) => Place::Copied,
            ("SUBLINK", Place::Doubled) => Place::Twice,
            ("SUBLINK", Place::Once) if self.splits && *field("subLinkType")? == Native::Int(0) => {
                Place::Split
            }
            (_, Place::Condition) if !joins_below(&n) => Place::Once,
            _ => place,
        };
        // Whether the relations and the WITH queries of a query stand beside others.
        let mut joined = false;
        match n.tag.as_str() {
            "QUERY" => {
                if native_truthy(field("hasForUpdate")?) || holds("rowMarks")? {
                    return Err(self.form("FOR UPDATE or FOR SHARE"));
                }
                if *field("commandType")? != Native::Int(1)
                    || native_truthy(field("hasModifyingCTE")?)
                {
                    return Err(self.form("a statement that changes data"));
                }
                need(
                    *field("resultRelation")? == Native::Int(0)
                        && *field("utilityStmt")? == Native::None
                        && native_false(field("hasRowSecurity")?)
                        && native_false(field("isReturn")?),
                    NOT_QUALIFIED,
                )?;
                for k in [
                    "mergeActionList",
                    "mergeJoinCondition",
                    "onConflict",
                    "returningList",
                    "withCheckOptions",
                ] {
                    need(!holds(k)?, NOT_QUALIFIED)?;
                }
                // An EXISTS asks whether there are rows, and not which.
                let asked = take(&mut self.exists);
                for (chosen, word) in [
                    (native_truthy(field("hasDistinctOn")?), "DISTINCT ON"),
                    (holds("limitCount")?, "LIMIT"),
                    (holds("limitOffset")?, "OFFSET"),
                ] {
                    if chosen && !asked {
                        self.unsteady(Of::Word(word.to_owned()), place);
                    }
                }
                let list = |v: &Native| -> Option<Vec<Native>> {
                    if !native_truthy(v) {
                        Some(Vec::new())
                    } else if let Native::List(items) = v {
                        Some(items.clone())
                    } else {
                        None
                    }
                };
                let (Some(table), Some(perms)) =
                    (list(field("rtable")?), list(field("rteperminfos")?))
                else {
                    return Err(ExecutionError::new(NOT_QUALIFIED).into());
                };
                stack.push(table.clone());
                let from = match field("jointree")? {
                    Native::Node(tree) => list(tree.get("fromlist")?).unwrap_or_default(),
                    _ => Vec::new(),
                };
                let join =
                    |item: &Native| matches!(item, Native::Node(n) if n.tag != "RANGETBLREF");
                joined = from.len() > 1 || from.iter().any(join);
                if [Place::Merged, Place::Once].contains(&place) {
                    self.renamed.extend(named_twice(&n, &table));
                }
                for entry in &table {
                    let Native::Node(entry) = entry else {
                        return Err(ExecutionError::new(NOT_QUALIFIED).into());
                    };
                    need(entry.tag == "RANGETBLENTRY", NOT_QUALIFIED)?;
                    if *entry.get("rtekind")? == Native::Int(0) {
                        let i = native_int(entry.get("perminfoindex")?);
                        let Some(i) = i.filter(|i| (1..=perms.len() as i128).contains(i)) else {
                            return Err(ExecutionError::new(NOT_QUALIFIED).into());
                        };
                        let Native::Node(info) = &perms[(i - 1) as usize] else {
                            return Err(ExecutionError::new(NOT_QUALIFIED).into());
                        };
                        let ok = info.tag == "RTEPERMISSIONINFO"
                            && info.get("relid")? == entry.get("relid")?
                            && native_is(info.get("inh")?, entry.get("inh")?)
                            && *info.get("requiredPerms")? == Native::Int(2)
                            && *info.get("checkAsUser")? == Native::Int(0);
                        need(ok, NOT_QUALIFIED)?;
                    }
                }
            }
            "RANGETBLENTRY" => {
                need(!holds("securityQuals")?, NOT_QUALIFIED)?;
                match native_int(field("rtekind")?) {
                    Some(0) => {
                        if holds("tablesample")? {
                            return Err(self.form("TABLESAMPLE"));
                        }
                        need(
                            *field("rellockmode")? == Native::Int(1)
                                && matches!(field("inh")?, Native::Bool(_)),
                            NOT_QUALIFIED,
                        )?;
                        let (relid, inh) = (to_py(field("relid")?), to_py(field("inh")?));
                        let attributes = self.rows("attributes", std::slice::from_ref(&relid))?;
                        let named = (relations.iter())
                            .find(|(entry, _)| Arc::ptr_eq(entry, &n))
                            .map(|(_, named)| by_name(&attributes, named));
                        self.below.push(Below {
                            holder: self.holder.clone(),
                            oid: relid,
                            inherit: inh,
                            path: path.to_vec(),
                            role: permission_role.clone(),
                            named,
                            inherited: false,
                            place,
                            shared: self.shared,
                            renamed: self.renamed(&n),
                        });
                    }
                    Some(1) => need(
                        matches!(field("subquery")?, Native::Node(q) if q.tag == "QUERY"),
                        NOT_QUALIFIED,
                    )?,
                    // A JOIN, functions, VALUES, a WITH query and what GROUP BY groups by.
                    Some(2 | 3 | 5 | 6 | 9) => {}
                    _ => return Err(ExecutionError::new(NOT_QUALIFIED).into()),
                }
            }
            "RANGETBLFUNCTION" => {
                // It casts the fields of a row to types that no rule here reads.
                if holds("funccolnames")? {
                    return Err(self.form("a function with a list of column definitions"));
                }
            }
            "RANGETBLREF" => need(
                !query_stack.is_empty()
                    && native_int(field("rtindex")?).is_some_and(|i| {
                        (1..=query_stack[query_stack.len() - 1].len() as i128).contains(&i)
                    }),
                NOT_QUALIFIED,
            )?,
            "VAR" => {
                let level = native_int(field("varlevelsup")?)
                    .filter(|l| (0..query_stack.len() as i128).contains(l));
                let Some(level) = level else {
                    return Err(ExecutionError::new(NOT_QUALIFIED).into());
                };
                let scope = &query_stack[query_stack.len() - 1 - level as usize];
                need(
                    native_int(field("varno")?)
                        .is_some_and(|v| (1..=scope.len() as i128).contains(&v)),
                    NOT_QUALIFIED,
                )?;
                match native_int(field("varattno")?) {
                    Some(0) => return Err(self.form("a row as a whole")),
                    Some(1..) => {}
                    _ => return Err(self.form("a system column such as ctid")),
                }
            }
            "OPEXPR" | "DISTINCTEXPR" | "NULLIFEXPR" | "SCALARARRAYOPEXPR" => {
                let op = self.operator(&to_py(field("opno")?))?;
                need(
                    py_eq(&op[6], &to_py(field("opfuncid")?))
                        && n.get("opretset").map_or(true, native_false),
                    NOT_QUALIFIED,
                )?;
                if n.tag == "SCALARARRAYOPEXPR"
                    && let Native::List(operands) = field("args")?
                    && let Some(array) = operands.last()
                {
                    elements(array, &mut self.settled);
                }
            }
            "FUNCEXPR" => {
                let p = self.called(&to_py(field("funcid")?))?;
                need(
                    matches!((&p[11], field("funcretset")?), (PyValue::Bool(a), Native::Bool(b)) if a == b),
                    NOT_QUALIFIED,
                )?;
            }
            "AGGREF" | "WINDOWFUNC" => {
                let window = n.tag == "WINDOWFUNC";
                let oid = to_py(field(if window { "winfnoid" } else { "aggfnoid" })?);
                let p = self.called(&oid)?;
                let called = Function(&p);
                let settled = sorts_itself(&n) || called.gathers() && self.is_settled(&n);
                if window || called.follows_order() && !settled {
                    self.unsteady(Of::object(Of::Function, &oid), place);
                }
            }
            "SQLVALUEFUNCTION" => match native_int(field("op")?) {
                // The time of the transaction, by its seven words.
                Some(0..=8) => self.later(Of::Word("the time of the transaction".to_owned())),
                // CURRENT_ROLE, CURRENT_USER and USER.
                Some(9..=11) if self.holder.policy.is_some() => {}
                Some(9..=11) => self.asks_role = true,
                other => {
                    let word = match other {
                        Some(12) => "session_user",
                        Some(13) => "current_catalog",
                        Some(14) => "current_schema",
                        _ => return Err(ExecutionError::new(NOT_QUALIFIED).into()),
                    };
                    return Err(self.refuse(Of::Word(word.to_owned()), Reason::Server));
                }
            },
            "SETOPERATIONSTMT" => need(
                native_int(field("op")?).is_some_and(|op| (1..=3).contains(&op))
                    && matches!(field("all")?, Native::Bool(_)),
                NOT_QUALIFIED,
            )?,
            "SUBLINK" => match native_int(field("subLinkType")?) {
                Some(0) => self.exists = true,
                // ALL, ANY, a comparison of rows and a scalar query.
                Some(1..=4) => {}
                Some(6) if self.is_settled(&n) => {}
                Some(6) => self.unsteady(Of::Word(ARRAY_QUERY.to_owned()), place),
                _ => return Err(ExecutionError::new(NOT_QUALIFIED).into()),
            },
            // The value that the query of an ANY or an ALL gives.
            "PARAM" => need(*field("paramkind")? == Native::Int(2), NOT_QUALIFIED)?,
            "COERCEVIAIO" => {
                // Its text follows xmloption.
                if *field("resulttype")? == Native::Int(142) {
                    return Err(self.form("a cast to xml"));
                }
                self.computes = true;
            }
            "COLLATEEXPR" => self.collates(&to_py(field("collOid")?))?,
            "SUBSCRIPTINGREF" => need(!holds("refassgnexpr")?, NOT_QUALIFIED)?,
            "BOOLEXPR" => {
                let op = field("boolop")?;
                need(
                    ["and", "or", "not"]
                        .iter()
                        .any(|b| *op == Native::Str((*b).to_owned())),
                    NOT_QUALIFIED,
                )?;
            }
            "RTEPERMISSIONINFO" => {
                let b = Native::List(vec![Native::Str("b".to_owned())]);
                need(
                    *field("requiredPerms")? == Native::Int(2)
                        && *field("checkAsUser")? == Native::Int(0)
                        && *field("insertedCols")? == b
                        && *field("updatedCols")? == b,
                    NOT_QUALIFIED,
                )?;
            }
            "CONST" => {
                let isnull = field("constisnull")?;
                need(
                    matches!(isnull, Native::Bool(_))
                        && matches!(field("constbyval")?, Native::Bool(_)),
                    NOT_QUALIFIED,
                )?;
                let datum = field("constvalue")?;
                need(
                    if native_truthy(isnull) {
                        matches!(datum, Native::None)
                    } else {
                        matches!(datum, Native::List(d) if d.len() == 3 && d[0] == Native::Str("datum".to_owned()))
                    },
                    NOT_QUALIFIED,
                )?;
                if let Native::List(datum) = datum
                    && let Some(Native::List(bytes)) = datum.last()
                {
                    let bytes: Vec<i128> = bytes.iter().filter_map(native_int).collect();
                    let named = to_py(field("consttype")?);
                    match search_name(&named, &bytes) {
                        Some(true) => return self.one("type", &named, 11).map(drop),
                        Some(false) => {
                            let named = "a text search configuration or dictionary of yours";
                            return Err(self.refuse(Of::Word(named.to_owned()), Reason::Foreign));
                        }
                        None => {}
                    }
                }
            }
            _ => {}
        }
        if n.tag == "SUBLINK"
            && self.holder.policy.is_some()
            && let Some((.., queries)) = self.stack.last_mut()
        {
            *queries = true;
        }
        self.objects(&n)?;
        let renamed = self.renamed(&n);
        // The condition of an outer JOIN keeps its subqueries.
        let inner = n.tag == "FROMEXPR" || n.get("jointype") == Ok(&Native::Int(0));
        for (key, child) in &n.fields {
            let mut next = path.to_vec();
            next.push(text(key));
            // A condition moves up with its query, and no place names it.
            let place = match place {
                Place::Merged if key == "jointree" => Place::Once,
                Place::Once if key == "quals" && inner => Place::Condition,
                Place::Doubled if key == "jointree" => Place::Once,
                Place::Merged | Place::Once
                    if ["subquery", "ctequery"].contains(&key.as_str()) && renamed =>
                {
                    Place::Doubled
                }
                place => place,
            };
            let outer = self.shared;
            self.shared |= match key.as_str() {
                "subselect" => true,
                "rtable" => joined,
                "cteList" => joined || native_truthy(field("hasSubLinks")?),
                _ => false,
            };
            self.walk(child, &next, permission_role, &stack, relations, place)?;
            self.shared = outer;
        }
        if n.tag == "COERCEVIAIO" {
            self.converts(&to_py(field("resulttype")?), 6)?;
            match type_of(field("arg")?) {
                Some(oid) => self.converts(&oid, 7)?,
                None => self.later(Of::Word("a cast".to_owned())),
            }
        }
        Ok(())
    }

    /// The second witness: the objects of the user that PostgreSQL recorded for the query of the view
    /// `oid`, however the tree names them.
    fn depends(&mut self, oid: &PyValue) -> Result<(), VerifyError> {
        for row in self.rows("depends", std::slice::from_ref(oid))? {
            let [class, object] = &row[..] else {
                return Err(ExecutionError::new(NOT_QUALIFIED).into());
            };
            let of = match class {
                class if is_str(class, "pg_type") => {
                    self.value(object)?;
                    continue;
                }
                class if is_str(class, "pg_collation") => {
                    self.collations.push(object.clone());
                    continue;
                }
                class if is_str(class, "pg_operator") => Of::object(Of::Operator, object),
                _ => Of::object(Of::Function, object),
            };
            return Err(self.refuse(of, Reason::Foreign));
        }
        Ok(())
    }

    /// Judges the relation that `below` names, and each one below it, once for the columns that are
    /// named of it, and adds what one read of it may answer otherwise.
    fn visit(&mut self, below: Below) -> Result<(), VerifyError> {
        (self.checkpoint)().map_err(VerifyError::Ended)?;
        let Below {
            oid, inherit, role, ..
        } = &below;
        let own = self.stack.is_empty();
        let same = |((o, i, r, inherited, source), _, reads): &&(Judged, _, RootReads)| {
            py_eq(o, oid)
                && py_eq(i, inherit)
                && py_eq(r, role)
                && (*inherited, *source) == (below.inherited, own)
                // Each source needs the premise itself.
                && (self.named_role || !reads.secured)
        };
        // The last verdict holds for the columns of each earlier one too.
        let known = self.judged.iter().rev().find(same);
        let mut named = below.named.clone();
        if let Some((_, known, reads)) = known {
            match (&mut named, known) {
                (Some(named), Some(known)) => join_named(named, known),
                (named, _) => *named = None,
            }
            if named == *known {
                let reads = reads.clone();
                // It may come from a place where the policies above were not open.
                let again = |(o, _, queries): &&(PyValue, PyValue, bool)| {
                    *queries && reads.asking.contains(&py_str(o))
                };
                if let Some((table, ..)) = self.stack.iter().find(again).cloned() {
                    let r = self.one("relation", &table, 13)?;
                    return Err(self.cycle(&(py_str(&r[1]), py_str(&r[2]))));
                }
                self.read(reads, &below);
                return Ok(());
            }
        }
        need(
            self.stack.len() as i64 <= MAX_DEPTH,
            "POSTGRES_SOURCE_CYCLE_OR_DEPTH",
        )?;
        // The policies of a partition or a child do not hold for a query of its parent.
        let open = |(o, r, _): &(PyValue, PyValue, bool)| py_eq(o, oid) && py_eq(r, role);
        if !below.inherited && self.stack.iter().any(open) {
            let r = self.one("relation", oid, 13)?;
            need(is_bool(&r[6], true), "POSTGRES_SOURCE_CYCLE_OR_DEPTH")?;
            return Err(self.cycle(&(py_str(&r[1]), py_str(&r[2]))));
        }
        self.stack.push((oid.clone(), role.clone(), false));
        let outer = take(&mut self.reads);
        self.judge(&below, named.as_ref(), own)?;
        let reads = replace(&mut self.reads, outer);
        self.stack.pop();
        let judged = (
            oid.clone(),
            inherit.clone(),
            role.clone(),
            below.inherited,
            own,
        );
        self.judged.push((judged, named, reads.clone()));
        self.read(reads, &below);
        Ok(())
    }

    /// Judges one relation of whose columns `named` are named, and then those below it. `own` says
    /// that it is a source itself.
    fn judge(
        &mut self,
        below: &Below,
        named: Option<&Named<String>>,
        own: bool,
    ) -> Result<(), VerifyError> {
        let Below {
            oid,
            inherit,
            path,
            role: permission_role,
            inherited,
            ..
        } = below;
        let r = self.one("relation", oid, 13)?;
        if !self.schemas.iter().any(|s| is_str(&r[1], s)) {
            let relation = (py_str(&r[1]), py_str(&r[2]));
            let reader = if *inherited {
                written(&below.holder.relation)
            } else {
                below.holder.to_string()
            };
            let said = format!(
                "{reader} reads {}, whose schema the premise does not name: add {:?} to its `schemas`",
                written(&relation),
                relation.0
            );
            return Err(self.refuse(Of::Word(said), Reason::Scope));
        }
        need(
            ["r", "p", "v", "m"].iter().any(|k| is_str(&r[3], k))
                && (is_str(&r[4], "p") || is_str(&r[4], "u"))
                && is_bool(&r[12], false),
            NOT_QUALIFIED,
        )?;
        let secured = is_bool(&r[6], true);
        need(
            matches!((&r[6], &r[7]), (PyValue::Bool(_), PyValue::Bool(_)))
                && (!secured || is_str(&r[3], "r") || is_str(&r[3], "p")),
            NOT_QUALIFIED,
        )?;
        self.role(&r[5], 0)?;
        let none_am =
            || is_int(&r[9], 0) && matches!(r[10], PyValue::None) && matches!(r[11], PyValue::None);
        let stored = is_str(&r[3], "m");
        if stored || is_str(&r[3], "r") || (is_str(&r[3], "p") && truthy(&r[9])) {
            need(is_str(&r[10], "heap"), NOT_QUALIFIED)?;
            self.proc(&r[11], None)?;
        } else {
            need(none_am(), NOT_QUALIFIED)?;
        }
        let relation = (py_str(&r[1]), py_str(&r[2]));
        if stored {
            let populated = self.rows("populated", std::slice::from_ref(oid))?;
            if !matches!(&populated[..], [row] if matches!(row[..], [PyValue::Bool(true)])) {
                self.holder.relation = relation;
                return Err(self.refuse(Of::object(Of::Relation, oid), Reason::Empty));
            }
        }
        // A query of a partitioned table or of a parent applies its policies alone, never a child's.
        let reads = if secured && !inherited {
            self.policies(oid, &relation, permission_role, path, named.cloned())?
        } else {
            named.cloned()
        };
        let named = reads.as_ref();
        let session = self.context[4].clone();
        let view = is_str(&r[3], "v");
        let child_role = if view {
            let options = match &r[8] {
                PyValue::None => "",
                PyValue::Str(s) => s.as_str().unwrap_or_default(),
                _ => return Err(VerifyError::Python("AttributeError")),
            };
            match reads_as_caller(options) {
                Some(true) => session.clone(),
                Some(false) => r[5].clone(),
                None => return Err(ExecutionError::new(NOT_QUALIFIED).into()),
            }
        } else {
            permission_role.clone()
        };
        let attributes = self.rows("attributes", std::slice::from_ref(oid))?;
        let checked = |a: &&Vec<PyValue>| is_checked(a, named);
        self.paths.push((
            path.clone(),
            oid.clone(),
            inherit.clone(),
            permission_role.clone(),
            child_role.clone(),
            session,
            (attributes.iter().filter(checked))
                .filter_map(|a| a.get(1).map(py_str))
                .collect(),
        ));
        let mut numbers: Vec<&PyValue> = Vec::new();
        for a in &attributes {
            let first = at(a, 0)?;
            if !numbers.iter().any(|x| py_eq(x, first)) {
                numbers.push(first);
            }
        }
        need(
            !attributes.is_empty() && numbers.len() == attributes.len(),
            NOT_QUALIFIED,
        )?;
        let mut given = None;
        for a in &attributes {
            need(
                a.len() == 6 && ["", "s", "v"].iter().any(|k| is_str(&a[4], k)),
                NOT_QUALIFIED,
            )?;
            if !is_checked(a, named) {
                continue;
            }
            self.column = own.then(|| py_str(&a[1]));
            let stated = |named: &Named<String>| named.get(&py_str(&a[1])) == Some(&true);
            if own && named.is_none_or(stated) {
                self.typ(&a[2])?;
            } else {
                self.value(&a[2])?;
            }
            match self.collation(&a[3]) {
                // The COLLATE or the column below that gives it says why.
                Err(error) if view => drop(given.get_or_insert((self.column.clone(), error))),
                judged => judged?,
            }
            if is_str(&a[4], "v") {
                let PyValue::Str(expression) = &a[5] else {
                    return Err(ExecutionError::new(NOT_QUALIFIED).into());
                };
                let tree = parse_native(expression.as_str().unwrap_or_default())?;
                let mut next = path.clone();
                next.extend([text("generated"), a[0].clone()]);
                let holder = Holder {
                    relation: relation.clone(),
                    column: Some(py_str(&a[1])),
                    policy: None,
                };
                let outer = replace(&mut self.holder, holder);
                let own = [vec![own_entry(oid)]];
                self.walk(&tree, &next, &child_role, &own, &[], Place::Once)?;
                self.holder = outer;
            } else {
                need(matches!(a[5], PyValue::None), NOT_QUALIFIED)?;
            }
        }
        self.column = None;
        let children = self.rows("children", std::slice::from_ref(oid))?;
        need(
            children
                .iter()
                .all(|c| c.len() == 3 && is_bool(&c[2], false)),
            NOT_QUALIFIED,
        )?;
        if truthy(inherit) {
            self.reads.parted |= !children.is_empty();
            for (i, c) in children.iter().enumerate() {
                let mut next = path.clone();
                next.extend([text("inherit"), int(i as i128)]);
                self.below.push(Below {
                    holder: Holder {
                        relation: relation.clone(),
                        ..Holder::default()
                    },
                    oid: c[0].clone(),
                    inherit: PyValue::Bool(true),
                    path: next,
                    role: child_role.clone(),
                    named: named.cloned(),
                    inherited: true,
                    place: Place::Merged,
                    shared: false,
                    renamed: false,
                });
            }
        }
        if stored {
            // Its rows are those of the last REFRESH, whatever its query calls.
            return self.descend();
        }
        let rules = self.rows("rewrite", std::slice::from_ref(oid))?;
        if view {
            need(
                rules.len() == 1
                    && rules[0].len() >= 5
                    && is_str(&rules[0][1], "_RETURN")
                    && is_str(&rules[0][2], "1")
                    && py_eq(&rules[0][3], &PyValue::Bool(true))
                    && is_str(&rules[0][4], "<>"),
                NOT_QUALIFIED,
            )?;
            let action = at(&rules[0], 5)?;
            let PyValue::Str(action) = action else {
                return Err(ExecutionError::new("POSTGRES_SOURCE_RESOURCE_LIMIT").into());
            };
            let tree = parse_native(action.as_str().unwrap_or_default())?;
            let read = outputs_read(&attributes, named);
            let (tree, relations) = view_reads(&tree, &read);
            let outputs = (attributes.iter()).filter_map(|a| match a.first() {
                Some(PyValue::Int(output)) => whole(output).map(i128::from),
                _ => None,
            });
            self.unread = outputs.filter(|output| !read(*output)).collect();
            let mut next = path.clone();
            next.push(text("view"));
            let holder = Holder {
                relation: relation.clone(),
                ..Holder::default()
            };
            let outer = replace(&mut self.holder, holder);
            self.walk(&tree, &next, &child_role, &[], &relations, Place::Merged)?;
            self.unread.clear();
            self.depends(oid)?;
            self.holder = outer;
        } else {
            need(rules.is_empty(), NOT_QUALIFIED)?;
        }
        let asks_role = take(&mut self.asks_role);
        let below = self.descend();
        if asks_role {
            self.depends_on_role(&relation, None, true);
        }
        let Some((column, error)) = given else {
            return below;
        };
        if below.as_ref().err().is_none_or(|below| *below == error) {
            self.column = column;
        }
        below.and(Err(error))
    }

    /// Judges the relations in `below`.
    fn descend(&mut self) -> Result<(), VerifyError> {
        for below in take(&mut self.below) {
            self.visit(below)?;
        }
        Ok(())
    }
}
