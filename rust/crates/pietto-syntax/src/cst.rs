//! Concrete syntax tree shaped like ANTLR's parse tree: one node per grammar
//! rule invocation, children in source order, tokens as leaves.

use crate::lexer::Tok;
use crate::parser_api::is_layout;

#[derive(Clone, Copy, Debug)]
pub enum Ch {
    T(u32),
    N(u32),
}

#[derive(Debug)]
pub struct Node {
    pub rule: u16,
    /// Token index of the rule's first token (ANTLR ctx.start).
    pub start: u32,
    /// Exclusive token index where the rule ended.
    pub end: u32,
    pub parent: u32,
    pub kids: Vec<Ch>,
}

pub struct Cst<'a> {
    pub nodes: &'a [Node],
    pub t: &'a [Tok],
    pub src: &'a str,
}

pub const NO_PARENT: u32 = u32::MAX;

impl<'a> Cst<'a> {
    #[inline]
    pub fn n(&self, i: u32) -> &Node {
        &self.nodes[i as usize]
    }
    pub fn rule_of(&self, i: u32) -> u16 {
        self.n(i).rule
    }
    /// First child node of rule `r` (ANTLR getTypedRuleContext(cls, 0)).
    pub fn rule(&self, i: u32, r: u16) -> Option<u32> {
        self.n(i).kids.iter().find_map(|c| match c {
            Ch::N(k) if self.n(*k).rule == r => Some(*k),
            _ => None,
        })
    }
    pub fn rules(&self, i: u32, r: u16) -> Vec<u32> {
        self.n(i)
            .kids
            .iter()
            .filter_map(|c| match c {
                Ch::N(k) if self.n(*k).rule == r => Some(*k),
                _ => None,
            })
            .collect()
    }
    /// First terminal child of type `ty` (ANTLR getToken(ttype, 0)).
    pub fn tok(&self, i: u32, ty: u16) -> Option<u32> {
        self.n(i).kids.iter().find_map(|c| match c {
            Ch::T(k) if self.t[*k as usize].ty == ty => Some(*k),
            _ => None,
        })
    }
    pub fn has_tok(&self, i: u32, ty: u16) -> bool {
        self.tok(i, ty).is_some()
    }
    pub fn toks_text(&self, i: u32) -> Vec<(u32, &'a str)> {
        self.n(i)
            .kids
            .iter()
            .filter_map(|c| match c {
                Ch::T(k) => Some((*k, self.t[*k as usize].text(self.src))),
                _ => None,
            })
            .collect()
    }
    pub fn text(&self, i: u32) -> String {
        let n = self.n(i);
        let mut s = String::new();
        for k in n.start..n.end {
            s.push_str(self.t[k as usize].text(self.src));
        }
        s
    }
    pub fn kid_count(&self, i: u32) -> usize {
        self.n(i).kids.len()
    }
    pub fn tk(&self, k: u32) -> &Tok {
        &self.t[k as usize]
    }
    pub fn tk_text(&self, k: u32) -> &'a str {
        self.t[k as usize].text(self.src)
    }
    /// Last token of the subtree that is not layout (ast_builder._last_significant_token).
    pub fn last_sig(&self, i: u32) -> Option<u32> {
        let n = self.n(i);
        let mut k = n.end;
        while k > n.start {
            k -= 1;
            if !is_layout(self.t[k as usize].ty) {
                return Some(k);
            }
        }
        None
    }
}
