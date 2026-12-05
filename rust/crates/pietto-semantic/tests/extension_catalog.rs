//! The `semantic.extension_catalog*` and `semantic.extension_signature_requirements` ports
//! against the oracle:
//!
//! ```text
//! PIETTO_SEM3_EXTENSION=<tools/sem3/dump_extension_catalog.py OUT.jsonl> \
//!     cargo test -p pietto-semantic --test extension_catalog -- --include-ignored
//! ```
//!
//! Each line is `{"t", "in", "out"}`; this rebuilds `out` from `in` with the Rust port (specs
//! are built left to right, as Python evaluates the nested constructor calls) and compares the
//! two documents (`json.dumps` bytes).

use std::collections::HashMap;
use std::sync::Arc;

use pietto_semantic::semantic::capability_facts::{CapabilityDomain, CapabilityKey};
use pietto_semantic::semantic::capability_profiles::{
    CapabilityRequirementCollection, CapabilityRequirementCollectionIdentity,
    CapabilityRequirementOccurrence,
};
use pietto_semantic::semantic::extension_catalog::{self as ec, _ExtensionCatalogEntry as Entry};
use pietto_semantic::semantic::extension_catalog_pg_trgm::PG_TRGM_V16_POSTGRESQL18_CATALOG;
use pietto_semantic::semantic::extension_catalog_pgvector::PGVECTOR_V086_POSTGRESQL18_CATALOG;
use pietto_semantic::semantic::extension_signature_requirements as esr;
use pietto_semantic::semantic::generic_compatibility::LogicalTypeIdentity;
use pietto_semantic::semantic::model::TypeKind;
use pyvalue::json::{DumpsOptions, Key, Value, dumps};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyError, PyInt, PyStr};

type R<T> = Result<T, PyError>;

// --- JSON helpers -----------------------------------------------------------------------------

