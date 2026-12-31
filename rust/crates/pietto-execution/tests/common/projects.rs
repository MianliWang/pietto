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

    /// The SQLite cells need today's release in a working copy. Keep the recorded trees
    /// under their original digests untouched.
    #[allow(dead_code)] // Only compile_oracle and sqlite_oracle change the working directory.
    pub fn enter(&self, input: &str, sqlite: bool) {
        let recorded = self.join(input);
        if !sqlite {
            return std::env::set_current_dir(recorded).unwrap();
        }
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("sqlite-projects-{}", std::process::id()))
            .join(recorded.file_name().expect("digest"));
        let from = recorded.join("project");
        let to = root.join("project");
        std::fs::create_dir_all(&to).unwrap();
        for name in ["pietto.toml", "main.pietto"] {
            std::fs::copy(from.join(name), to.join(name)).unwrap();
        }
        let contract = std::fs::read_to_string(from.join("contract.json")).unwrap();
        let current = contract.replace(
            r#""family": "sqlite", "release": "3.53.1""#,
            r#""family": "sqlite", "release": "3.53.2""#,
        );
        std::fs::write(to.join("contract.json"), current).unwrap();
        std::env::set_current_dir(root).unwrap();
    }
}
