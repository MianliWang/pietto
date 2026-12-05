//! Mirror of `pietto.semantic.extension_catalog_pg_trgm` (`src/pietto/semantic/extension_catalog_pg_trgm.py`, 472 lines; Pietto 191f0eed).
//!
//! The module-level builders of Python (`_postgres_builtin`, `_function`, `_operator`, ...) are
//! shared with `extension_catalog_pgvector`, which spells the same constructor calls; the
//! module constants are locals of `_build_pg_trgm_catalog`. Every constructor call is checked
//! at import in Python, so a failure here is a defect of this table (`expect`).

use std::sync::{Arc, LazyLock};

use crate::semantic::extension_catalog::{
    _ExtensionCatalogEntry, _construct_extension_catalog, ConstructedExtensionCatalog,
    ExtensionCatalogDeclarationTypeUse, ExtensionCatalogDeclarationTypeUseKind,
    ExtensionCatalogEntryEvidence, ExtensionCatalogExposure, ExtensionCatalogIdentity,
    ExtensionCatalogMatchability, ExtensionCatalogMetadata, ExtensionCatalogReference,
    ExtensionCatalogSchemaVersion, ExtensionCatalogSourceOccurrence,
    ExtensionCatalogSourceProvenance, ExtensionCatalogTarget, ExtensionCatalogTypeReference,
    ExtensionCatalogTypeReferenceKind, ExtensionCatalogUnmodeledReason,
    ExtensionNativeTypeCatalogEntry, ExtensionOperatorCatalogEntry,
    ExtensionScalarFunctionCatalogEntry, PostgreSQLCallableDeclaration, PostgreSQLCallableIdentity,
    PostgreSQLNullCallBehavior, PostgreSQLOperatorArity, PostgreSQLOperatorIdentity,
    PostgreSQLParallelSafety, PostgreSQLVolatility,
};

pub(crate) type Use = Arc<ExtensionCatalogDeclarationTypeUse>;
/// `null_call`, `volatility`, `parallel` of `_function`.
pub(crate) type Posture = (
    PostgreSQLNullCallBehavior,
    PostgreSQLVolatility,
    PostgreSQLParallelSafety,
);
pub(crate) const STRICT_IMMUTABLE_SAFE: Posture = (
    PostgreSQLNullCallBehavior::Strict,
    PostgreSQLVolatility::Immutable,
    PostgreSQLParallelSafety::Safe,
);

pub(crate) const VALID: &str = "the built-in extension catalog is valid";

/// py: `semantic/extension_catalog_pg_trgm.py:37`
pub const _SOURCE_REVISION: &str = "724edf9bde9d356724ad384a2e196edc3c9f80f7";

/// `_CATALOG_REFERENCE`, `_TARGET` and `_METADATA` of a built-in catalog.
pub(crate) fn catalog_metadata(
    name: &str,
    target: [&str; 4],
    authority: &str,
    revision: &str,
    sources: &[(&str, &str)],
) -> Arc<ExtensionCatalogMetadata> {
    let identity = ExtensionCatalogIdentity::new("pietto.postgresql", name).expect(VALID);
    let reference = Arc::new(ExtensionCatalogReference::new(Arc::new(identity), "1").expect(VALID));
    let [family, release, extension, extension_release] = target;
    let target = ExtensionCatalogTarget::new(family, release, extension, extension_release);
    let occurrences = sources
        .iter()
        .enumerate()
        .map(|(position, (locator, curation))| {
            let provenance =
                ExtensionCatalogSourceProvenance::new(authority, revision, locator, curation);
            let occurrence = ExtensionCatalogSourceOccurrence::new(
                reference.clone(),
                position as i64,
                Arc::new(provenance.expect(VALID)),
            );
            Arc::new(occurrence.expect(VALID))
        })
        .collect();
    let metadata = ExtensionCatalogMetadata::new(
        ExtensionCatalogSchemaVersion::ExtensionCatalogV1,
        reference,
        Arc::new(target.expect(VALID)),
        occurrences,
    );
    Arc::new(metadata.expect(VALID))
}

