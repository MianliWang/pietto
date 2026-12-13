//! The anonymous Python unions of this crate's signatures.

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum StrOrPath {
    Str(String),
    Path(std::path::PathBuf),
}
