//! Mirror of `pietto.semantic.extension_catalog_pgvector` (`src/pietto/semantic/extension_catalog_pgvector.py`, 760 lines; Pietto 191f0eed).
//!
//! Built with the builders of `extension_catalog_pg_trgm` (the same constructor calls); the
//! module constants are locals of `_build_pgvector_catalog`.

use std::sync::{Arc, LazyLock};

use crate::semantic::extension_catalog::{
    _ExtensionCatalogEntry, _construct_extension_catalog, ConstructedExtensionCatalog,
    ExtensionAggregateCatalogEntry, ExtensionCastCatalogEntry, ExtensionCatalogExposure,
    ExtensionCatalogUnmodeledReason, PostgreSQLAggregateKind, PostgreSQLCallableDeclaration,
    PostgreSQLCallableIdentity, PostgreSQLCastContext, PostgreSQLCastIdentity,
    PostgreSQLCastMethod, PostgreSQLNullCallBehavior, PostgreSQLParallelSafety,
    PostgreSQLVolatility,
};
use crate::semantic::extension_catalog_pg_trgm::{
    _evidence, _exact_references, _extension_native, _function, _operator, _postgres_builtin,
    _reasons, _unmodeled, Posture, STRICT_IMMUTABLE_SAFE, Use, VALID, catalog_metadata,
    native_entry,
};

/// py: `semantic/extension_catalog_pgvector.py:43`
pub const _SOURCE_REVISION: &str = "8ee86c96f0fd72390f890aa8a336fda6d3ab4c6c";

/// py: `semantic/extension_catalog_pgvector.py:244`
pub fn _aggregate(name: &str, input_type: &Use, result_type: &Use) -> _ExtensionCatalogEntry {
    let references = _exact_references(&[input_type]).expect("an exact aggregate input");
    let identity = PostgreSQLCallableIdentity::new(name, references).expect(VALID);
    let declaration = PostgreSQLCallableDeclaration::new(
        name,
        vec![input_type.clone()],
        Some(Arc::new(identity)),
    );
    let entry = ExtensionAggregateCatalogEntry::new(
        PostgreSQLAggregateKind::Ordinary,
        Arc::new(declaration.expect(VALID)),
        result_type.clone(),
        PostgreSQLParallelSafety::Safe,
        false,
        false,
        _evidence(
            ExtensionCatalogExposure::DirectSqlSurface,
            Vec::new(),
            &[2, 3],
        ),
    );
    _ExtensionCatalogEntry::ExtensionAggregateCatalogEntry(Arc::new(entry.expect(VALID)))
}

/// py: `semantic/extension_catalog_pgvector.py:290`
pub fn _cast(
    source_type: &Use,
    target_type: &Use,
    context: PostgreSQLCastContext,
) -> _ExtensionCatalogEntry {
    let identity = _exact_references(&[source_type, target_type]).map(|references| {
        let [source, target]: [_; 2] = references.try_into().expect("two references");
        Arc::new(PostgreSQLCastIdentity::new(source, target).expect(VALID))
    });
    let entry = ExtensionCastCatalogEntry::new(
        source_type.clone(),
        target_type.clone(),
        identity,
        context,
        PostgreSQLCastMethod::Function,
        _evidence(
            ExtensionCatalogExposure::DirectSqlSurface,
            _reasons(&[source_type, target_type]),
            &[3],
        ),
    );
    _ExtensionCatalogEntry::ExtensionCastCatalogEntry(Arc::new(entry.expect(VALID)))
}