fn exact(kind: ExtensionCatalogTypeReferenceKind, name: &str, extension: Option<&str>) -> Use {
    let reference = ExtensionCatalogTypeReference::new(kind, None, Some(name), extension);
    let type_use = ExtensionCatalogDeclarationTypeUse::new(
        ExtensionCatalogDeclarationTypeUseKind::Exact,
        Some(Arc::new(reference.expect(VALID))),
        None,
        Vec::new(),
    );
    Arc::new(type_use.expect(VALID))
}

/// py: `semantic/extension_catalog_pg_trgm.py:90`
pub fn _postgres_builtin(name: &str) -> Use {
    exact(
        ExtensionCatalogTypeReferenceKind::PostgresBuiltin,
        name,
        None,
    )
}

/// py: `semantic/extension_catalog_pg_trgm.py:100` (the owning extension is a parameter).
pub fn _extension_native(name: &str, extension: &str) -> Use {
    exact(
        ExtensionCatalogTypeReferenceKind::ExtensionNative,
        name,
        Some(extension),
    )
}

/// py: `semantic/extension_catalog_pg_trgm.py:111`
pub fn _unmodeled(source_spelling: &str, reasons: &[ExtensionCatalogUnmodeledReason]) -> Use {
    let type_use = ExtensionCatalogDeclarationTypeUse::new(
        ExtensionCatalogDeclarationTypeUseKind::Unmodeled,
        None,
        Some(source_spelling),
        reasons.to_vec(),
    );
    Arc::new(type_use.expect(VALID))
}

/// py: `semantic/extension_catalog_pg_trgm.py:122`
pub fn _exact_references(type_uses: &[&Use]) -> Option<Vec<Arc<ExtensionCatalogTypeReference>>> {
    type_uses
        .iter()
        .map(|type_use| type_use.exact_type.clone())
        .collect()
}

/// py: `semantic/extension_catalog_pg_trgm.py:137`: the reasons in order, first occurrence kept.
pub fn _reasons(type_uses: &[&Use]) -> Vec<ExtensionCatalogUnmodeledReason> {
    let mut reasons = Vec::new();
    for reason in type_uses
        .iter()
        .flat_map(|type_use| &type_use.unmodeled_reasons)
    {
        if !reasons.contains(reason) {
            reasons.push(*reason);
        }
    }
    reasons
}

/// py: `semantic/extension_catalog_pg_trgm.py:147`
pub fn _evidence(
    exposure: ExtensionCatalogExposure,
    reasons: Vec<ExtensionCatalogUnmodeledReason>,
    source_positions: &[i64],
) -> Arc<ExtensionCatalogEntryEvidence> {
    let matchability = if reasons.is_empty() {
        ExtensionCatalogMatchability::ExactMatchable
    } else {
        ExtensionCatalogMatchability::CatalogedUnmodeled
    };
    let evidence = ExtensionCatalogEntryEvidence::new(
        matchability,
        exposure,
        reasons,
        source_positions.to_vec(),
    );
    Arc::new(evidence.expect(VALID))
}

/// py: `semantic/extension_catalog_pg_trgm.py:165`
pub fn _function(
    name: &str,
    inputs: &[&Use],
    result: &Use,
    exposure: ExtensionCatalogExposure,
    source_positions: &[i64],
    (null_call, volatility, parallel): Posture,
) -> _ExtensionCatalogEntry {
    let identity = _exact_references(inputs).map(|references| {
        Arc::new(PostgreSQLCallableIdentity::new(name, references).expect(VALID))
    });
    let mut all = inputs.to_vec();
    all.push(result);
    let reasons = _reasons(&all);
    let declaration = PostgreSQLCallableDeclaration::new(
        name,
        inputs.iter().map(|type_use| (*type_use).clone()).collect(),
        identity,
    );
    let entry = ExtensionScalarFunctionCatalogEntry::new(
        Arc::new(declaration.expect(VALID)),
        result.clone(),
        null_call,
        volatility,
        parallel,
        false,
        false,
        false,
        reasons.contains(&ExtensionCatalogUnmodeledReason::PolymorphicOrPseudoType),
        _evidence(exposure, reasons, source_positions),
    );
    _ExtensionCatalogEntry::ExtensionScalarFunctionCatalogEntry(Arc::new(entry.expect(VALID)))
}

