//! Mirror of `pietto._project.selected_input_index` (`src/pietto/_project/selected_input_index.py`, 125 lines; Pietto 191f0eed).

use std::path::{Component, PathBuf};
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_project_base::_project::path_trust::{ProjectFilesystemState, ProjectPinnedRoot};
use pyvalue::{PyError, PyErrorKind};

use crate::_project::model::ProjectInput;
use crate::_project::module_carrier::ProjectModuleIdentity;

fn value_error(message: &str) -> PyError {
    PyError {
        kind: PyErrorKind::ValueError,
        message: message.to_owned(),
    }
}

/// py: `_project/selected_input_index.py:25`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectSelectedInputEntry {
    pub identity: Arc<ProjectModuleIdentity>,
    pub position: i64,
    pub project_input: Arc<ProjectInput>,
    pub canonical_path: PathBuf,
    pub logical_leaf_state: Arc<ProjectFilesystemState>,
    pub final_target_state: Arc<ProjectFilesystemState>,
    pub final_leaf_is_symlink: bool,
    pub symlink_target: Option<pyvalue::PyStr>,
}
impl ProjectSelectedInputEntry {
    /// py: line 37 (the `TypeError`s are Rust types)
    pub fn __post_init__(&self) -> Result<(), PyError> {
        if self.position < 0 {
            return Err(value_error(
                "Selected input entry position must be a non-negative integer.",
            ));
        }
        if self.project_input.path != self.identity.path {
            return Err(value_error("Selected input entry path facts must match."));
        }
        if !self.canonical_path.is_absolute() {
            return Err(value_error(
                "Selected input canonical path must be absolute.",
            ));
        }
        if self.final_leaf_is_symlink != self.symlink_target.is_some() {
            return Err(value_error("Selected input symlink facts must agree."));
        }
        Ok(())
    }
}

/// py: `_project/selected_input_index.py:61`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectSelectedInputIndex {
    pub pinned_root: Arc<ProjectPinnedRoot>,
    pub entries: Vec<Arc<ProjectSelectedInputEntry>>,
    pub _entries_by_identity: IndexMap<Arc<ProjectModuleIdentity>, Arc<ProjectSelectedInputEntry>>,
}
impl ProjectSelectedInputIndex {
    /// `ProjectSelectedInputIndex(pinned_root=..., entries=...)`, validated, with its lookup map.
    pub fn new(
        pinned_root: Arc<ProjectPinnedRoot>,
        entries: Vec<Arc<ProjectSelectedInputEntry>>,
    ) -> Result<Self, PyError> {
        let mut index = Self {
            pinned_root,
            entries,
            _entries_by_identity: IndexMap::new(),
        };
        index.__post_init__()?;
        Ok(index)
    }
    /// py: line 70
    pub fn __post_init__(&mut self) -> Result<(), PyError> {
        if self
            .entries
            .iter()
            .enumerate()
            .any(|(i, entry)| entry.position != i as i64)
        {
            return Err(value_error(
                "Selected input index positions must be contiguous.",
            ));
        }
        let mut by_identity = IndexMap::new();
        let mut physical = std::collections::HashSet::new();
        for entry in &self.entries {
            if by_identity.contains_key(&entry.identity) {
                return Err(value_error(
                    "Selected input index logical keys must be unique.",
                ));
            }
            if physical.contains(&entry.final_target_state.physical_identity) {
                return Err(value_error(
                    "Selected input index physical identities must be unique.",
                ));
            }
            // `PurePath.relative_to` is lexical: the root's parts must prefix the entry's.
            let inside = entry
                .canonical_path
                .strip_prefix(&self.pinned_root.canonical_path)
                .is_ok_and(|relative| {
                    relative
                        .components()
                        .all(|c| matches!(c, Component::Normal(_)))
                });
            if !inside {
                return Err(value_error(
                    "Selected input index canonical paths must remain inside the root.",
                ));
            }
            by_identity.insert(entry.identity.clone(), entry.clone());
            physical.insert(entry.final_target_state.physical_identity);
        }
        self._entries_by_identity = by_identity;
        Ok(())
    }
    /// py: line 113
    pub fn find(&self, identity: &ProjectModuleIdentity) -> Option<Arc<ProjectSelectedInputEntry>> {
        self._entries_by_identity.get(identity).cloned()
    }
    /// py: line 118
    pub fn find_path(&self, path: &pyvalue::PyStr) -> Option<Arc<ProjectSelectedInputEntry>> {
        self.find(&ProjectModuleIdentity::new(path).ok()?)
    }
}
