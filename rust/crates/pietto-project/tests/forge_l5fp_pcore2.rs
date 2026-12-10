//! Forged-input tests of lane l5fp-pcore2 (`stage2/lanes/L5-FORGE-INDEX.md`) whose stand-in is
//! pietto-project-core's `forge-hooks` feature, which only a dependent's `[dev-dependencies]` may
//! enable (this crate's); each test's first doc line names its Python test.

mod forge_l5fp_pcore2 {
    mod test_project_let_relations;
    mod test_semantic_fact_preservation;
}
