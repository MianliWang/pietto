#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]
//! native: the relations that MySQL must not merge into a SELECT with a LATERAL table.
//!
//! MySQL 8.4.12 keeps the rows of a LATERAL derived table that it does not merge, one with a
//! LIMIT, until it reads the next outer row. Where a hash JOIN or a semijoin stands above that
//! read and its rows outgrow `join_buffer_size`, MySQL writes them to disk and returns them in
//! another order, and joins each to the LATERAL rows of another one (b-latjoin/raw/out/m2.log,
//! f4.log, runs/b1.log). So a SELECT with such a table reads one other table at most: a merged
//! relation that would bring a JOIN beside it is kept apart, which costs no more than the JOIN.
//! Outer JOINs and antijoins fill the table above themselves, but MySQL makes an inner JOIN of
//! an outer one where a later condition drops the rows that it fills with NULL. Then the earlier
//! of the outer JOIN and the table is kept apart from the other.
// server fault: lateral-rows-of-another-row, duplicates-over-a-lateral-table

use std::collections::{BTreeMap, BTreeSet, HashMap};

/// What a relation with `kept_apart`'s false ends in: MySQL merges no SELECT with a HAVING, but
/// takes its reader's conditions into this one, also in a view, which loses each hint
/// (raw/out/f5.log).
pub const KEPT_APART: &str = "HAVING TRUE";

/// The reads of one relation kept apart that may each stand as a copy of its SQL. MySQL computes
/// a relation that it merges for each read too; it joins no more tables than this.
pub const COPIES: usize = 61;

/// One SELECT of a statement as MySQL plans it.
#[derive(Debug, Default)]
pub struct Select {
    /// The SELECTs, earlier ones, that it reads in its FROM or in a semijoin of its conditions.
    pub reads: Vec<usize>,
    /// Whether it joins a LATERAL table that MySQL does not merge.
    pub refills: bool,
    /// Whether an inner JOIN or a semijoin brings another table into it.
    pub joins: bool,
    /// Whether it is an outer JOIN of a table.
    pub outer: bool,
    /// The outer JOINs that may fill with NULL a column that its conditions read.
    pub tested: BTreeSet<usize>,
    /// Whether MySQL merges it into its readers.
    pub merges: bool,
}

/// What a SELECT brings to a reader that MySQL merges it into.
#[derive(Default)]
struct Block {
    refilled: bool,
    joined: bool,
    outer: BTreeSet<usize>,
}

/// The SELECTs that a statement must keep MySQL from merging, each with whether MySQL must push no
/// condition into it either: the condition on a column that an outer JOIN fills with NULL, such as
/// `id = 5`, can take the JOIN its hash key, and MySQL then compares each pair of rows
/// (raw/out/f5.log).
pub fn kept_apart(selects: &[Select]) -> BTreeMap<usize, bool> {
    let mut kept = BTreeMap::new();
    // Each pass keeps one more SELECT apart.
    loop {
        match apart_with(selects, &kept) {
            Ok(found) => return found,
            Err(more) => kept.extend([more]),
        }
    }
}

