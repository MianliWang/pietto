//! Forged-input ports of lane l5fp-plan2 (L5-FORGE-INDEX §4) in pietto-project-base: each
//! test's first doc line names its Python function (base tree `c32efdd`).
use pietto_project_base::_project::project_compiled_schema::{
    _FAST_BYTES, _bounded, _bounded_scan, _shallow, CompiledError, MAX_DEPTH,
};

/// `_outcome(function, raw)`: the refusal's category, or `None`.
fn outcome(function: fn(&[u8]) -> Result<(), CompiledError>, raw: &[u8]) -> Option<String> {
    function(raw).err().map(|error| format!("{error:?}"))
}

/// tests/test_project_verification_scope.py::test_bounded_fast_path_agrees_with_the_byte_loop
///
/// Python lowers `MAX_DEPTH` to 1 and 2 with `monkeypatch` (inject, no Rust seam: a `const`).
/// The same small-depth cases run at the real depth: each corpus input nested inside
/// `MAX_DEPTH - depth` balanced brackets reaches the depth limit exactly where the input alone
/// would at `depth`.
#[test]
fn test_bounded_fast_path_agrees_with_the_byte_loop() {
    let alphabet: [&[u8]; 6] = [b"\"", b"\\", b"[", b"}", b"\n", b"{"];
    let mut corpus: Vec<Vec<u8>> = Vec::new();
    for n in 1..7 {
        let mut items: Vec<Vec<u8>> = vec![Vec::new()];
        for _ in 0..n {
            items = (items.iter())
                .flat_map(|prefix| alphabet.iter().map(move |b| [&prefix[..], b].concat()))
                .collect();
        }
        corpus.extend(items);
    }
    for depth in [1, 2] {
        let (open, close) = (vec![b'['; MAX_DEPTH - depth], vec![b']'; MAX_DEPTH - depth]);
        let mut fast = 0;
        for raw in &corpus {
            let raw = [&open[..], raw, &close[..]].concat();
            assert_eq!(
                outcome(_bounded, &raw),
                outcome(_bounded_scan, &raw),
                "{depth} {raw:?}"
            );
            fast += usize::from(_shallow(&raw));
        }
        assert!(fast > 1000, "{depth}: {fast}");
    }
    let deep = MAX_DEPTH;
    let repeat = |b: &[u8], n: usize| b.repeat(n);
    let adversarial: Vec<Vec<u8>> = vec![
        [repeat(b"[", deep), repeat(b"]", deep)].concat(),
        [repeat(b"[", deep + 1), repeat(b"]", deep + 1)].concat(),
        [
            repeat(b"{", deep / 2),
            repeat(b"[", deep / 2),
            repeat(b"]", deep / 2),
            repeat(b"}", deep / 2),
        ]
        .concat(),
        b"]".to_vec(),
        b"[]]".to_vec(),
        b"{]".to_vec(),
        [b"\"".to_vec(), repeat(b"[", deep + 8)].concat(),
        [b"\"\\\"".to_vec(), repeat(b"[", deep + 8)].concat(),
        [b"\"\\\\\"".to_vec(), repeat(b"[", deep + 1)].concat(),
        b"[\"\\\"[\", \"]\"]".to_vec(),
        [
            b"[".to_vec(),
            repeat(b"0,", _FAST_BYTES / 2),
            b"0]".to_vec(),
        ]
        .concat(),
    ];
    for raw in &adversarial {
        assert_eq!(
            outcome(_bounded, raw),
            outcome(_bounded_scan, raw),
            "{raw:?}"
        );
    }
}
