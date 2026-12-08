//! The oracle parser's Python frames in ANTLR's long predictions (blueprint 3.5,
//! PIE-P1000 "Parser recursion limit exceeded").
//!
//! The 0.2.3 parser is ANTLR's Python runtime under CPython's recursion limit
//! of 1000 frames. Its descent costs one frame per rule ([`crate::parser::MAX_RULE_DEPTH`]
//! bounds that), but six decisions read a whole nested expression ahead, and the
//! closure after the expression's last token pops every rule the token ends at
//! one recursion per ATN state it passes (`closureCheckingStopState` and
//! `closure_`): far more than the descent. This module counts those frames on the
//! parsed tree, as measured on 3.13.13 in a cold process (stage2/prep/syntaxdepth:
//! `predict.py`, `model.py`), from the ATN facts in [`crate::frames_table`]:
//!
//! frames = (decision rule depth + 4) + K + pops + 2 E
//!
//! where the rule's frame is its depth + 2 (`_parse_source` is frame 2, `script`
//! depth 1), `adaptivePredict` adds two, K is the per-decision overhead
//! (`execATN` .. `closure`, and the configuration set's `add` at the leaf), pops
//! the 2L + 1 frames per rule left, and E the walk to the next token in the rule
//! the climb stops in.

use crate::cst::{Ch, NO_PARENT, Node};
use crate::frames_table::POPS;
use crate::lexer::Tok;
use crate::tokens::*;

/// CPython's recursion limit: a frame deeper than this raises `RecursionError`.
const LIMIT: usize = 1000;

/// A decision that reads ahead: its rule node, the window of tokens whose
/// closures it computes, the node whose rule meets the window's call arguments
/// (its other alternatives meet them in sibling rules), and its overheads.
struct Prediction {
    node: u32,
    first: usize,
    last: usize,
    call: Option<u32>,
    full: bool,
    /// K for a climb that stays inside the decision rule, and for one that
    /// leaves it (full context only).
    k_inner: usize,
    k_past: usize,
}

/// The first token (in parse order) at which the oracle's parse runs out of
/// frames in a long prediction, if any: the token where its decision started.
/// `guessed`: the parse is clean, so the oracle's guess of a qualify call that a
/// window follows stands (`parser_api._GUESSES`); otherwise it parsed again with
/// ANTLR deciding.
pub fn prediction_overflow(nodes: &[Node], t: &[Tok], guessed: bool) -> Option<usize> {
    prediction_frames(nodes, t, guessed)
        .into_iter()
        .filter(|&(_, _, frames, _)| frames > LIMIT)
        .map(|(_, start, _, _)| start)
        .min()
}

/// Each long prediction's decision rule, start token, deepest frame, and
/// whether that frame's closure climbed out of the decision rule.
pub fn prediction_frames(
    nodes: &[Node],
    t: &[Tok],
    guessed: bool,
) -> Vec<(u16, usize, usize, bool)> {
    let tree = Tree::new(nodes, t);
    let mut out = Vec::new();
    for p in tree.predictions(guessed) {
        let at = tree.depth[p.node as usize] + 4;
        let (mut inner, mut past) = (0usize, None::<usize>);
        for i in p.first..=p.last.min(t.len() - 1) {
            let (chain, left) = tree.climb(i, &p);
            if left {
                past = Some(past.map_or(chain, |x| x.max(chain)));
            } else {
                inner = inner.max(chain);
            }
        }
        let inner = at + p.k_inner + inner;
        let past = past.map_or(0, |c| at + p.k_past + c);
        let node = &nodes[p.node as usize];
        out.push((
            node.rule,
            node.start as usize,
            inner.max(past),
            past > inner,
        ));
    }
    out
}

struct Tree<'a> {
    nodes: &'a [Node],
    t: &'a [Tok],
    /// Rule depth (script 1); the virtual root is 0.
    depth: Vec<usize>,
    /// The node a token is a child of.
    owner: Vec<u32>,
}

