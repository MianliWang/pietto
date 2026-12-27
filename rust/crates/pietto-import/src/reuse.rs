//! A project that a converted report joins: its sources are imported, and the equalities of a JOIN
//! that are a relationship's whole body are written as the relationship's call.
use std::collections::{BTreeMap, BTreeSet};

/// The kinds of a declaration that a module imports, as `import` spells them.
pub(crate) const SOURCE: &str = "source";
pub(crate) const RELATIONSHIP: &str = "relationship";

/// A declaration by its module and name.
pub type Declared = (String, String);

/// What the new module reads of the project.
#[derive(Debug, Default)]
pub struct Project {
    /// One for each of the importer's sources, in their order.
    pub tables: Vec<Table>,
    pub relationships: Vec<Relationship>,
    /// The declarations that the new module holds itself, as formatted Pietto text, and their names.
    pub declarations: String,
    pub names: BTreeSet<String>,
}

/// The project's side of one source.
#[derive(Debug)]
pub struct Table {
    pub declared: Declared,
    pub shape: Declared,
    /// One of [`Project::declarations`], which needs no import.
    pub own: bool,
}

/// A relationship of two rows whose body is only equalities of their fields.
#[derive(Debug)]
pub struct Relationship {
    pub declared: Declared,
    pub shapes: [Declared; 2],
    /// Each a field of the first row and the field of the second that it equals.
    pub equalities: BTreeSet<(String, String)>,
    /// As [`Table::own`].
    pub own: bool,
}

impl Relationship {
    /// Whether the call takes (`one`, `other`) in that order, or the other way round; None where
    /// the equalities `pairs`, each a field of `one` and one of `other`, are not its whole body.
    fn takes(
        &self,
        one: &Declared,
        other: &Declared,
        pairs: &BTreeSet<(String, String)>,
    ) -> Option<bool> {
        let [first, second] = &self.shapes;
        let turned = || pairs.iter().map(|(a, b)| (b.clone(), a.clone())).collect();
        if (first, second) == (one, other) && self.equalities == *pairs {
            Some(true)
        } else if (first, second) == (other, one) && self.equalities == turned() {
            Some(false)
        } else {
            None
        }
    }
}

impl Project {
    /// The relationships whose body is exactly `pairs`, each with whether `one` is its first row.
    pub(crate) fn relationships(
        &self,
        one: usize,
        other: usize,
        pairs: &BTreeSet<(String, String)>,
    ) -> Vec<(usize, bool)> {
        let (Some(one), Some(other)) = (self.tables.get(one), self.tables.get(other)) else {
            return Vec::new();
        };
        let found = self.relationships.iter().enumerate();
        found
            .filter_map(|(i, r)| Some((i, r.takes(&one.shape, &other.shape, pairs)?)))
            .collect()
    }

    /// A source or a relationship, and whether the new module declares it itself.
    pub(crate) fn declaration(&self, kind: &str, index: usize) -> Option<(&Declared, bool)> {
        if kind == SOURCE {
            self.tables.get(index).map(|t| (&t.declared, t.own))
        } else {
            (self.relationships.get(index)).map(|r| (&r.declared, r.own))
        }
    }

    /// What stands before the query: the import statements of the declarations that it `reads`,
    /// one for each module, the sources first, and the module's own declarations.
    pub(crate) fn head(&self, reads: &BTreeMap<(&'static str, usize), String>) -> String {
        let mut text = String::new();
        for wanted in [SOURCE, RELATIONSHIP] {
            let mut modules: BTreeMap<&str, Vec<String>> = BTreeMap::new();
            for ((kind, index), local) in reads.iter().filter(|((kind, _), _)| *kind == wanted) {
                let Some(((module, name), false)) = self.declaration(kind, *index) else {
                    continue;
                };
                let renamed = if name == local {
                    String::new()
                } else {
                    format!(" as {local}")
                };
                let items = modules.entry(module).or_default();
                items.push(format!("{kind} {name}{renamed}"));
            }
            for (module, items) in modules {
                // A selected path holds no backslash; a quote needs one.
                let path = module.replace('"', "\\\"");
                text.push_str(&format!("from \"{path}\" import {}\n", items.join(", ")));
            }
        }
        text + &self.declarations + "\n"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declared(name: &str) -> Declared {
        ("types.pietto".to_owned(), name.to_owned())
    }

    fn pairs(list: &[(&str, &str)]) -> BTreeSet<(String, String)> {
        list.iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect()
    }

    #[test]
    fn only_the_whole_body_in_either_order_is_a_call() {
        let relationship = |name, one, other, list: &[(&str, &str)]| Relationship {
            declared: declared(name),
            shapes: [declared(one), declared(other)],
            equalities: pairs(list),
            own: false,
        };
        let table = |shape| Table {
            declared: declared("rows"),
            shape: declared(shape),
            own: false,
        };
        let project = Project {
            tables: vec![table("Line"), table("Stock"), table("Line")],
            relationships: vec![
                relationship(
                    "LineStock",
                    "Line",
                    "Stock",
                    &[("part", "p"), ("supplier", "s")],
                ),
                relationship("LinePart", "Line", "Stock", &[("part", "p")]),
                relationship("SamePart", "Line", "Line", &[("part", "part")]),
            ],
            ..Project::default()
        };
        let both = [("part", "p"), ("supplier", "s")];
        assert_eq!(project.relationships(0, 1, &pairs(&both)), [(0, true)]);
        let turned = [("p", "part"), ("s", "supplier")];
        assert_eq!(project.relationships(1, 0, &pairs(&turned)), [(0, false)]);
        assert_eq!(project.relationships(0, 1, &pairs(&both[..1])), [(1, true)]);
        assert_eq!(project.relationships(0, 1, &pairs(&both[1..])), []);
        assert_eq!(
            project.relationships(0, 2, &pairs(&[("part", "part")])),
            [(2, true)]
        );
        assert_eq!(project.relationships(0, 1, &pairs(&[])), []);
    }

    #[test]
    fn a_module_is_imported_from_once_and_renames_what_its_name_would_hide() {
        let table = |module: &str, name: &str, own| Table {
            declared: (module.to_owned(), name.to_owned()),
            shape: declared("Row"),
            own,
        };
        let project = Project {
            tables: vec![
                table("types.pietto", "orders", false),
                table("a \"b\".pietto", "rows", false),
                table("types.pietto", "lines", false),
                table("new.pietto", "parts", true),
            ],
            relationships: vec![Relationship {
                declared: declared("Same"),
                shapes: [declared("Row"), declared("Row")],
                equalities: pairs(&[]),
                own: false,
            }],
            declarations: "source parts: Row = x\n".to_owned(),
            names: BTreeSet::new(),
        };
        let names = ["orders", "rows_2", "lines", "parts"].map(str::to_owned);
        let mut reads: BTreeMap<_, _> = (names.into_iter().enumerate())
            .map(|(index, name)| ((SOURCE, index), name))
            .collect();
        reads.insert((RELATIONSHIP, 0), "Same".to_owned());
        assert_eq!(
            project.head(&reads),
            "from \"a \\\"b\\\".pietto\" import source rows as rows_2\n\
             from \"types.pietto\" import source orders, source lines\n\
             from \"types.pietto\" import relationship Same\n\
             source parts: Row = x\n\n"
        );
    }
}
