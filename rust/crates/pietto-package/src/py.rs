//! The anonymous Python unions of this crate's signatures.

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LoadedRootPackageOrVerifiedRootPackage {
    LoadedRootPackage(std::sync::Arc<crate::_project::package_loader::LoadedRootPackage>),
    VerifiedRootPackage(std::sync::Arc<crate::_project::package_loader::VerifiedRootPackage>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum StrOrPath {
    Str(String),
    Path(std::path::PathBuf),
}
