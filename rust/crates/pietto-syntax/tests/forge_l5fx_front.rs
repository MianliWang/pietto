//! Self-check of the front group's forge kit (`forge/mod.rs`) on a real parser refusal; the
//! port lanes add one submodule per Python test file here.

use crate::forge;

use forge::{drop_first, dup_first, emptied, graft_from, reversed, scratch, swapped, write};

#[test]
fn forge_kit_raises_the_parser_decode_refusal_and_mutates_lists() {
    let path = write(&scratch(), "latin1.pietto", b"shape \xe9:\n");
    let read = pietto_syntax::parser_api::parse_file(&forge::s(&path));
    let error = match read {
        Err(pietto_syntax::parser_api::ReadError::Decode(error)) => Err::<(), _>(error),
        other => panic!("{:?}", other.map(|parsed| parsed.diagnostics)),
    };
    assert_py_err!(
        error,
        UnicodeDecodeError,
        r"^'utf-8' codec can't decode byte 0xe9"
    );
    let items = [1, 2, 3];
    assert_eq!(drop_first(&items), [2, 3]);
    assert_eq!(dup_first(&items), [1, 1, 2, 3]);
    assert_eq!(reversed(&items), [3, 2, 1]);
    assert_eq!(swapped(&items, 0, 2), [3, 2, 1]);
    assert_eq!(graft_from(&items, &[7, 8, 9], 1), [1, 8, 3]);
    assert!(emptied(&items).is_empty());
    assert!(forge::parse("shape User:\n    email: Text\n").ast.is_some());
}