/// `kept_apart` with `kept` among them, or the one to keep apart first where only a condition on
/// the columns of outer JOINs brings a JOIN beside the LATERAL table: the last of these JOINs that
/// the table is filled for, which holds those before it, or else the table before the first.
fn apart_with(
    selects: &[Select],
    kept: &BTreeMap<usize, bool>,
) -> Result<BTreeMap<usize, bool>, (usize, bool)> {
    let mut blocks: Vec<Block> = Vec::with_capacity(selects.len());
    let mut found = kept.clone();
    // The SELECT kept apart that holds an outer JOIN.
    let mut holders: HashMap<usize, usize> = HashMap::new();
    for (position, select) in selects.iter().enumerate() {
        for outer in &select.tested {
            if let Some(holder) = holders.get(outer) {
                found.insert(*holder, true);
            }
        }
        let mut block = Block {
            refilled: select.refills,
            joined: select.joins,
            outer: select.outer.then_some(position).into_iter().collect(),
        };
        for &read in &select.reads {
            let inner = &mut blocks[read];
            let dropped: Vec<usize> = (select.tested)
                .intersection(&inner.outer)
                .copied()
                .collect();
            if select.refills && inner.joined || inner.refilled && select.joins {
                found.insert(read, !dropped.is_empty());
                let outer = std::mem::take(inner).outer;
                holders.extend(outer.into_iter().map(|outer| (outer, read)));
            } else if let Some(&last) = dropped.last()
                && (select.refills || inner.refilled)
            {
                let before = (dropped.iter().rev()).find(|outer| {
                    let fills = |table: usize| {
                        selects[table].refills && blocks[table].outer.contains(outer)
                    };
                    select.refills || (0..position).any(fills)
                });
                let after = (dropped.iter().flat_map(|&outer| &selects[outer].reads))
                    .filter(|read| blocks[**read].refilled)
                    .min();
                return Err(match (before, after) {
                    (None, Some(&table)) => (table, false),
                    (before, _) => (*before.unwrap_or(&last), true),
                });
            }
            block.refilled |= inner.refilled;
            block.joined |= inner.joined || !dropped.is_empty();
            block.outer.extend(inner.outer.difference(&select.tested));
        }
        if kept.contains_key(&position) {
            let outer = std::mem::take(&mut block.outer);
            holders.extend(outer.into_iter().map(|outer| (outer, position)));
        }
        let whole = !select.merges || kept.contains_key(&position);
        blocks.push(if whole { Block::default() } else { block });
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(reads: &[usize]) -> Select {
        Select {
            reads: reads.to_vec(),
            merges: true,
            ..Select::default()
        }
    }

    #[test]
    fn a_select_with_a_lateral_table_reads_one_other_table() {
        let lateral = |reads: &[usize]| Select {
            refills: true,
            ..read(reads)
        };
        let join = |reads: &[usize]| Select {
            joins: true,
            ..read(reads)
        };
        let outer = |reads: &[usize]| Select {
            outer: true,
            ..read(reads)
        };
        let tested = |reads: &[usize], tested: &[usize]| Select {
            tested: tested.iter().copied().collect(),
            ..read(reads)
        };
        let apart = |selects: &[Select]| kept_apart(selects).into_iter().collect::<Vec<_>>();
        assert_eq!(apart(&[join(&[]), lateral(&[0])]), [(0, false)]);
        assert_eq!(apart(&[lateral(&[]), join(&[0])]), [(0, false)]);
        assert_eq!(apart(&[lateral(&[]), lateral(&[0]), read(&[1])]), []);
        assert_eq!(apart(&[outer(&[]), lateral(&[0]), read(&[1])]), []);
        // The condition makes an inner JOIN of the outer one: the earlier of the two is kept apart.
        let before = [outer(&[]), lateral(&[0]), tested(&[1], &[0])];
        assert_eq!(apart(&before), [(0, true)]);
        let after = [lateral(&[]), outer(&[0]), tested(&[1], &[1])];
        assert_eq!(apart(&after), [(0, false)]);
        let both = [
            outer(&[]),
            lateral(&[0]),
            outer(&[1]),
            tested(&[2], &[0, 2]),
        ];
        assert_eq!(apart(&both), [(0, true), (1, false)]);
        // One relation holds all outer JOINs before the table, and one the table before the others.
        let many = [
            outer(&[]),
            outer(&[0]),
            lateral(&[1]),
            tested(&[2], &[0, 1]),
        ];
        assert_eq!(apart(&many), [(1, true)]);
        let many = [
            lateral(&[]),
            outer(&[0]),
            outer(&[1]),
            tested(&[2], &[1, 2]),
        ];
        assert_eq!(apart(&many), [(0, false)]);
        // The table is not filled for the rows of an outer JOIN in a relation beside it.
        let beside = [
            outer(&[]),
            lateral(&[]),
            outer(&[1, 0]),
            tested(&[2], &[0, 2]),
        ];
        assert_eq!(apart(&beside), [(1, false)]);
        assert_eq!(
            apart(&[outer(&[]), tested(&[0], &[0]), lateral(&[1])]),
            [(1, false)]
        );
        // The condition reads what a relation kept apart for its inner JOIN fills with NULL.
        let mixed = [outer(&[]), join(&[0]), lateral(&[1]), tested(&[2], &[0])];
        assert_eq!(apart(&mixed), [(1, true)]);
        // MySQL stores the first anyway.
        let mut stored = join(&[]);
        stored.merges = false;
        assert_eq!(apart(&[stored, lateral(&[0])]), []);
    }
}
