//! Forged-input tests of lane l5fp-front1 owned by `pietto-project-core`, ported from Pietto
//! 0.2.3's Python tests (base tree `c32efdd`), one submodule per Python file. Each test's first
//! doc line names its Python function; `stage2/prep/l5fp-front1/ported.tsv` maps every function.
#![allow(clippy::arc_with_non_send_sync)] // the arena-backed records are not `Send`/`Sync`

mod forge_l5fp_front1 {
    mod test_parser_join_set;
}