fn field<'a>(v: &'a Value, name: &str) -> &'a Value {
    let Value::Object(pairs) = v else {
        panic!("not an object")
    };
    &pairs
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(name)))
        .expect(name)
        .1
}
fn text(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::Str(s) => Some(s.as_str().expect("utf-8").to_owned()),
        _ => panic!("not a str: {v:?}"),
    }
}
fn txt(v: &Value) -> String {
    text(v).expect("str")
}
fn list(v: &Value) -> &[Value] {
    let Value::Array(items) = v else {
        panic!("not a list: {v:?}")
    };
    items
}
fn to_i64(v: &Value) -> i64 {
    let Value::Int(i) = v else {
        panic!("not an int")
    };
    i.decimal_unlimited().parse().expect("i64")
}
fn opt_i64(v: &Value) -> Option<i64> {
    (!matches!(v, Value::Null)).then(|| to_i64(v))
}
fn to_bool(v: &Value) -> bool {
    let Value::Bool(b) = v else {
        panic!("not a bool")
    };
    *b
}
fn s(v: &str) -> Value {
    Value::Str(PyStr::from(v))
}
fn int(i: i64) -> Value {
    Value::Int(PyInt::from(i))
}
fn opt_int(i: Option<i64>) -> Value {
    i.map_or(Value::Null, int)
}
fn arr(items: Vec<Value>) -> Value {
    Value::Array(items)
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn json(v: &Value) -> String {
    let text = dumps(v, &DumpsOptions::default()).expect("dumps");
    text.as_str().expect("ascii").to_owned()
}
fn error(e: PyError) -> Value {
    arr(vec![s("error"), s(&e.message)])
}

/// A `StrEnum` member by value.
fn en<E: Copy>(all: &[E], value: fn(E) -> &'static str, v: &Value) -> E {
    let wanted = txt(v);
    *all.iter()
        .find(|e| value(**e) == wanted)
        .expect("enum value")
}
macro_rules! en {
    ($ty:ty, $v:expr) => {
        en(<$ty>::ALL, <$ty>::value, $v)
    };
}

fn tag(v: &Value) -> (String, &[Value]) {
    let items = list(v);
    (txt(&items[0]), &items[1..])
}
fn opt<T>(v: &Value, build: fn(&Value) -> R<T>) -> R<Option<T>> {
    if matches!(v, Value::Null) {
        Ok(None)
    } else {
        build(v).map(Some)
    }
}
fn each<T>(v: &Value, build: fn(&Value) -> R<T>) -> R<Vec<T>> {
    list(v).iter().map(build).collect()
}
fn reasons(v: &Value) -> Vec<ec::ExtensionCatalogUnmodeledReason> {
    list(v)
        .iter()
        .map(|r| en!(ec::ExtensionCatalogUnmodeledReason, r))
        .collect()
}
fn ints(v: &Value) -> Vec<i64> {
    list(v).iter().map(to_i64).collect()
}

// --- spec builders (mirror `build` in the dump tool) -----------------------------------------

fn logical(v: &Value) -> R<Arc<LogicalTypeIdentity>> {
    let (_, a) = tag(v);
    LogicalTypeIdentity::new(&txt(&a[0]), en!(TypeKind, &a[1]))
}
fn reference(v: &Value) -> R<Arc<ec::ExtensionCatalogTypeReference>> {
    let (_, a) = tag(v);
    let kind = en!(ec::ExtensionCatalogTypeReferenceKind, &a[0]);
    let logical = opt(&a[1], logical)?;
    let (physical, extension) = (text(&a[2]), text(&a[3]));
    ec::ExtensionCatalogTypeReference::new(kind, logical, physical.as_deref(), extension.as_deref())
        .map(Arc::new)
}
fn type_use(v: &Value) -> R<Arc<ec::ExtensionCatalogDeclarationTypeUse>> {
    let (_, a) = tag(v);
    let kind = en!(ec::ExtensionCatalogDeclarationTypeUseKind, &a[0]);
    let exact = opt(&a[1], reference)?;
    let spelling = text(&a[2]);
    ec::ExtensionCatalogDeclarationTypeUse::new(kind, exact, spelling.as_deref(), reasons(&a[3]))
        .map(Arc::new)
}
fn evidence(v: &Value) -> R<Arc<ec::ExtensionCatalogEntryEvidence>> {
    let (t, a) = tag(v);
    if t == "mut" {
        let mut inner = (*evidence(&a[0])?).clone();
        match txt(&a[1]).as_str() {
            "source_positions" => inner.source_positions = ints(&a[2]),
            "matchability" => inner.matchability = en!(ec::ExtensionCatalogMatchability, &a[2]),
            "unmodeled_reasons" => inner.unmodeled_reasons = reasons(&a[2]),
            other => panic!("mut {other}"),
        }
        return Ok(Arc::new(inner));
    }
    ec::ExtensionCatalogEntryEvidence::new(
        en!(ec::ExtensionCatalogMatchability, &a[0]),
        en!(ec::ExtensionCatalogExposure, &a[1]),
        reasons(&a[2]),
        ints(&a[3]),
    )
    .map(Arc::new)
}
fn callable_identity(v: &Value) -> R<Arc<ec::PostgreSQLCallableIdentity>> {
    let (_, a) = tag(v);
    let inputs = each(&a[1], reference)?;
    ec::PostgreSQLCallableIdentity::new(&txt(&a[0]), inputs).map(Arc::new)
}
fn operator_identity(v: &Value) -> R<Arc<ec::PostgreSQLOperatorIdentity>> {
    let (_, a) = tag(v);
    let arity = en!(ec::PostgreSQLOperatorArity, &a[1]);
    let operands = each(&a[2], reference)?;
    ec::PostgreSQLOperatorIdentity::new(&txt(&a[0]), arity, operands).map(Arc::new)
}
fn cast_identity(v: &Value) -> R<Arc<ec::PostgreSQLCastIdentity>> {
    let (_, a) = tag(v);
    let source = reference(&a[0])?;
    ec::PostgreSQLCastIdentity::new(source, reference(&a[1])?).map(Arc::new)
}
fn declaration(v: &Value) -> R<Arc<ec::PostgreSQLCallableDeclaration>> {
    let (_, a) = tag(v);
    let inputs = each(&a[1], type_use)?;
    let identity = opt(&a[2], callable_identity)?;
    ec::PostgreSQLCallableDeclaration::new(&txt(&a[0]), inputs, identity).map(Arc::new)
}
fn entry(v: &Value) -> R<Entry> {
    let (t, a) = tag(v);
    Ok(match t.as_str() {
        "native" => {
            let identity = reference(&a[0])?;
            let mapping = opt(&a[1], reference)?;
            let ev = evidence(&a[2])?;
            Entry::ExtensionNativeTypeCatalogEntry(Arc::new(
                ec::ExtensionNativeTypeCatalogEntry::new(identity, mapping, ev)?,
            ))
        }
        "fn" => {
            let decl = declaration(&a[0])?;
            let result = type_use(&a[1])?;
            let ev = evidence(&a[9])?;
            Entry::ExtensionScalarFunctionCatalogEntry(Arc::new(
                ec::ExtensionScalarFunctionCatalogEntry::new(
                    decl,
                    result,
                    en!(ec::PostgreSQLNullCallBehavior, &a[2]),
                    en!(ec::PostgreSQLVolatility, &a[3]),
                    en!(ec::PostgreSQLParallelSafety, &a[4]),
                    to_bool(&a[5]),
                    to_bool(&a[6]),
                    to_bool(&a[7]),
                    to_bool(&a[8]),
                    ev,
                )?,
            ))
        }
        "agg" => {
            let decl = declaration(&a[1])?;
            let result = type_use(&a[2])?;
            let ev = evidence(&a[6])?;
            Entry::ExtensionAggregateCatalogEntry(Arc::new(
                ec::ExtensionAggregateCatalogEntry::new(
                    en!(ec::PostgreSQLAggregateKind, &a[0]),
                    decl,
                    result,
                    en!(ec::PostgreSQLParallelSafety, &a[3]),
                    to_bool(&a[4]),
                    to_bool(&a[5]),
                    ev,
                )?,
            ))
        }
        "op" => {
            let operands = each(&a[2], type_use)?;
            let identity = opt(&a[3], operator_identity)?;
            let result = type_use(&a[4])?;
            let ev = evidence(&a[5])?;
            Entry::ExtensionOperatorCatalogEntry(Arc::new(ec::ExtensionOperatorCatalogEntry::new(
                &txt(&a[0]),
                en!(ec::PostgreSQLOperatorArity, &a[1]),
                operands,
                identity,
                result,
                ev,
            )?))
        }
        "cast" => {
            let source = type_use(&a[0])?;
            let target = type_use(&a[1])?;
            let identity = opt(&a[2], cast_identity)?;
            let ev = evidence(&a[5])?;
            Entry::ExtensionCastCatalogEntry(Arc::new(ec::ExtensionCastCatalogEntry::new(
                source,
                target,
                identity,
                en!(ec::PostgreSQLCastContext, &a[3]),
                en!(ec::PostgreSQLCastMethod, &a[4]),
                ev,
            )?))
        }
        other => panic!("entry {other}"),
    })
}
fn lookup_identity(v: &Value) -> R<ec::_ExtensionCatalogLookupIdentity> {
    use ec::_ExtensionCatalogLookupIdentity as I;
    Ok(match tag(v).0.as_str() {
        "ref" => I::ExtensionCatalogTypeReference(reference(v)?),
        "cid" => I::PostgreSQLCallableIdentity(callable_identity(v)?),
        "oid" => I::PostgreSQLOperatorIdentity(operator_identity(v)?),
        "castid" => I::PostgreSQLCastIdentity(cast_identity(v)?),
        other => panic!("identity {other}"),
    })
}
fn scope(v: &Value) -> R<Arc<ec::ExtensionCatalogLookupScope>> {
    let (_, a) = tag(v);
    let identity = lookup_identity(&a[1])?;
    ec::ExtensionCatalogLookupScope::new(en!(ec::ExtensionCatalogEntryFamily, &a[0]), identity)
        .map(Arc::new)
}
fn claim(v: &Value) -> R<Arc<ec::ExtensionCatalogCompletenessClaim>> {
    let (_, a) = tag(v);
    let scope = scope(&a[0])?;
    let kind = en!(ec::ExtensionCatalogCompletenessClaimKind, &a[1]);
    ec::ExtensionCatalogCompletenessClaim::new(scope, kind, ints(&a[2])).map(Arc::new)
}
fn failure(v: &Value) -> R<Arc<ec::ExtensionCatalogStructuralFailure>> {
    let (_, a) = tag(v);
    let kind = en!(ec::ExtensionCatalogStructuralFailureKind, &a[0]);
    ec::ExtensionCatalogStructuralFailure::new(kind, opt_i64(&a[1]), opt_i64(&a[2])).map(Arc::new)
}
fn identity(v: &Value) -> R<Arc<ec::ExtensionCatalogIdentity>> {
    let (_, a) = tag(v);
    ec::ExtensionCatalogIdentity::new(&txt(&a[0]), &txt(&a[1])).map(Arc::new)
}
fn catalog_reference(v: &Value) -> R<Arc<ec::ExtensionCatalogReference>> {
    let (_, a) = tag(v);
    let identity = identity(&a[0])?;
    ec::ExtensionCatalogReference::new(identity, &txt(&a[1])).map(Arc::new)
}
fn target(v: &Value) -> R<Arc<ec::ExtensionCatalogTarget>> {
    let (_, a) = tag(v);
    let a: Vec<String> = a.iter().map(txt).collect();
    ec::ExtensionCatalogTarget::new(&a[0], &a[1], &a[2], &a[3]).map(Arc::new)
}
fn provenance(v: &Value) -> R<Arc<ec::ExtensionCatalogSourceProvenance>> {
    let (_, a) = tag(v);
    let a: Vec<String> = a.iter().map(txt).collect();
    ec::ExtensionCatalogSourceProvenance::new(&a[0], &a[1], &a[2], &a[3]).map(Arc::new)
}
fn occurrence(v: &Value) -> R<Arc<ec::ExtensionCatalogSourceOccurrence>> {
    let (_, a) = tag(v);
    let owner = catalog_reference(&a[0])?;
    let provenance = provenance(&a[2])?;
    ec::ExtensionCatalogSourceOccurrence::new(owner, to_i64(&a[1]), provenance).map(Arc::new)
}
fn metadata(v: &Value) -> R<Arc<ec::ExtensionCatalogMetadata>> {
    let (t, a) = tag(v);
    if t == "mut" {
        let mut inner = (*metadata(&a[0])?).clone();
        assert_eq!(txt(&a[1]), "source_occurrences");
        inner.source_occurrences = each(&a[2], occurrence)?;
        return Ok(Arc::new(inner));
    }
    let catalog = catalog_reference(&a[0])?;
    let target = target(&a[1])?;
    let occurrences = each(&a[2], occurrence)?;
    ec::ExtensionCatalogMetadata::new(
        ec::ExtensionCatalogSchemaVersion::ExtensionCatalogV1,
        catalog,
        target,
        occurrences,
    )
    .map(Arc::new)
}

// --- cases ------------------------------------------------------------------------------------

fn encoded<T: ec::CatalogPure>(built: R<T>) -> Value {
    match built {
        Ok(value) => arr(vec![s("ok"), s(&hex(&ec::_encode_catalog_value(&value)))]),
        Err(e) => error(e),
    }
}

fn ctor_case(spec: &Value) -> Value {
    match tag(spec).0.as_str() {
        "ref" => encoded(reference(spec)),
        "use" => encoded(type_use(spec)),
        "ev" => encoded(evidence(spec)),
        "cid" => encoded(callable_identity(spec)),
        "oid" => encoded(operator_identity(spec)),
        "castid" => encoded(cast_identity(spec)),
        "decl" => encoded(declaration(spec)),
        "native" | "fn" | "agg" | "op" | "cast" => encoded(entry(spec)),
        "scope" => encoded(scope(spec)),
        "claim" => encoded(claim(spec)),
        "fail" => encoded(failure(spec)),
        "ident" => encoded(identity(spec)),
        "catref" => encoded(catalog_reference(spec)),
        "target" => encoded(target(spec)),
        "prov" => encoded(provenance(spec)),
        "occ" => encoded(occurrence(spec)),
        "meta" => encoded(metadata(spec)),
        other => panic!("ctor {other}"),
    }
}

fn construct_case(spec: &Value) -> Value {
    let (_, a) = tag(spec);
    let built = (|| Ok((metadata(&a[0])?, each(&a[1], entry)?, each(&a[2], claim)?)))();
    let (meta, entries, claims) = match built {
        Ok(parts) => parts,
        Err(e) => return error(e),
    };
    match ec::_construct_extension_catalog(&meta, &entries, &claims) {
        Err(e) => error(e),
        Ok(result) => match &result.catalog {
            None => arr(vec![
                s("failures"),
                arr(result
                    .failures
                    .iter()
                    .map(|f| {
                        arr(vec![
                            s(f.kind.value()),
                            opt_int(f.item_position),
                            opt_int(f.source_position),
                        ])
                    })
                    .collect()),
            ]),
            Some(catalog) => arr(vec![
                s("catalog"),
                s(&hex(&catalog.canonical_bytes)),
                s(&catalog.content_sha256),
            ]),
        },
    }
}

fn builtin_case(name: &str) -> Value {
    let catalog = match name {
        "pg_trgm" => &*PG_TRGM_V16_POSTGRESQL18_CATALOG,
        "pgvector" => &*PGVECTOR_V086_POSTGRESQL18_CATALOG,
        other => panic!("catalog {other}"),
    };
    arr(vec![
        s(&hex(&catalog.canonical_bytes)),
        s(&catalog.content_sha256),
        arr(catalog
            .entries
            .iter()
            .map(|e| s(ec::_entry_family(e).value()))
            .collect()),
        arr(catalog
            .exact_entry_groups
            .iter()
            .map(|g| s(g.state.value()))
            .collect()),
    ])
}

fn selectors_case(spec: &Value) -> Value {
    let (keys, occurrences) = (list(&list(spec)[0]), list(&list(spec)[1]));
    let built = (|| -> R<()> {
        let owner = Arc::new(CapabilityRequirementCollectionIdentity::new(
            "pietto.test",
            "requirements",
        )?);
        let mut requirement_occurrences = Vec::new();
        for (position, key) in keys.iter().enumerate() {
            let k = list(key);
            let key = CapabilityKey::new(
                en!(CapabilityDomain, &k[0]),
                text(&k[1]).as_deref(),
                None,
                &[],
                None,
                text(&k[2]).as_deref(),
                text(&k[3]).as_deref(),
            )?;
            requirement_occurrences.push(Arc::new(CapabilityRequirementOccurrence::new(
                owner.clone(),
                position as i64,
                Arc::new(key),
            )?));
        }
        let requirements = Arc::new(CapabilityRequirementCollection::new(
            owner,
            requirement_occurrences,
        )?);
        let mut built = Vec::new();
        for occurrence in occurrences {
            let o = list(occurrence);
            let selector = esr::ExtensionSignatureRequirementSelector {
                scope: scope(&o[1])?,
            };
            built.push(Arc::new(
                esr::ExtensionSignatureRequirementSelectorOccurrence::new(
                    to_i64(&o[0]),
                    Arc::new(selector),
                )?,
            ));
        }
        esr::ExtensionSignatureRequirementSelectors::new(requirements, built)?;
        Ok(())
    })();
    match built {
        Ok(()) => s("ok"),
        Err(e) => error(e),
    }
}

fn bridge_case(dialect: &Value) -> Value {
    match esr::extension_signature_dialect_family_bridge(text(dialect).as_deref()) {
        None => Value::Null,
        Some(bridge) => arr(vec![s(bridge.value()), s(bridge.database_family())]),
    }
}

#[test]
#[ignore = "needs PIETTO_SEM3_EXTENSION from tools/sem3/dump_extension_catalog.py"]
fn extension_catalog_matches_the_oracle() {
    let path = std::env::var("PIETTO_SEM3_EXTENSION").expect("PIETTO_SEM3_EXTENSION");
    let mut counts: HashMap<String, (usize, usize)> = HashMap::new();
    let mut shown = 0;
    for line in std::fs::read_to_string(path).expect("read").lines() {
        let case = loads(&PyStr::from(line), &mut Hooks::default()).expect("json");
        let t = txt(field(&case, "t"));
        let input = field(&case, "in");
        let got = match t.as_str() {
            "builtin" => builtin_case(&txt(input)),
            "ctor" => ctor_case(input),
            "construct" => construct_case(input),
            "bridge" => bridge_case(input),
            "selectors" => selectors_case(input),
            other => panic!("unknown case {other}"),
        };
        let (want, got) = (json(field(&case, "out")), json(&got));
        let key = if t == "ctor" {
            format!("ctor:{}", tag(input).0)
        } else {
            t
        };
        let entry = counts.entry(key).or_default();
        entry.0 += 1;
        if want == got {
            entry.1 += 1;
        } else if shown < 10 {
            shown += 1;
            let cut = |text: &str| text.chars().take(600).collect::<String>();
            eprintln!(
                "MISMATCH in={}\n  want={}\n  got ={}",
                cut(&json(input)),
                cut(&want),
                cut(&got)
            );
        }
    }
    let mut summary: Vec<_> = counts.into_iter().collect();
    summary.sort();
    eprintln!("{summary:?}");
    assert!(summary.iter().all(|(_, (n, m))| n == m), "{summary:?}");
}

#[test]
fn builtin_catalogs_build_and_locators_follow_pathlib() {
    assert_eq!(PG_TRGM_V16_POSTGRESQL18_CATALOG.entries.len(), 42);
    assert_eq!(PGVECTOR_V086_POSTGRESQL18_CATALOG.content_sha256.len(), 64);
    for (locator, ok) in [
        ("a/b", true),
        ("C:x", true),
        (":/x", true),
        ("/abs", false),
        ("\\abs", false),
        ("c:/x", false),
        ("\u{e9}:\\x", false),
    ] {
        assert_eq!(
            ec::_require_source_locator(locator).is_ok(),
            ok,
            "{locator}"
        );
    }
}
