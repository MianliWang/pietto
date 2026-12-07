//! The corpus project tree of each exec input: `tests/fixtures/projects/<digest>`, one copy per
//! distinct tree, mapped by `tests/fixtures/projects.tsv` (`tools/l3tests/corpus_subsets.py`).

use std::collections::HashMap;
use std::path::PathBuf;

pub struct Projects(HashMap<String, PathBuf>);

impl Projects {
    pub fn read() -> Self {
        let fixtures =
            std::fs::canonicalize(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures")).unwrap();
        let map = std::fs::read_to_string(fixtures.join("projects.tsv")).expect("projects.tsv");
        Self(
            map.lines()
                .map(|line| {
                    let (input, digest) = line.split_once('\t').expect("input and digest");
                    (input.to_owned(), fixtures.join("projects").join(digest))
                })
                .collect(),
        )
    }

    /// The input directory the oracle ran the cell in.
    pub fn join(&self, input: impl AsRef<str>) -> &PathBuf {
        let input = input.as_ref();
        self.0
            .get(input)
            .unwrap_or_else(|| panic!("{input}: no project tree"))
    }
}
