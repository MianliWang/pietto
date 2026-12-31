//! The words of a table's or query's text and what the lineage walk took each for: an editor shows
//! them ([`LineageBuilder::worded`](super::lineage::LineageBuilder::worded)). The walk resolves a
//! name once, for the lineage and for its reader.
#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use pietto_ast::ast_nodes::{ModelItem, NodeId};

use super::lineage::{Found, Leaf, Place, Relation};

/// A line and a column, both from 1.
pub type Mark = (u32, u32);

/// A word of one module's text: the first `text` that starts at or after `from` and ends by `to`.
/// The clauses of a relation keep the names they write, not where they write them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct At {
    pub text: String,
    pub from: Mark,
    pub to: Mark,
}

/// A word and the thing it names.
#[derive(Clone, Debug)]
pub struct Word {
    pub place: Place,
    /// The node that holds the word: a read's expression.
    pub node: NodeId,
    pub at: At,
    pub names: Names,
}

/// What a word names. An [`At`] is in the word's own module.
#[derive(Clone, Debug)]
pub enum Names {
    /// A source, table, query or relation `let`, by its declaration.
    Relation(Found),
    /// The name that a clause gives the rows of a relation (`let c = customers`, `for o in
    /// orders`), and the relation, where the rows are those of one.
    Row {
        introduced: At,
        relation: Option<Found>,
    },
    /// A field of a source.
    Field(Arc<Leaf>),
    /// An output of another table or query, or of a relation `let`.
    Column {
        relation: Arc<Relation>,
        output: usize,
    },
    /// A field of an unnested list's element, which no declaration that the walk reads names, and
    /// the name that the unnesting clause gives the element.
    Element(Option<At>),
    /// An output of the relation's own SELECT, by its expression.
    Output {
        introduced: At,
        value: NodeId,
    },
    Let {
        introduced: At,
        value: NodeId,
        /// Whether it is a key that some set of its GROUP BY leaves out.
        totalled: bool,
    },
    /// A parameter of the query's header.
    Parameter(String),
    Window(At),
    Constant(Found),
    Enum(Found),
    /// A member of an enum.
    Member(Found),
    /// A path, a dimension or a measure of a model.
    Item {
        model: Found,
        item: ModelItem,
    },
    Relationship(Found),
    /// A `def`, or a function of the language where none is declared.
    Function(Option<Found>),
}
