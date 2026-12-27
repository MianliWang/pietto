//! What the proofs of a statement rely on: the declared facts of the stored data that the
//! compiler itself cannot prove.
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]

use std::sync::Arc;

use pietto_ast::ast_nodes::{Id, SourceDef, UniqueDef};

/// How a statement relies on a fact: a closed list, in the words of `emit-sql --kind check` and in
/// the order in which the roles of one fact stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PremiseRole {
    /// The statement reads a field that is never None.
    Read,
    /// An aggregate reads each input row once, although a JOIN may repeat rows.
    FanOut,
    /// A path of a model reaches one row, or a measure reads each row of its relation once.
    Measure,
    /// The order of a `first` or `last` has no ties.
    OrderedValue,
    /// The rows that tie on an order cannot change the result.
    TotalOrder,
    /// The order in which `collect` keeps its rows has no ties, so two lists of the same rows are
    /// equal.
    CollectOrder,
    /// One joined row is the latest of an asof JOIN.
    Asof,
    /// A sum stays in the target's range because a key bounds how many rows it adds.
    SumBound,
    /// The database compares the Text of a field under the collation that a contract declares.
    Compare,
    /// It sorts by the field.
    Order,
    /// It makes groups or finds the different values by the field.
    Group,
}

impl PremiseRole {
    pub const ALL: [Self; 11] = [
        Self::Read,
        Self::FanOut,
        Self::Measure,
        Self::OrderedValue,
        Self::TotalOrder,
        Self::CollectOrder,
        Self::Asof,
        Self::SumBound,
        Self::Compare,
        Self::Order,
        Self::Group,
    ];

    #[must_use]
    pub fn value(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::FanOut => "fan_out",
            Self::Measure => "measure",
            Self::OrderedValue => "ordered_value",
            Self::TotalOrder => "total_order",
            Self::CollectOrder => "collect_order",
            Self::Asof => "asof",
            Self::SumBound => "sum_bound",
            Self::Compare => "compare",
            Self::Order => "order",
            Self::Group => "group",
        }
    }
}

/// One relied fact, and its roles in the order of [`PremiseRole`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reliance<S> {
    pub subject: S,
    pub roles: Vec<PremiseRole>,
}

/// Record that a proof which succeeded relies on `subject`.
pub fn rely<S: PartialEq>(reliances: &mut Vec<Reliance<S>>, subject: S, role: PremiseRole) {
    match reliances.iter_mut().find(|item| item.subject == subject) {
        Some(found) => add_role(&mut found.roles, role),
        None => reliances.push(Reliance {
            subject,
            roles: vec![role],
        }),
    }
}

/// Add `role` to `roles`, which has each once, in the order of [`PremiseRole`].
pub fn add_role(roles: &mut Vec<PremiseRole>, role: PremiseRole) {
    if let Err(at) = roles.binary_search(&role) {
        roles.insert(at, role);
    }
}

/// A `unique(...)` of the shape of a source.
pub type SourceKey = (Id<SourceDef>, Id<UniqueDef>);

/// The declared `unique(...)` keys that one fact rests on, in the order of their first use; none
/// for a fact that holds in every state of the data.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Relied(Option<Arc<[SourceKey]>>);

impl From<SourceKey> for Relied {
    fn from(key: SourceKey) -> Self {
        Self(Some(Arc::from([key])))
    }
}

impl Relied {
    #[must_use]
    pub fn keys(&self) -> &[SourceKey] {
        self.0.as_deref().unwrap_or_default()
    }

    /// The keys of a fact that rests on both.
    #[must_use]
    pub fn and(&self, other: &Self) -> Self {
        let keys = self.keys();
        let more: Vec<SourceKey> = (other.keys().iter())
            .filter(|key| !keys.contains(key))
            .copied()
            .collect();
        if more.is_empty() {
            return self.clone();
        }
        if keys.is_empty() {
            return other.clone();
        }
        Self(Some(keys.iter().copied().chain(more).collect()))
    }
}