/// py: `semantic/extension_catalog_pgvector.py:753`
pub fn _build_pgvector_catalog() -> Arc<ConstructedExtensionCatalog> {
    use ExtensionCatalogExposure::{DirectSqlSurface as Direct, ImplementationSupport as Support};
    use ExtensionCatalogUnmodeledReason as Reason;
    use PostgreSQLCastContext::{Assignment, Implicit};

    let metadata = catalog_metadata(
        "pgvector",
        ["PostgreSQL", "18", "vector", "0.8.6"],
        "github.com/pgvector/pgvector",
        _SOURCE_REVISION,
        &[
            ("vector.control", "extension identity and release metadata"),
            ("CHANGELOG.md", "release history"),
            ("README.md", "PostgreSQL support and user-facing surface"),
            ("sql/vector.sql", "extension SQL declarations"),
        ],
    );
    let vector = _extension_native("vector", "vector");
    let halfvec = _extension_native("halfvec", "vector");
    let sparsevec = _extension_native("sparsevec", "vector");
    let bit = _postgres_builtin("bit");
    let bool_ = _postgres_builtin("bool");
    let boolean = _postgres_builtin("boolean");
    let bytea = _postgres_builtin("bytea");
    let float8 = _postgres_builtin("float8");
    let int = _postgres_builtin("int");
    let int4 = _postgres_builtin("int4");
    let integer = _postgres_builtin("integer");
    let oid = _postgres_builtin("oid");
    let (form, pseudo) = (Reason::UnsupportedTypeForm, Reason::PolymorphicOrPseudoType);
    let cstring = _unmodeled("cstring", &[pseudo]);
    let cstring_array = _unmodeled("cstring[]", &[form, pseudo]);
    let internal = _unmodeled("internal", &[pseudo]);
    let index_am_handler = _unmodeled("index_am_handler", &[pseudo]);
    let integer_array = _unmodeled("integer[]", &[form]);
    let real_array = _unmodeled("real[]", &[form]);
    let double_array = _unmodeled("double precision[]", &[form]);
    let numeric_array = _unmodeled("numeric[]", &[form]);

    let direct = |name: &str, inputs: &[&Use], result: &Use| {
        _function(name, inputs, result, Direct, &[2, 3], STRICT_IMMUTABLE_SAFE)
    };
    let support = |name: &str, inputs: &[&Use], result: &Use| {
        _function(name, inputs, result, Support, &[3], STRICT_IMMUTABLE_SAFE)
    };
    let unknown: Posture = (
        PostgreSQLNullCallBehavior::Unknown,
        PostgreSQLVolatility::Unknown,
        PostgreSQLParallelSafety::Unknown,
    );
    let handler =
        |name: &str, result: &Use| _function(name, &[&internal], result, Support, &[3], unknown);
    let (v, h, s, d) = (&vector, &halfvec, &sparsevec, &double_array);
    let arrays = [&integer_array, &real_array, &double_array, &numeric_array];

    let mut entries: Vec<_> = [v, h, s]
        .iter()
        .map(|t| native_entry(t, Direct, &[2, 3]))
        .collect();
    // The type, direct, private and cast functions of `vector` and `halfvec` (one spelling).
    for (prefix, t, norm) in [("vector", v, "vector_norm"), ("halfvec", h, "l2_norm")] {
        entries.extend([
            support(&format!("{prefix}_in"), &[&cstring, &oid, &integer], t),
            support(&format!("{prefix}_out"), &[t], &cstring),
            support(&format!("{prefix}_typmod_in"), &[&cstring_array], &integer),
            support(&format!("{prefix}_recv"), &[&internal, &oid, &integer], t),
            support(&format!("{prefix}_send"), &[t], &bytea),
            direct("l2_distance", &[t, t], &float8),
            direct("inner_product", &[t, t], &float8),
            direct("cosine_distance", &[t, t], &float8),
            direct("l1_distance", &[t, t], &float8),
            direct("vector_dims", &[t], &integer),
            direct(norm, &[t], &float8),
            direct("l2_normalize", &[t], t),
            direct("binary_quantize", &[t], &bit),
            direct("subvector", &[t, &int, &int], t),
        ]);
        for operation in ["add", "sub", "mul", "concat"] {
            entries.push(support(&format!("{prefix}_{operation}"), &[t, t], t));
        }
        for comparison in ["lt", "le", "eq", "ne", "ge", "gt"] {
            entries.push(support(&format!("{prefix}_{comparison}"), &[t, t], &bool_));
        }
        entries.extend([
            support(&format!("{prefix}_cmp"), &[t, t], &int4),
            support(&format!("{prefix}_l2_squared_distance"), &[t, t], &float8),
            support(
                &format!("{prefix}_negative_inner_product"),
                &[t, t],
                &float8,
            ),
            support(&format!("{prefix}_spherical_distance"), &[t, t], &float8),
            support(&format!("{prefix}_accum"), &[d, t], d),
            support(&format!("{prefix}_avg"), &[d], t),
            support(&format!("{prefix}_combine"), &[d, d], d),
            support(prefix, &[t, &integer, &boolean], t),
        ]);
        if prefix == "halfvec" {
            entries.extend([
                support("halfvec_to_vector", &[h, &integer, &boolean], v),
                support("vector_to_halfvec", &[v, &integer, &boolean], h),
            ]);
        }
        for array in arrays {
            entries.push(support(
                &format!("array_to_{prefix}"),
                &[array, &integer, &boolean],
                t,
            ));
        }
        entries.push(support(
            &format!("{prefix}_to_float4"),
            &[t, &integer, &boolean],
            &real_array,
        ));
        if prefix == "vector" {
            entries.extend([
                handler("ivfflathandler", &index_am_handler),
                handler("hnswhandler", &index_am_handler),
                handler("ivfflat_halfvec_support", &internal),
                handler("ivfflat_bit_support", &internal),
                handler("hnsw_halfvec_support", &internal),
                handler("hnsw_bit_support", &internal),
                handler("hnsw_sparsevec_support", &internal),
            ]);
        }
    }
    entries.extend([
        direct("hamming_distance", &[&bit, &bit], &float8),
        direct("jaccard_distance", &[&bit, &bit], &float8),
        support("sparsevec_in", &[&cstring, &oid, &integer], s),
        support("sparsevec_out", &[s], &cstring),
        support("sparsevec_typmod_in", &[&cstring_array], &integer),
        support("sparsevec_recv", &[&internal, &oid, &integer], s),
        support("sparsevec_send", &[s], &bytea),
        direct("l2_distance", &[s, s], &float8),
        direct("inner_product", &[s, s], &float8),
        direct("cosine_distance", &[s, s], &float8),
        direct("l1_distance", &[s, s], &float8),
        direct("l2_norm", &[s], &float8),
        direct("l2_normalize", &[s], s),
    ]);
    for comparison in ["lt", "le", "eq", "ne", "ge", "gt"] {
        entries.push(support(&format!("sparsevec_{comparison}"), &[s, s], &bool_));
    }
    entries.extend([
        support("sparsevec_cmp", &[s, s], &int4),
        support("sparsevec_l2_squared_distance", &[s, s], &float8),
        support("sparsevec_negative_inner_product", &[s, s], &float8),
        support("sparsevec", &[s, &integer, &boolean], s),
        support("vector_to_sparsevec", &[v, &integer, &boolean], s),
        support("sparsevec_to_vector", &[s, &integer, &boolean], v),
        support("halfvec_to_sparsevec", &[h, &integer, &boolean], s),
        support("sparsevec_to_halfvec", &[s, &integer, &boolean], h),
    ]);
    for array in arrays {
        entries.push(support(
            "array_to_sparsevec",
            &[array, &integer, &boolean],
            s,
        ));
    }
    entries.extend([
        _aggregate("avg", v, v),
        _aggregate("sum", v, v),
        _aggregate("avg", h, h),
        _aggregate("sum", h, h),
    ]);
    for t in [v, h] {
        for (name, result) in [
            ("<->", &float8),
            ("<#>", &float8),
            ("<=>", &float8),
            ("<+>", &float8),
            ("+", t),
            ("-", t),
            ("*", t),
            ("||", t),
            ("<", &bool_),
            ("<=", &bool_),
            ("=", &bool_),
            ("<>", &bool_),
            (">=", &bool_),
            (">", &bool_),
        ] {
            entries.push(_operator(name, t, result, &[3]));
        }
    }
    entries.extend([
        _operator("<~>", &bit, &float8, &[3]),
        _operator("<%>", &bit, &float8, &[3]),
    ]);
    for (name, result) in [
        ("<->", &float8),
        ("<#>", &float8),
        ("<=>", &float8),
        ("<+>", &float8),
        ("<", &bool_),
        ("<=", &bool_),
        ("=", &bool_),
        ("<>", &bool_),
        (">=", &bool_),
        (">", &bool_),
    ] {
        entries.push(_operator(name, s, result, &[3]));
    }
    entries.extend([_cast(v, v, Implicit), _cast(v, &real_array, Implicit)]);
    entries.extend(arrays.map(|array| _cast(array, v, Assignment)));
    entries.extend([
        _cast(h, h, Implicit),
        _cast(h, v, Assignment),
        _cast(v, h, Implicit),
        _cast(h, &real_array, Assignment),
    ]);
    entries.extend(arrays.map(|array| _cast(array, h, Assignment)));
    entries.extend([
        _cast(s, s, Implicit),
        _cast(s, v, Assignment),
        _cast(v, s, Implicit),
        _cast(s, h, Assignment),
        _cast(h, s, Implicit),
    ]);
    entries.extend(arrays.map(|array| _cast(array, s, Assignment)));
    let result = _construct_extension_catalog(&metadata, &entries, &[]).expect(VALID);
    result
        .catalog
        .expect("pgvector catalog construction must succeed")
}

/// py: `semantic/extension_catalog_pgvector.py:760`
pub static PGVECTOR_V086_POSTGRESQL18_CATALOG: LazyLock<Arc<ConstructedExtensionCatalog>> =
    LazyLock::new(_build_pgvector_catalog);
