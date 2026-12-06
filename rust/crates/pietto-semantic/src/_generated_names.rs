//! Mirror of `pietto._generated_names` (`src/pietto/_generated_names.py`, 25 lines; Pietto 191f0eed).

use std::collections::BTreeSet;

use pyvalue::{PyError, PyErrorKind, PyStr};

pub(crate) fn casefold(name: &str) -> String {
    pyvalue::unicode::casefold(&PyStr::from(name))
        .as_str()
        .expect("the casefold of a str without surrogates has none")
        .to_owned()
}

/// py: `_generated_names.py:10` — the first candidate whose spelling no name
/// in `used` (case-folded) has, ignoring case; `used` gains it.
///
/// # Errors
/// `ValueError` when every candidate is taken.
pub fn generated_name<I, S>(candidates: I, used: &mut BTreeSet<String>) -> Result<String, PyError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    for name in candidates {
        let folded = casefold(name.as_ref());
        if !used.contains(&folded) {
            used.insert(folded);
            return Ok(name.as_ref().to_owned());
        }
    }
    Err(PyError {
        kind: PyErrorKind::ValueError,
        message: "no candidate name is free".to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_free_ignoring_case() {
        let mut used: BTreeSet<String> = ["id".to_owned()].into();
        assert_eq!(
            generated_name(["ID", "Id_1", "x"], &mut used).unwrap(),
            "Id_1"
        );
        assert!(used.contains("id_1"));
        assert_eq!(
            generated_name(["STRASSE"], &mut ["straße".to_owned()].into()).unwrap(),
            "STRASSE"
        );
        let mut folded: BTreeSet<String> = ["strasse".to_owned()].into();
        assert!(generated_name(["Straße"], &mut folded).is_err());
    }
}