/// py: `semantic/extension_catalog_pg_trgm.py:244`: a binary operator over one operand type.
pub fn _operator(
    name: &str,
    operand: &Use,
    result: &Use,
    source_positions: &[i64],
) -> _ExtensionCatalogEntry {
    let references = _exact_references(&[operand, operand]).expect("exact operands");
    let identity =
        PostgreSQLOperatorIdentity::new(name, PostgreSQLOperatorArity::Binary, references);
    let entry = ExtensionOperatorCatalogEntry::new(
        name,
        PostgreSQLOperatorArity::Binary,
        vec![operand.clone(), operand.clone()],
        Some(Arc::new(identity.expect(VALID))),
        result.clone(),
        _evidence(
            ExtensionCatalogExposure::DirectSqlSurface,
            Vec::new(),
            source_positions,
        ),
    );
    _ExtensionCatalogEntry::ExtensionOperatorCatalogEntry(Arc::new(entry.expect(VALID)))
}

/// A native-type entry with no logical mapping.
pub(crate) fn native_entry(
    type_use: &Use,
    exposure: ExtensionCatalogExposure,
    source_positions: &[i64],
) -> _ExtensionCatalogEntry {
    let entry = ExtensionNativeTypeCatalogEntry::new(
        type_use
            .exact_type
            .clone()
            .expect("a native type use is exact"),
        None,
        _evidence(exposure, Vec::new(), source_positions),
    );
    _ExtensionCatalogEntry::ExtensionNativeTypeCatalogEntry(Arc::new(entry.expect(VALID)))
}

