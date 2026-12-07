//! The anonymous unions of this crate's generated skeleton (tools/skeleton).
#![allow(
    non_camel_case_types,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)]

#[cfg(unix)]
#[derive(Debug, Clone)]
pub enum DeliveryOrSavedScopeEnd {
    Delivery(std::sync::Arc<crate::_project::project_job_replay::Delivery>),
    SavedScopeEnd(std::sync::Arc<crate::_project::project_job_replay::SavedScopeEnd>),
}

#[cfg(unix)]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum IssuedOrWaiting {
    Issued(std::sync::Arc<crate::_project::project_job_delivery::Issued>),
    Waiting(std::sync::Arc<crate::_project::project_job_delivery::Waiting>),
}
