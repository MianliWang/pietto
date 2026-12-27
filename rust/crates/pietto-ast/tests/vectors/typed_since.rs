/// `oracle` with each nullability that it left unknown taken from `found`: it knew none for the
/// value of an operator. The rule since then is in `tests/test_semantic_callable_bodies.py`. Every
/// other byte, and each nullability that the oracle knew, still compares.
pub fn typed_since(oracle: &str, found: &str) -> String {
    let words = |text: &str| -> Vec<String> {
        text.split_inclusive(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .map(str::to_owned)
            .collect()
    };
    let bare = |word: &str| {
        word.trim_end_matches(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .to_owned()
    };
    let (mut old, new) = (words(oracle), words(found));
    if old.len() != new.len() {
        return oracle.to_owned();
    }
    for (old, new) in old.iter_mut().zip(new) {
        let known = matches!(
            &*bare(&new),
            "non_null" | "nullable" | "NonNull" | "Nullable"
        );
        if matches!(&*bare(old), "unknown" | "Unknown") && known {
            *old = old.replacen(&bare(old), &bare(&new), 1);
        }
    }
    old.concat()
}