/// py: `semantic/extension_catalog_pg_trgm.py:465`
pub fn _build_pg_trgm_catalog() -> Arc<ConstructedExtensionCatalog> {
    use ExtensionCatalogExposure::{DirectSqlSurface as Direct, ImplementationSupport as Support};
    use ExtensionCatalogUnmodeledReason as Reason;
    use PostgreSQLNullCallBehavior as Null;
    use PostgreSQLParallelSafety as Parallel;
    use PostgreSQLVolatility as Volatility;

    let metadata = catalog_metadata(
        "pg_trgm",
        ["PostgreSQL", "18", "pg_trgm", "1.6"],
        "github.com/postgres/postgres",
        _SOURCE_REVISION,
        &[
            (
                "contrib/pg_trgm/pg_trgm.control",
                "extension identity and release metadata",
            ),
            (
                "doc/src/sgml/pgtrgm.sgml",
                "documented user-facing functions and operators",
            ),
            (
                "contrib/pg_trgm/pg_trgm--1.3.sql",
                "base install declarations",
            ),
            (
                "contrib/pg_trgm/pg_trgm--1.3--1.4.sql",
                "1.4 effective-surface additions and modifications",
            ),
            (
                "contrib/pg_trgm/pg_trgm--1.4--1.5.sql",
                "1.5 effective-surface additions and modifications",
            ),
            (
                "contrib/pg_trgm/pg_trgm--1.5--1.6.sql",
                "1.6 effective-surface additions and modifications",
            ),
        ],
    );
    let gtrgm = _extension_native("gtrgm", "pg_trgm");
    let text = _postgres_builtin("text");
    let float4 = _postgres_builtin("float4");
    let float8 = _postgres_builtin("float8");
    let bool_ = _postgres_builtin("bool");
    let smallint = _postgres_builtin("smallint");
    let oid = _postgres_builtin("oid");
    let int2 = _postgres_builtin("int2");
    let int4 = _postgres_builtin("int4");
    let char_ = _postgres_builtin("\"char\"");
    let cstring = _unmodeled("cstring", &[Reason::PolymorphicOrPseudoType]);
    let internal = _unmodeled("internal", &[Reason::PolymorphicOrPseudoType]);
    let void = _unmodeled("void", &[Reason::PolymorphicOrPseudoType]);
    let text_array = _unmodeled("_text", &[Reason::UnsupportedTypeForm]);

    let default = STRICT_IMMUTABLE_SAFE;
    let stable: Posture = (Null::Strict, Volatility::Stable, Parallel::Safe);
    let direct = |name: &str, inputs: &[&Use], result: &Use, position, posture| {
        _function(name, inputs, result, Direct, &[1, position], posture)
    };
    let support = |name: &str, inputs: &[&Use], result: &Use, position, posture| {
        _function(name, inputs, result, Support, &[position], posture)
    };
    let (t, i) = (&text, &internal);
    let unsafe_volatile = (Null::Strict, Volatility::Volatile, Parallel::Unsafe);

    let mut entries = vec![native_entry(&gtrgm, Support, &[2])];
    entries.extend([
        direct("set_limit", &[&float4], &float4, 2, unsafe_volatile),
        direct("show_limit", &[], &float4, 2, stable),
        direct("show_trgm", &[t], &text_array, 2, default),
        direct("similarity", &[t, t], &float4, 2, default),
        support("similarity_op", &[t, t], &bool_, 2, stable),
        direct("word_similarity", &[t, t], &float4, 2, default),
        support("word_similarity_op", &[t, t], &bool_, 2, stable),
        support("word_similarity_commutator_op", &[t, t], &bool_, 2, stable),
        support("similarity_dist", &[t, t], &float4, 2, default),
        support("word_similarity_dist_op", &[t, t], &float4, 2, default),
        support(
            "word_similarity_dist_commutator_op",
            &[t, t],
            &float4,
            2,
            default,
        ),
        support("gtrgm_in", &[&cstring], &gtrgm, 2, default),
        support("gtrgm_out", &[&gtrgm], &cstring, 2, default),
        support(
            "gtrgm_consistent",
            &[i, t, &smallint, &oid, i],
            &bool_,
            2,
            default,
        ),
        support(
            "gtrgm_distance",
            &[i, t, &smallint, &oid, i],
            &float8,
            2,
            default,
        ),
        support("gtrgm_compress", &[i], i, 2, default),
        support("gtrgm_decompress", &[i], i, 2, default),
        support("gtrgm_penalty", &[i, i, i], i, 2, default),
        support("gtrgm_picksplit", &[i, i], i, 2, default),
        support("gtrgm_union", &[i, i], &gtrgm, 2, default),
        support("gtrgm_same", &[&gtrgm, &gtrgm, i], i, 2, default),
        support("gin_extract_value_trgm", &[t, i], i, 2, default),
        support(
            "gin_extract_query_trgm",
            &[t, i, &int2, i, i, i, i],
            i,
            2,
            default,
        ),
        support(
            "gin_trgm_consistent",
            &[i, &int2, t, &int4, i, i, i, i],
            &bool_,
            2,
            default,
        ),
        support(
            "gin_trgm_triconsistent",
            &[i, &int2, t, &int4, i, i, i],
            &char_,
            2,
            default,
        ),
        direct("strict_word_similarity", &[t, t], &float4, 3, default),
        support("strict_word_similarity_op", &[t, t], &bool_, 3, stable),
        support(
            "strict_word_similarity_commutator_op",
            &[t, t],
            &bool_,
            3,
            stable,
        ),
        support(
            "strict_word_similarity_dist_op",
            &[t, t],
            &float4,
            3,
            default,
        ),
        support(
            "strict_word_similarity_dist_commutator_op",
            &[t, t],
            &float4,
            3,
            default,
        ),
        support(
            "gtrgm_options",
            &[i],
            &void,
            4,
            (Null::Unknown, Volatility::Immutable, Parallel::Safe),
        ),
    ]);
    for (name, result, position) in [
        ("%", &bool_, 2),
        ("<%", &bool_, 2),
        ("%>", &bool_, 2),
        ("<->", &float4, 2),
        ("<<->", &float4, 2),
        ("<->>", &float4, 2),
        ("<<%", &bool_, 3),
        ("%>>", &bool_, 3),
        ("<<<->", &float4, 3),
        ("<->>>", &float4, 3),
    ] {
        entries.push(_operator(name, t, result, &[1, position]));
    }
    let result = _construct_extension_catalog(&metadata, &entries, &[]).expect(VALID);
    result
        .catalog
        .expect("pg_trgm catalog construction must succeed")
}

/// py: `semantic/extension_catalog_pg_trgm.py:472`
pub static PG_TRGM_V16_POSTGRESQL18_CATALOG: LazyLock<Arc<ConstructedExtensionCatalog>> =
    LazyLock::new(_build_pg_trgm_catalog);