impl<'a> Tree<'a> {
    fn new(nodes: &'a [Node], t: &'a [Tok]) -> Tree<'a> {
        let mut depth = vec![0usize; nodes.len()];
        let mut owner = vec![NO_PARENT; t.len()];
        for (i, n) in nodes.iter().enumerate() {
            // Nodes are pushed parent first.
            if n.parent != NO_PARENT {
                depth[i] = depth[n.parent as usize] + 1;
            }
            for k in &n.kids {
                if let Ch::T(k) = k {
                    owner[*k as usize] = i as u32;
                }
            }
        }
        Tree {
            nodes,
            t,
            depth,
            owner,
        }
    }

    fn ty(&self, i: usize) -> u16 {
        self.t.get(i).map_or(EOF, |t| t.ty)
    }

    /// The RPAREN that closes the LPAREN at `i`.
    fn close(&self, i: usize) -> usize {
        let mut k = 0i64;
        for j in i..self.t.len() {
            k += (self.ty(j) == LPAREN) as i64 - (self.ty(j) == RPAREN) as i64;
            if k == 0 {
                return j;
            }
        }
        self.t.len() - 1
    }

    /// The token after a dotted name that starts at `i`.
    fn after_name(&self, mut i: usize) -> usize {
        i += 1;
        while self.ty(i) == DOT {
            i += 2;
        }
        i
    }

    /// The node of a rule in `rules` that starts at token `i`, below `node`.
    fn kid_at(&self, node: u32, i: usize, rules: &[u16]) -> Option<u32> {
        let mut n = node;
        loop {
            let kid = self.nodes[n as usize].kids.iter().find_map(|c| match c {
                Ch::N(k) => {
                    let m = &self.nodes[*k as usize];
                    ((m.start as usize) <= i && i < m.end as usize).then_some(*k)
                }
                Ch::T(_) => None,
            })?;
            let m = &self.nodes[kid as usize];
            if m.start as usize == i && rules.contains(&m.rule) {
                return Some(kid);
            }
            n = kid;
        }
    }

    fn predictions(&self, guessed: bool) -> Vec<Prediction> {
        let mut out = Vec::new();
        for (i, n) in self.nodes.iter().enumerate() {
            let node = i as u32;
            let s = n.start as usize;
            if n.parent == NO_PARENT || s >= self.t.len() {
                continue;
            }
            let sll = |first: usize, last: usize, call: Option<u32>, k: usize| Prediction {
                node,
                first,
                last,
                call,
                full: false,
                k_inner: k,
                k_past: k,
            };
            match n.rule {
                // A window item or an item list: read to past the call's `)`.
                RULE_selectLine if self.ty(s + 1) == ASSIGN => {
                    let l = self.after_name(s + 2);
                    if self.ty(l) == LPAREN {
                        let call = self.kid_at(node, l, &[RULE_callArguments, RULE_callSuffix]);
                        out.push(sll(s, self.close(l) + 1, call, 8));
                    }
                }
                RULE_qualifyPrimaryExpression if self.ty(s) == ANY && self.ty(s + 1) == LPAREN => {
                    let call = self.kid_at(node, s, &[RULE_anyExpression]).or_else(|| {
                        self.kid_at(node, s + 1, &[RULE_qualifyCallSuffix, RULE_callSuffix])
                    });
                    out.push(sll(s, self.close(s + 1) + 1, call, 7));
                }
                // A window call or a plain call: guessed when a window tail follows.
                RULE_qualifyPrimaryExpression => {
                    let l = self.after_name(s);
                    if self.ty(l) == LPAREN {
                        let end = self.close(l);
                        let guess = guessed
                            && l == s + 1
                            && self.ty(s) == IDENTIFIER
                            && matches!(self.ty(end + 1), FROM | IGNORE | RESPECT | WINDOW);
                        if !guess {
                            let call =
                                self.kid_at(node, l, &[RULE_qualifyCallSuffix, RULE_callSuffix]);
                            out.push(sll(s, end + 1, call, 7));
                        }
                    }
                }
                // `any(... for x in t)` or a call with a generator: full context.
                RULE_primaryExpression if self.ty(s) == ANY && self.ty(s + 1) == LPAREN => {
                    out.push(Prediction {
                        node,
                        first: s,
                        last: self.close(s + 1) + 1,
                        call: self
                            .kid_at(node, s, &[RULE_anyExpression])
                            .or_else(|| self.kid_at(node, s + 1, &[RULE_callArguments])),
                        full: true,
                        k_inner: 4,
                        k_past: 19,
                    });
                }
                // An argument after ORDER BY items: an order item or an argument,
                // decided with full context at its comma.
                RULE_callArguments => {
                    let mut ordered = false;
                    for c in &n.kids {
                        match c {
                            Ch::N(k) if self.nodes[*k as usize].rule == RULE_orderItem => {
                                ordered = true
                            }
                            Ch::T(k) if ordered && self.ty(*k as usize) == COMMA => {
                                out.push(Prediction {
                                    node,
                                    first: *k as usize,
                                    last: n.end as usize,
                                    call: Some(node),
                                    full: true,
                                    k_inner: 7,
                                    k_past: 7,
                                });
                                break;
                            }
                            _ => {}
                        }
                    }
                }
                // The header-line and block forms share the signature.
                RULE_functionDefinition => {
                    if let Some(colon) = n.kids.iter().find_map(|c| match c {
                        Ch::T(k) if self.ty(*k as usize) == COLON => Some(*k as usize),
                        _ => None,
                    }) {
                        out.push(sll(s, colon + 1, None, 7));
                    }
                }
                // A plain, an `ensure` and a block type definition share the type.
                RULE_typeDefinition => {
                    if let Some(ty) = n.kids.iter().find_map(|c| match c {
                        Ch::N(k) if self.nodes[*k as usize].rule == RULE_typeExpression => {
                            Some(self.nodes[*k as usize].end as usize)
                        }
                        _ => None,
                    }) {
                        out.push(sll(s, ty, None, 7));
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// Whether `a` is not the first child of its rule among its parent's children.
    fn later(&self, p: u32, a: u32) -> bool {
        let rule = self.nodes[a as usize].rule;
        self.nodes[p as usize]
            .kids
            .iter()
            .find_map(|c| match c {
                Ch::N(k) if self.nodes[*k as usize].rule == rule => Some(*k != a),
                _ => None,
            })
            .unwrap_or(false)
    }

    /// The deepest frame of the closure after token `i`, above its first
    /// `closureCheckingStopState`, and whether it climbed out of the decision rule.
    fn climb(&self, i: usize, p: &Prediction) -> (usize, bool) {
        let mut a = self.owner[i];
        if a == NO_PARENT
            || !matches!(self.nodes[a as usize].kids.last(), Some(Ch::T(k)) if *k as usize == i)
        {
            return (0, false);
        }
        let (mut chain, mut deepest, mut left) = (0usize, 0usize, false);
        loop {
            if a == p.node {
                if !p.full {
                    break;
                }
                left = true;
            }
            let up = self.nodes[a as usize].parent;
            if up == NO_PARENT || self.nodes[up as usize].parent == NO_PARENT {
                break;
            }
            let (pr, ar) = (self.nodes[up as usize].rule, self.nodes[a as usize].rule);
            let later = self.later(up, a);
            let wide = p.call == Some(up);
            // Each rule the closure returns to walks its other paths too.
            deepest = deepest.max(chain + self.walk(up, ar, later, wide));
            // After ORDER BY items an argument is also an order item to the closure.
            if ar == RULE_expression
                && matches!(pr, RULE_callArguments | RULE_callSuffix)
                && self.nodes[up as usize].kids.iter().any(
                    |c| matches!(c, Ch::T(k) if self.ty(*k as usize) == ORDER && (*k as usize) < i),
                )
            {
                let (lo, xo) = pop(RULE_orderItem, RULE_expression, false);
                deepest = deepest.max(chain + xo.max(0) as usize);
                let via = chain + 2 * lo.max(0) as usize + 1;
                deepest = deepest.max(via + self.walk(up, RULE_orderItem, true, wide));
                break;
            }
            let (l, _) = pop(pr, ar, later);
            if l < 0 {
                break;
            }
            chain += 2 * l as usize + 1;
            if up == p.node && !p.full {
                break;
            }
            a = up;
        }
        (deepest.max(chain), left)
    }

    /// X after a child of rule `child` in `parent`; in the window's own call
    /// arguments, the most over the rules its alternatives read them in.
    fn walk(&self, parent: u32, child: u16, later: bool, wide: bool) -> usize {
        let mut e = pop(self.nodes[parent as usize].rule, child, later).1;
        if wide {
            let alternatives: &[(u16, u16)] = match child {
                RULE_orderItem => &[
                    (RULE_callArguments, RULE_orderItem),
                    (RULE_callSuffix, RULE_orderItem),
                ],
                _ => &[
                    (RULE_callArguments, RULE_expression),
                    (RULE_callSuffix, RULE_expression),
                    (RULE_anyExpression, RULE_expression),
                    (RULE_qualifyCallSuffix, RULE_qualifyExpression),
                ],
            };
            for &(q, c) in alternatives {
                e = e.max(pop(q, c, later).1);
            }
        }
        e.max(0) as usize
    }
}

/// (L, E) of a rule invocation; (-1, -1) for one the grammar never makes.
fn pop(parent: u16, child: u16, later: bool) -> (i8, i8) {
    POPS.binary_search_by_key(&(parent, child, later), |r| (r.0, r.1, r.2))
        .map_or((-1, -1), |k| (POPS[k].3, POPS[k].4))
}
