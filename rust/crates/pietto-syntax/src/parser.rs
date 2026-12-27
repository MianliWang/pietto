#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]
#![allow(
    clippy::result_unit_err,
    clippy::too_many_arguments,
    clippy::wrong_self_convention
)] // `R` fails with the reason in the parser state; rule helpers keep ANTLR's arguments and names
//! Recursive-descent parser for grammar/Pietto.g4 that builds an ANTLR-shaped CST.
//! Multi-alternative rules whose ANTLR decision needs long lookahead are decided by
//! speculative parsing of every alternative (`choose`): the alternative that gets
//! furthest wins, a tie of failures is a no-viable-alternative error at that token.

mod blocks;

use crate::cst::{Ch, NO_PARENT, Node};
use crate::follow::call_follow;
use crate::lexer::Tok;
use crate::sets::*;
use crate::tokens::*;
use std::any::Any;
use std::collections::HashMap;

pub type R = Result<(), ()>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FailKind {
    /// match/sync failure: "Unexpected X; expected ...".
    Mismatch,
    /// adaptivePredict failure.
    NoViable,
    /// H1: DefaultErrorStrategy.reportUnwantedToken (single-token deletion, loop-back sync).
    Unwanted,
    /// H1: DefaultErrorStrategy.reportMissingToken (single-token insertion).
    Missing,
    /// The rule nesting passed [`MAX_RULE_DEPTH`] at token `at`: the parse
    /// stops (py: `RecursionError` in the parser, PIE-P1000).
    TooDeep,
}

/// The deepest rule nesting the parser enters (blueprint 3.5): the parse
/// stops past it, as the oracle's parser runs out of Python frames. ANTLR's
/// long predictions, whose closures climb far above the nesting, are counted
/// on the parsed tree ([`crate::frames`]).
/// shortcut: a fixed bound calibrated by tools/syntax/depth_probe.py that keeps 127 frames for the predictions at the deepest rule, so it only over-refuses (R-CPY: parentheses, calls, in-lists); count those predictions as `frames` does to close the band.
pub const MAX_RULE_DEPTH: usize = 872;

/// H1 counters: where the probe's imitation of DefaultErrorStrategy is known to be
/// inexact, and how often the pass restarted to learn an insertion decision.
pub const ST_INLINE_FRAMES: usize = 0;
pub const ST_NO_DELETION: usize = 1;
pub const ST_DELETION_SKIPPED: usize = 2;
pub const ST_RESTARTS: usize = 3;
/// H1: how often a rule method parsed again from its start instead of the pass
/// restarting ([`P::rule`]).
pub const ST_RESUMES: usize = 4;
/// Tokens matched, speculation included, over every pass: the parse's work.
pub const ST_STEPS: usize = 5;

#[derive(Clone, Debug)]
pub struct Fail {
    pub kind: FailKind,
    /// Offending token index.
    pub at: usize,
    /// Decision start token (NoViable only).
    pub start: usize,
    pub expected: TS,
    pub ctx: u16,
    pub parent_ctx: u16,
    /// The failure is a token or token-set match (ANTLR recoverInline), not a sync.
    pub matched: bool,
    /// Which decision of `ctx` failed, where recovery must tell two apart (ANTLR keys
    /// `lastErrorStates` by ATN state): 0, or [`SITE_LIST`].
    pub site: u16,
}

/// [`Fail::site`] of a `(COMMA item)* COMMA? end` decision.
pub const SITE_LIST: u16 = 1;

/// What may follow a declaration of `script` without a sync: a declaration, a NEWLINE or
/// the end.
const SCRIPT_NEXT: TS = DECLARATION.union(TS::of(&[CONSTANT_NAME, CHANGE, MODEL, NEWLINE, EOF]));

pub struct P<'a> {
    pub t: &'a [Tok],
    pub pos: usize,
    pub nodes: Vec<Node>,
    // Only open rules. Node zero, the virtual root, never enters or leaves the stack.
    stack: Vec<u32>,
    spec: u32,
    spec_fail: usize,
    /// While predicting: the furthest token a failing inner alternative reached.  ANTLR's
    /// prediction follows every inner path, so the enclosing alternative lives that long.
    spec_far: usize,
    /// While predicting: (rule depth, token) where an alternative ended its rule and
    /// the token there could not follow it.
    spec_ended: Option<(usize, usize)>,
    cand: TS,
    first: (Option<usize>, TS),
    pub fail: Option<Fail>,
    /// Fast pass: ordered choice, no error records; a failing source is parsed again slowly.
    pub fast: bool,
    /// Token index where the expression of the innermost open orderItem starts: there `exists
    /// asc` is the name `exists` sorted ascending (ANTLR's lowest ambiguous alternative).
    order_item_start: usize,
    /// Depth of slow-pass prediction (speculation that stands for ANTLR's adaptivePredict).
    predicting: u32,
    /// The next `choose` is `WORD? tail`, WORD also a name that may start the tail
    /// (`RETURN? expression`, `DISTINCT? COLON? selectLine`): both alternatives reach
    /// the one tail state, so their prediction can converge inside it.
    word_tail: bool,
    /// H1: the recovering pass, which imitates ANTLR's DefaultErrorStrategy: every rule
    /// catches, reports unless in error-recovery mode, consumes until the recovery set
    /// and returns normally; match does single-token deletion and insertion.
    pub rec: bool,
    /// DefaultErrorStrategy.errorRecoveryMode, lastErrorIndex, lastErrorStates (a rule
    /// number stands for the ATN state).
    err_mode: bool,
    last_err_index: Option<usize>,
    last_err_states: Vec<(u16, u16)>,
    /// H1: every error reported, in report order (SyntaxErrorReporter.errors).
    pub errors: Vec<Fail>,
    /// H1: single-token insertion decisions (position, rule, viable), learnt by restarts.
    pub ins: Vec<(usize, u16, bool)>,
    /// H1: an insertion taken on trust; the next action at that position proves it.
    pending_ins: Option<(usize, u16)>,
    /// H1: an insertion turned out not viable; the pass restarts with what it learnt.
    pub abort: bool,
    /// H1: single-token deletions at a decision the method has already passed: (position,
    /// rule, expected set), learnt by restarts and applied when the parse reaches the
    /// position in that rule again, as the sync before the decision does.
    pub del: Vec<(usize, u16, usize, TS)>,
    /// The deletions this pass has applied, in order, and as a set (each lookup was a scan:
    /// a body of n deleted lines replayed was cubic).
    del_done: Vec<usize>,
    del_applied: std::collections::HashSet<usize>,
    /// Indexes of `ins` and `del` by what they are looked up by.
    ins_at: HashMap<(usize, u16), bool>,
    del_at: HashMap<(usize, u16, usize), usize>,
    /// H1: the pass where each open rule method started ([`P::rule`]).
    resume_at: Vec<Resume>,
    /// H1: rule methods parsed again and passes restarted left before the pass gives up.
    budget: u32,
    /// Each decision's speculative reads ([`P::decide`]).
    decided: HashMap<DecisionKey, Decided>,
    pub stats: [u32; 6],
    /// The token where the rule nesting passed [`MAX_RULE_DEPTH`]; from then on
    /// every lookahead is EOF, so the parse unwinds without going deeper.
    deep: Option<usize>,
}

#[derive(Clone, Copy)]
struct Mark {
    pos: usize,
    nodes: usize,
    stack: usize,
    kids: usize,
}

/// H1: the pass's state where a rule method starts, but for what it has learnt.
struct Resume {
    mark: Mark,
    top: u32,
    ins: usize,
    del: usize,
    errors: usize,
    del_done: usize,
    err_mode: bool,
    last_err_index: Option<usize>,
    last_err_states: Vec<(u16, u16)>,
    fail: Option<Fail>,
    pending_ins: Option<(usize, u16)>,
    cand: TS,
    order_item_start: usize,
    word_tail: bool,
    spec_ended: Option<(usize, usize)>,
    spec_fail: usize,
    spec_far: usize,
    stats: [u32; 4],
}

/// What a decision's speculative reads depend on: its call site, what its alternatives
/// capture (`args`), the position and the parser state speculation reads.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct DecisionKey {
    line: u32,
    column: u32,
    args: u32,
    pos: usize,
    depth: usize,
    order_item_start: usize,
    err_mode: bool,
    abort: bool,
    predicting: bool,
    word_tail: bool,
}

/// A decision's speculative reads: their result and what they leave behind.
struct Decided {
    value: Box<dyn Any>,
    far: usize,
    ended: Option<Option<(usize, usize)>>,
    first: TS,
    cand: TS,
    order_item_start: usize,
    word_tail: bool,
}

/// `spec_ended` while a decision is read: nothing set it.
const UNSET: (usize, usize) = (usize::MAX, usize::MAX);

/// The tokens an alternative consumed, each with its rule path ([`P::consumed_paths`]).
type Paths = Vec<(u32, Vec<(u16, u32)>)>;

/// `choose`'s prediction: how far each alternative reads, whether it died where its rule
/// ended, the tokens it consumed with their rule paths (a `WORD? tail` decision), the
/// first set, and whether the decision is `WORD? tail`.
#[derive(Clone)]
struct Predicted {
    reach: Vec<usize>,
    ended: Vec<bool>,
    paths: Vec<Paths>,
    first: TS,
    word_tail: bool,
}

impl<'a> P<'a> {
    pub fn new(t: &'a [Tok]) -> P<'a> {
        // A virtual root lets `script` attach to something.
        let mut nodes = Vec::with_capacity(t.len());
        nodes.push(Node {
            rule: u16::MAX,
            start: 0,
            end: 0,
            parent: NO_PARENT,
            kids: Vec::new(),
        });
        P {
            t,
            pos: 0,
            nodes,
            stack: Vec::new(),
            spec: 0,
            spec_fail: 0,
            spec_far: 0,
            spec_ended: None,
            cand: TS::EMPTY,
            first: (None, TS::EMPTY),
            fail: None,
            fast: true,
            order_item_start: usize::MAX,
            predicting: 0,
            word_tail: false,
            rec: false,
            err_mode: false,
            last_err_index: None,
            last_err_states: Vec::new(),
            errors: Vec::new(),
            ins: Vec::new(),
            pending_ins: None,
            abort: false,
            del: Vec::new(),
            del_done: Vec::new(),
            del_applied: Default::default(),
            ins_at: HashMap::new(),
            del_at: HashMap::new(),
            resume_at: Vec::new(),
            budget: 0,
            decided: HashMap::new(),
            stats: [0; 6],
            deep: None,
        }
    }

    // ---- H1: DefaultErrorStrategy -------------------------------------
    #[inline]
    fn live(&self) -> bool {
        self.rec && self.spec == 0
    }
    /// reportError / reportUnwantedToken / reportMissingToken: nothing in error-recovery
    /// mode, else beginErrorCondition and record.
    fn report(&mut self, f: Fail) {
        if self.err_mode {
            return;
        }
        self.err_mode = true;
        self.errors.push(f);
    }
    /// reportMatch / endErrorCondition.
    fn end_error_condition(&mut self) {
        self.err_mode = false;
        self.last_err_index = None;
        self.last_err_states.clear();
    }
    fn fail_here(&self, kind: FailKind, expected: TS) -> Fail {
        let (ctx, parent_ctx) = self.ctx_rules();
        Fail {
            kind,
            at: self.pos,
            start: self.pos,
            expected,
            ctx,
            parent_ctx,
            matched: false,
            site: 0,
        }
    }
    /// An error at the position of an insertion taken on trust: the token there did not
    /// fit what follows the inserted one, so the insertion was not viable.
    fn pending_error(&mut self) -> bool {
        if let Some((p, r)) = self.pending_ins
            && p == self.pos
        {
            self.learn_insertion(p, r, false);
            self.pending_ins = None;
            self.abort = true;
            return true;
        }
        false
    }
    /// Each nested rule contributes a follow set. The script has no calling rule.
    fn recovery_set(&self) -> TS {
        let mut s = TS::EMPTY;
        for (&caller, &called) in self.stack.iter().zip(self.stack.iter().skip(1)) {
            let parent = &self.nodes[caller as usize];
            let child = self.nodes[called as usize].rule;
            s.add_set(match (parent.rule, child) {
                // The one-line and parenthesized lists call the item with different
                // follows (ANTLR's set is per call site).
                (RULE_importStatement, RULE_importItem)
                | (RULE_exportStatement, RULE_exportItem) => {
                    let paren = parent
                        .kids
                        .iter()
                        .any(|k| matches!(k, Ch::T(t) if self.t[*t as usize].ty == LPAREN));
                    TS::of(&[COMMA, if paren { RPAREN } else { NEWLINE }])
                }
                // The type name after COLON is not followed by another COLON.
                (RULE_sourceDefinition, RULE_identifier) => {
                    let typed = parent
                        .kids
                        .iter()
                        .any(|k| matches!(k, Ch::T(t) if self.t[*t as usize].ty == COLON));
                    let follow = TS::of(&[IS, ASSIGN]);
                    if typed {
                        follow
                    } else {
                        follow.union(TS::of(&[COLON]))
                    }
                }
                (parent, child) => call_follow(parent, child),
            });
        }
        s
    }
    fn consume_until(&mut self, s: TS) {
        while self.la(1) != EOF && !s.has(self.la(1)) {
            self.pos += 1;
        }
        self.cand = TS::EMPTY;
    }
    /// The catch block of a generated rule, for the innermost method holding an open
    /// frame (`d` is the stack depth before it entered its rule).
    fn catch(&mut self, d: usize, r: R, retry: impl Fn(&mut P<'a>) -> R) -> R {
        if self.spec > 0 || self.abort || self.stack.len() <= d {
            return r;
        }
        let f = match self.fail.take() {
            Some(f) => f,
            None => return r,
        };
        let frame = self.stack[d] as usize;
        if self.deletes(&f) {
            if self.nodes[frame].start as usize == self.pos {
                // sync at the decision that starts this rule: singleTokenDeletion, then
                // the decision again with the next token.
                let mut del = f.clone();
                del.kind = FailKind::Unwanted;
                self.report(del);
                self.pos += 1;
                self.end_error_condition();
                self.nodes.truncate(frame);
                self.stack.truncate(d);
                self.cand = TS::EMPTY;
                return retry(self);
            }
            // ANTLR deletes the token at this decision and decides again; the method has
            // already consumed tokens, so learn the deletion and parse again.
            if self.learn_deletion(f.ctx, f.expected) {
                return Err(());
            }
            self.stats[ST_NO_DELETION] += 1;
        }
        let state = (f.ctx, f.site);
        self.report(f);
        // recover
        if self.last_err_index == Some(self.pos)
            && self.last_err_states.contains(&state)
            && self.la(1) != EOF
        {
            self.pos += 1;
        }
        self.last_err_index = Some(self.pos);
        self.last_err_states.push(state);
        let set = self.recovery_set();
        self.consume_until(set);
        if self.stack.len() > d + 1 {
            // An inline frame (a rule this method enters itself) would return to its
            // parent here; the probe leaves the whole method instead.
            self.stats[ST_INLINE_FRAMES] += 1;
        }
        while self.stack.len() > d {
            self.exit()?;
        }
        Ok(())
    }
    /// The sync at the token where `f` failed deletes it (ANTLR's singleTokenDeletion, or
    /// a report and a resync at a loop back).
    fn deletes(&self, f: &Fail) -> bool {
        !f.matched
            && !self.err_mode
            && f.at == self.pos
            && (f.expected.has(self.la(2)) || self.at_loop_back(f.ctx))
            && self.la(1) != EOF
    }
    /// `(COMMA item)* COMMA? end`, `first` starting an item: ANTLR predicts the loop on
    /// two tokens, so a COMMA before neither is NoViable at the second; in error-recovery
    /// mode the sync before the loop does nothing, so a token that is neither COMMA nor
    /// `end` is NoViable at once (no single-token deletion as a match makes).
    /// `Ok(true)`: another item follows the COMMA.
    fn list_next(&mut self, first: TS, end: u16) -> Result<bool, ()> {
        let ends = TS::of(&[COMMA, end]);
        let start = self.pos;
        if self.is(COMMA) {
            if self.la(2) == end {
                return Ok(false);
            }
            if first.has(self.la(2)) {
                return Ok(true);
            }
            return self.list_no_viable(start, start + 1, ends);
        }
        if self.err_mode && !self.is_in(ends) {
            return self.list_no_viable(start, start, ends);
        }
        Ok(false)
    }
    fn list_no_viable(&mut self, start: usize, at: usize, ends: TS) -> Result<bool, ()> {
        let r = self.no_viable(start, at, ends);
        if let Some(f) = self.fail.as_mut()
            && f.kind == FailKind::NoViable
            && (f.start, f.at) == (start, at)
        {
            f.site = SITE_LIST;
        }
        r.map(|()| false)
    }
    /// sync before a block whose alternatives start with `expected`: a single-token
    /// deletion when the token after is expected, else a mismatch in this rule.
    fn sync_block(&mut self, expected: TS) -> R {
        if !self.live() || self.abort || self.err_mode || self.is_in(expected) {
            return Ok(());
        }
        if self.pending_error() {
            return Err(());
        }
        self.cand = expected;
        if self.la(1) == EOF || !expected.has(self.la(2)) {
            return self.mismatch();
        }
        let f = self.fail_here(FailKind::Unwanted, expected);
        self.report(f);
        self.pos += 1;
        self.end_error_condition();
        self.cand = TS::EMPTY;
        Ok(())
    }
    /// A rule entered by `body` (its first action), recovering in its own frame as a
    /// generated rule method does.
    fn framed(&mut self, body: fn(&mut P<'a>) -> R) -> R {
        self.rule(body)
    }
    /// A generated rule method: `body`, recovering in its own frame.
    fn rule(&mut self, body: impl Fn(&mut P<'a>) -> R) -> R {
        self.resuming(|p| {
            let d = p.stack.len();
            let r = body(p);
            if r.is_ok() || !p.rec {
                return r;
            }
            p.catch(d, r, &body)
        })
    }
    /// `run`, a rule method or a loop iteration, as a place the H1 pass resumes at: a
    /// decision learnt past its start parses it again from the pass's state there.  The
    /// pass is deterministic up to the first position a learnt decision applies at, so this
    /// is the state a restarted pass reaches (restarting instead made a long run of errors
    /// quadratic).
    fn resuming(&mut self, run: impl Fn(&mut P<'a>) -> R) -> R {
        if !self.live() {
            return run(self);
        }
        let at = self.resume_at.len();
        let resume = self.resume_point();
        self.resume_at.push(resume);
        loop {
            let r = run(self);
            if self.abort && self.resumable(&self.resume_at[at]) {
                self.resume(at);
                continue;
            }
            self.resume_at.truncate(at);
            return r;
        }
    }
    fn resume_point(&self) -> Resume {
        let mut stats = [0; 4];
        stats.copy_from_slice(&self.stats[..4]);
        Resume {
            mark: self.mark(),
            top: Self::top(&self.stack),
            ins: self.ins.len(),
            del: self.del.len(),
            errors: self.errors.len(),
            del_done: self.del_done.len(),
            err_mode: self.err_mode,
            last_err_index: self.last_err_index,
            last_err_states: self.last_err_states.clone(),
            fail: self.fail.clone(),
            pending_ins: self.pending_ins,
            cand: self.cand,
            order_item_start: self.order_item_start,
            word_tail: self.word_tail,
            spec_ended: self.spec_ended,
            spec_fail: self.spec_fail,
            spec_far: self.spec_far,
            stats,
        }
    }
    /// Every decision learnt since `r` applies past its position (no earlier one is ever
    /// consulted again), and the frames below it stand.  A viable insertion is the proof
    /// of one taken on trust, which a pass that knows it takes alike: it never changes
    /// the path (else each operand of `union all:` after a missing NEWLINE parsed the
    /// block again from its start, quadratic).
    fn resumable(&self, r: &Resume) -> bool {
        self.deep.is_none()
            && self.spec == 0
            && self.budget > 0
            && self.stack.len() >= r.mark.stack
            && Self::top(&self.stack[..r.mark.stack]) == r.top
            && self.ins[r.ins..].iter().all(|e| e.0 > r.mark.pos || e.2)
            && self.del[r.del..].iter().all(|e| e.0 > r.mark.pos)
    }
    fn resume(&mut self, at: usize) {
        let r = &self.resume_at[at];
        let mark = r.mark;
        self.errors.truncate(r.errors);
        for i in self.del_done.drain(r.del_done..) {
            self.del_applied.remove(&i);
        }
        self.err_mode = r.err_mode;
        self.last_err_index = r.last_err_index;
        self.last_err_states.clone_from(&r.last_err_states);
        self.fail.clone_from(&r.fail);
        self.pending_ins = r.pending_ins;
        self.order_item_start = r.order_item_start;
        self.word_tail = r.word_tail;
        self.spec_ended = r.spec_ended;
        self.spec_fail = r.spec_fail;
        self.spec_far = r.spec_far;
        self.stats[..4].copy_from_slice(&r.stats);
        let cand = r.cand;
        self.reset(&mark);
        self.cand = cand;
        self.abort = false;
        self.budget -= 1;
        self.stats[ST_RESUMES] += 1;
    }
    /// A decision's speculative reads (`run`, which ends where it started), read once per
    /// pass for its site, `args` (what its alternatives capture; `None`: not memoised),
    /// the position and the state they depend on.  Each decision nested in the
    /// alternatives of another was read again for each enclosing reading and the
    /// enclosing winner's own parse: exponential in the nesting.
    #[track_caller]
    fn decide<T: Clone + 'static>(
        &mut self,
        args: Option<u32>,
        run: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let site = std::panic::Location::caller();
        let (Some(args), None, None) = (args, self.deep, &self.fail) else {
            return run(self);
        };
        let start = self.pos;
        let key = DecisionKey {
            line: site.line(),
            column: site.column(),
            args,
            pos: start,
            depth: self.stack.len(),
            order_item_start: self.order_item_start,
            err_mode: self.err_mode,
            abort: self.abort,
            predicting: self.predicting > 0,
            word_tail: self.word_tail,
        };
        if let Some(d) = self.decided.get(&key)
            && let Some(value) = d.value.downcast_ref::<T>()
        {
            let value = value.clone();
            self.spec_far = self.spec_far.max(d.far);
            if let Some(ended) = d.ended {
                self.spec_ended = ended;
            }
            let first = d.first;
            self.cand = d.cand;
            self.order_item_start = d.order_item_start;
            self.word_tail = d.word_tail;
            self.note_first(start, first);
            return value;
        }
        // Read with the effects that outlive the reading isolated: what the reading raises
        // `spec_far` to, sets `spec_ended` to and notes at its start.
        let far = std::mem::take(&mut self.spec_far);
        let ended = self.spec_ended.replace(UNSET);
        let outer_first = std::mem::replace(&mut self.first, (Some(start), TS::EMPTY));
        let value = run(self);
        let (_, first) = std::mem::replace(&mut self.first, outer_first);
        debug_assert_eq!(
            self.pos, start,
            "a decision's reading ends where it started"
        );
        let raised = std::mem::replace(&mut self.spec_far, far);
        self.spec_far = self.spec_far.max(raised);
        let ended = if self.spec_ended == Some(UNSET) {
            self.spec_ended = ended;
            None
        } else {
            Some(self.spec_ended)
        };
        self.note_first(start, first);
        if self.deep.is_none() {
            self.decided.insert(
                key,
                Decided {
                    value: Box::new(value.clone()),
                    far: raised,
                    ended,
                    first,
                    cand: self.cand,
                    order_item_start: self.order_item_start,
                    word_tail: self.word_tail,
                },
            );
        }
        value
    }
    /// Notes made at token `at` that land in the innermost prediction's first set.
    fn note_first(&mut self, at: usize, s: TS) {
        if self.first.0 == Some(at) {
            self.first.1.add_set(s);
        }
    }
    /// The failure sits right after a NEWLINE that a `NEWLINE*` loop of `rule` matched:
    /// the sync there is at a loop back, which reports and resyncs without needing a
    /// deletion.
    fn at_loop_back(&self, rule: u16) -> bool {
        let top = &self.nodes[Self::top(&self.stack) as usize];
        let token = |ch: &Ch, ty: u16| matches!(ch, Ch::T(k) if self.t[*k as usize].ty == ty);
        let after_newline = top.kids.last().is_some_and(|ch| token(ch, NEWLINE));
        let looped = match rule {
            // Every NEWLINE of tableBody is a `NEWLINE*` loop's; in checkBody, all but the
            // one that ends the `ensure` line.
            RULE_tableBody => after_newline,
            RULE_checkBody => {
                let n = top.kids.len();
                after_newline
                    && !(n >= 2
                        && matches!(top.kids[n - 2], Ch::N(e) if self.nodes[e as usize].rule == RULE_expression))
            }
            // After the block opens, a NEWLINE is `(captureClause NEWLINE*)*`'s.
            RULE_letRelationDefinition => {
                after_newline && top.kids.iter().any(|ch| token(ch, INDENT))
            }
            // After a let, `letRelationDefinition*` loops back.
            RULE_queryDefinition | RULE_tableDefinition => top
                .kids
                .last()
                .is_some_and(|ch| matches!(ch, Ch::N(n) if self.nodes[*n as usize].rule == RULE_letRelationDefinition)),
            // An item after a COMMA ends an iteration of `(COMMA item)*` or `+`.
            _ => {
                let n = top.kids.len();
                n >= 2 && matches!(top.kids[n - 1], Ch::N(_)) && token(&top.kids[n - 2], COMMA)
            }
        };
        looped && top.rule == rule
    }
    fn learn_deletion(&mut self, rule: u16, expected: TS) -> bool {
        let pos = self.pos;
        let kids = self.nodes[Self::top(&self.stack) as usize].kids.len();
        if self.del_at.contains_key(&(pos, rule, kids)) {
            return false;
        }
        self.del_at.insert((pos, rule, kids), self.del.len());
        self.del.push((pos, rule, kids, expected));
        self.abort = true;
        true
    }
    fn learn_insertion(&mut self, pos: usize, rule: u16, viable: bool) {
        self.ins_at.entry((pos, rule)).or_insert(viable);
        self.ins.push((pos, rule, viable));
    }
    /// `ins` and `del` as a pass starts with them.
    fn learnt(&mut self, ins: Vec<(usize, u16, bool)>, del: Vec<(usize, u16, usize, TS)>) {
        for &(pos, rule, viable) in &ins {
            self.ins_at.entry((pos, rule)).or_insert(viable);
        }
        for (i, e) in del.iter().enumerate() {
            self.del_at.entry((e.0, e.1, e.2)).or_insert(i);
        }
        self.ins = ins;
        self.del = del;
    }
    /// The parse has reached a new position in a rule: apply a learnt deletion there.
    fn reach(&mut self) {
        if !self.live() || self.abort || self.del.is_empty() {
            return;
        }
        loop {
            let node = &self.nodes[Self::top(&self.stack) as usize];
            let (top, kids) = (node.rule, node.kids.len());
            let pos = self.pos;
            let i = match self.del_at.get(&(pos, top, kids)).copied() {
                Some(i) if !self.del_applied.contains(&i) => i,
                _ => return,
            };
            self.del_done.push(i);
            self.del_applied.insert(i);
            if self.err_mode {
                // sync does nothing in error-recovery mode
                return;
            }
            if self.pending_error() {
                return;
            }
            let f = self.fail_here(FailKind::Unwanted, self.del[i].3);
            if self.at_loop_back(top) {
                // reportUnwantedToken, then consume until what follows the iteration or
                // the rule; no deletion.
                self.report(f);
                let set = self.del[i].3.union(self.recovery_set());
                self.consume_until(set);
                return;
            }
            self.report(f);
            self.pos += 1;
            self.end_error_condition();
            self.cand = TS::EMPTY;
        }
    }
    fn newlines_n(&mut self) -> usize {
        let mut n = 0;
        while self.is(NEWLINE) {
            self.tok();
            n += 1;
        }
        n
    }

    // ---- token access -------------------------------------------------
    #[inline]
    fn la(&self, k: usize) -> u16 {
        if self.deep.is_some() {
            return EOF;
        }
        let i = self.pos + k - 1;
        if i < self.t.len() { self.t[i].ty } else { EOF }
    }
    #[inline]
    fn note(&mut self, s: TS) {
        self.cand.add_set(s);
        self.note_first(self.pos, s);
    }
    #[inline]
    fn is(&mut self, ty: u16) -> bool {
        self.note(TS::of(&[ty]));
        self.la(1) == ty
    }
    #[inline]
    fn is_in(&mut self, s: TS) -> bool {
        self.note(s);
        s.has(self.la(1))
    }
    #[inline]
    fn tok(&mut self) {
        self.stats[ST_STEPS] = self.stats[ST_STEPS].saturating_add(1);
        let top = Self::top(&self.stack);
        self.nodes[top as usize].kids.push(Ch::T(self.pos as u32));
        if self.live() {
            // reportMatch; a token matched where an insertion was taken proves it viable.
            if let Some((p, r)) = self.pending_ins
                && p == self.pos
            {
                self.learn_insertion(p, r, true);
                self.pending_ins = None;
            }
            self.end_error_condition();
        }
        self.pos += 1;
        self.cand = TS::EMPTY;
        self.reach();
    }
    fn expect(&mut self, ty: u16) -> R {
        self.expect_in(TS::of(&[ty]))
    }
    fn expect_in(&mut self, s: TS) -> R {
        if self.is_in(s) {
            self.tok();
            Ok(())
        } else {
            let pure = self.cand == s;
            if self.live() && !self.abort {
                // recoverInline (a pure match) or sync at the block before it.
                if self.pending_error() {
                    return Err(());
                }
                let la2 = self.la(2);
                let expected = self.cand;
                if expected.has(la2) && self.la(1) != EOF {
                    if s.has(la2) {
                        // singleTokenDeletion
                        let f = self.fail_here(FailKind::Unwanted, expected);
                        self.report(f);
                        self.pos += 1;
                        self.end_error_condition();
                        self.tok();
                        return Ok(());
                    }
                    // The token after the extra one starts an optional element this method
                    // has already decided against: learn the deletion and parse again.
                    let rule = self.ctx_rules().0;
                    if !self.err_mode && self.learn_deletion(rule, expected) {
                        return Err(());
                    }
                    self.stats[ST_DELETION_SKIPPED] += 1;
                } else if pure {
                    // singleTokenInsertion: taken on trust, proved by the next action here.
                    let rule = self.ctx_rules().0;
                    let pos = self.pos;
                    let known = self.ins_at.get(&(pos, rule)).copied();
                    if known != Some(false) {
                        if known.is_none() {
                            self.pending_ins = Some((pos, rule));
                        }
                        let f = self.fail_here(FailKind::Missing, s);
                        self.report(f);
                        return Ok(());
                    }
                }
            }
            let r = self.mismatch();
            if pure
                && self.spec == 0
                && let Some(f) = self.fail.as_mut()
                && f.at == self.pos
                && f.kind == FailKind::Mismatch
            {
                f.matched = true;
            }
            r
        }
    }
    fn opt(&mut self, ty: u16) {
        if self.is(ty) {
            self.tok();
        }
    }
    /// `COMMA? end`, the end of a comma list.
    fn comma_end(&mut self, end: u16) -> R {
        self.opt(COMMA);
        self.expect(end)
    }
    /// `NEWLINE*` before a block body's first item (`first` starts one), with ANTLR's
    /// sync: at the loop entry a single-token deletion, else a mismatch the body's own
    /// frame recovers from; at a loop back a report and a resync on what may follow.
    fn body_newlines(&mut self, first: TS) -> R {
        let expected = first.union(TS::of(&[NEWLINE]));
        let mut back = false;
        loop {
            if self.is(NEWLINE) {
                self.tok();
                back = true;
                continue;
            }
            if self.is_in(first) || !self.live() || self.abort || self.err_mode {
                return Ok(());
            }
            if back {
                let f = self.fail_here(FailKind::Unwanted, expected);
                self.report(f);
                let set = expected.union(self.recovery_set());
                self.consume_until(set);
                if !self.is(NEWLINE) {
                    return Ok(());
                }
            } else if self.la(1) != EOF && expected.has(self.la(2)) && !self.pending_error() {
                let f = self.fail_here(FailKind::Unwanted, expected);
                self.report(f);
                self.pos += 1;
                self.end_error_condition();
            } else {
                self.cand = expected;
                return self.mismatch();
            }
        }
    }
    fn newlines(&mut self) {
        while self.is(NEWLINE) {
            self.tok();
        }
    }
    /// `newlines` and then `next`, in a rule whose own frame is on top, with a place the H1
    /// pass resumes at before each NEWLINE that holds `next`: a token after the run that
    /// the rule's sync deletes (learnt, as the rule has passed the decision) parses again
    /// from that NEWLINE, not from the rule's start (n bad lines in a body were quadratic).
    /// Loops call it once per clause.
    fn newlines_then<T: Copy>(
        &mut self,
        next: impl Fn(&mut P<'a>) -> Result<T, ()>,
    ) -> Result<T, ()> {
        let out = std::cell::Cell::new(None);
        loop {
            self.resuming(|p| {
                out.set(None);
                if p.is(NEWLINE) {
                    p.tok();
                    if p.is(NEWLINE) {
                        return Ok(());
                    }
                }
                let (depth, top) = (p.stack.len(), Self::top(&p.stack));
                let Err(()) = next(p).map(|v| out.set(Some(v))) else {
                    return Ok(());
                };
                p.catch_deletion(depth, top);
                Err(())
            })?;
            if let Some(v) = out.get() {
                return Ok(v);
            }
        }
    }
    /// What the catch of the rule whose own frame `top` is on top at `depth` does with a
    /// failure in that frame past its start that the sync there deletes: learn the deletion,
    /// as the rule has passed the decision.  A unit inside the rule makes the decision itself,
    /// so the pass resumes at that unit, not at the rule's start.
    fn catch_deletion(&mut self, depth: usize, top: u32) {
        if self.live()
            && !self.abort
            && self.stack.len() == depth
            && Self::top(&self.stack) == top
            && self.nodes[top as usize].start as usize != self.pos
            && let Some(f) = &self.fail
            && self.deletes(f)
            && self.learn_deletion(f.ctx, f.expected)
        {
            self.fail = None;
        }
    }
    /// A comma list after its first item, in a rule whose own frame is on top: `COMMA item`
    /// while `next` decides that one follows, then `tail`, the rest of the rule.  Each COMMA
    /// with its item and what follows it is a place the H1 pass resumes at that makes the
    /// rule catch's deletion decision ([`P::catch_deletion`]): a token after an item that the
    /// rule's sync deletes (learnt, as the rule has passed the decision) parses that item
    /// again, not the list from its start (n bad items in a list were quadratic).
    fn list_rest(
        &mut self,
        next: impl Fn(&mut P<'a>) -> Result<bool, ()>,
        item: impl Fn(&mut P<'a>) -> R,
        tail: impl Fn(&mut P<'a>) -> R,
    ) -> R {
        if !next(self)? {
            return tail(self);
        }
        let more = std::cell::Cell::new(false);
        loop {
            self.resuming(|p| {
                more.set(false);
                let (depth, top) = (p.stack.len(), Self::top(&p.stack));
                p.tok();
                let r = item(p).and_then(|()| {
                    if next(p)? {
                        more.set(true);
                        return Ok(());
                    }
                    tail(p)
                });
                if r.is_err() {
                    p.catch_deletion(depth, top);
                }
                r
            })?;
            if !more.get() {
                return Ok(());
            }
        }
    }

    // ---- tree building ------------------------------------------------
    fn top(stack: &[u32]) -> u32 {
        stack.last().copied().unwrap_or(0)
    }

    fn enter(&mut self, rule: u16) {
        if self.stack.len() >= MAX_RULE_DEPTH && self.deep.is_none() {
            self.deep = Some(self.pos);
        }
        let parent = Self::top(&self.stack);
        self.nodes.push(Node {
            rule,
            start: self.pos as u32,
            end: self.pos as u32,
            parent,
            kids: Vec::new(),
        });
        self.stack.push((self.nodes.len() - 1) as u32);
        // A deletion learnt at the start of a rule its caller entered inline.
        self.reach();
    }
    fn exit(&mut self) -> R {
        let me = self.stack.pop().ok_or(())?;
        self.nodes[me as usize].end = self.pos as u32;
        let parent = Self::top(&self.stack);
        self.nodes[parent as usize].kids.push(Ch::N(me));
        self.cand = TS::EMPTY;
        self.reach();
        Ok(())
    }
    fn mark(&self) -> Mark {
        let top = Self::top(&self.stack);
        Mark {
            pos: self.pos,
            nodes: self.nodes.len(),
            stack: self.stack.len(),
            kids: self.nodes[top as usize].kids.len(),
        }
    }
    fn reset(&mut self, m: &Mark) {
        self.pos = m.pos;
        self.nodes.truncate(m.nodes);
        self.stack.truncate(m.stack);
        let top = Self::top(&self.stack);
        self.nodes[top as usize].kids.truncate(m.kids);
        self.cand = TS::EMPTY;
    }

    // ---- errors ---------------------------------------------------------
    fn too_deep(&self, at: usize) -> Fail {
        Fail {
            kind: FailKind::TooDeep,
            at,
            start: at,
            expected: TS::EMPTY,
            ctx: u16::MAX,
            parent_ctx: u16::MAX,
            matched: false,
            site: 0,
        }
    }
    fn ctx_rules(&self) -> (u16, u16) {
        let mut rules = self
            .stack
            .iter()
            .rev()
            .map(|&i| self.nodes[i as usize].rule);
        (
            rules.next().unwrap_or(u16::MAX),
            rules.next().unwrap_or(u16::MAX),
        )
    }
    fn mismatch(&mut self) -> R {
        if self.spec > 0 {
            self.spec_fail = self.pos;
        } else if self.fail.is_none() {
            if self.rec && self.pending_error() {
                return Err(());
            }
            let (ctx, parent_ctx) = self.ctx_rules();
            self.fail = Some(Fail {
                kind: FailKind::Mismatch,
                at: self.pos,
                start: self.pos,
                expected: self.cand,
                ctx,
                parent_ctx,
                matched: false,
                site: 0,
            });
        }
        Err(())
    }
    fn no_viable(&mut self, start: usize, at: usize, expected: TS) -> R {
        if self.spec > 0 {
            self.spec_fail = at;
        } else if self.fail.is_none() {
            // Prediction consumed the token after an insertion taken on trust: it is in
            // the LL(1) set singleTokenInsertion checks, so the insertion was viable.
            if at > start
                && let Some((p, r)) = self.pending_ins
                && p == start
            {
                self.learn_insertion(p, r, true);
                self.pending_ins = None;
            }
            if self.rec && self.pending_error() {
                return Err(());
            }
            let (ctx, parent_ctx) = self.ctx_rules();
            self.fail = Some(Fail {
                kind: FailKind::NoViable,
                at,
                start,
                expected,
                ctx,
                parent_ctx,
                matched: false,
                site: 0,
            });
        }
        Err(())
    }
    /// Inside a speculative alternative: the rule must be followed by one of `s`.
    fn follow(&mut self, s: TS) -> R {
        if self.predicting > 0 && !s.has(self.la(1)) {
            self.spec_ended = Some((self.stack.len(), self.pos));
            return self.mismatch();
        }
        Ok(())
    }
    /// While predicting: an inner alternative this method decided against without
    /// parsing it dies at token `at`.
    fn path_dies_at(&mut self, at: usize) {
        if self.predicting > 0 {
            self.spec_far = self.spec_far.max(at);
        }
    }
    /// Each token the alternative parsed since `m` consumed: the rules from the one that
    /// holds it up to the deciding rule (ANTLR's stack once the token is matched), each
    /// with its start (`MAX` at `tail`, where the alternatives' shared tail begins;
    /// `MAX - 1` at the token itself).  Rules that end with the token, having nothing
    /// that may follow it (a closing parenthesis, a unary operand), are left out: the
    /// configurations leave them at once.
    fn consumed_paths(&self, m: &Mark, tail: usize) -> Paths {
        let top = Self::top(&self.stack[..m.stack]);
        let open = &self.stack[m.stack..];
        let mut out = Vec::new();
        for (i, node) in self.nodes.iter().enumerate().skip(m.nodes) {
            for kid in &node.kids {
                let &Ch::T(t) = kid else { continue };
                let mut n = i as u32;
                let mut child = None;
                while n != top {
                    let node = &self.nodes[n as usize];
                    let done = node.end == t + 1
                        && !open.contains(&n)
                        && match (node.rule, child) {
                            (RULE_primaryExpression | RULE_callArguments, None) => {
                                self.t[t as usize].ty == RPAREN
                            }
                            (RULE_primaryExpression, Some(RULE_callArguments)) => true,
                            (RULE_unaryExpression, Some(_)) => true,
                            _ => false,
                        };
                    if !done {
                        break;
                    }
                    child = Some(node.rule);
                    n = node.parent;
                }
                let mut path = Vec::new();
                while n != top {
                    let node = &self.nodes[n as usize];
                    let at = match node.start {
                        s if s as usize == tail => u32::MAX,
                        s if s == t => u32::MAX - 1,
                        s => s,
                    };
                    path.push((node.rule, at));
                    n = node.parent;
                }
                out.push((t, path));
            }
        }
        out
    }
    /// An LL(1) decision with no viable alternative at the current token.
    fn no_viable_here(&mut self, expected: TS) -> R {
        self.note(expected);
        let p = self.pos;
        let e = self.cand;
        self.no_viable(p, p, e)
    }

    /// `choose`'s prediction: every alternative read speculatively.
    fn predict(&mut self, n: usize, f: &impl Fn(&mut P<'a>, usize) -> R) -> Predicted {
        let word_tail = std::mem::take(&mut self.word_tail);
        let m = self.mark();
        let start = self.pos;
        let mut reach = Vec::with_capacity(n);
        let mut paths = Vec::new();
        self.spec += 1;
        self.predicting += 1;
        let outer_first = std::mem::replace(&mut self.first, (Some(start), TS::EMPTY));
        let outer_far = self.spec_far;
        let depth = self.stack.len();
        let mut ended = Vec::with_capacity(n);
        for k in 0..n {
            self.spec_far = 0;
            self.spec_ended = None;
            let r = f(self, k);
            reach.push(if r.is_ok() {
                usize::MAX
            } else {
                self.spec_fail.max(self.spec_far)
            });
            ended.push(r.is_err() && self.spec_ended == Some((depth, reach[k])));
            if word_tail {
                // WORD (k = 0) is one token before the tail.
                paths.push(self.consumed_paths(&m, start + 1 - k));
            }
            self.reset(&m);
        }
        let (_, first) = std::mem::replace(&mut self.first, outer_first);
        self.predicting -= 1;
        self.spec -= 1;
        self.spec_far = outer_far;
        if self.predicting > 0 {
            let failed = reach.iter().filter(|&&x| x != usize::MAX);
            self.spec_far = failed.fold(self.spec_far, |a, &x| a.max(x));
        }
        Predicted {
            reach,
            ended,
            paths,
            first,
            word_tail,
        }
    }
    /// Decide among the alternatives of the current rule by parsing each speculatively.
    #[track_caller]
    fn choose(&mut self, n: usize, f: impl Fn(&mut P<'a>, usize) -> R) -> Result<usize, ()> {
        if self.fast {
            for k in 0..n {
                let m = self.mark();
                self.spec += 1;
                let r = f(self, k);
                self.spec -= 1;
                if r.is_ok() {
                    return Ok(k);
                }
                self.reset(&m);
            }
            return Err(());
        }
        // A closure that captures nothing decides alike wherever its site meets one state.
        let args = (std::mem::size_of_val(&f) == 0).then_some(0);
        let start = self.pos;
        let Predicted {
            reach,
            ended,
            paths,
            first,
            word_tail,
        } = self.decide(args, |p| p.predict(n, &f));
        let best = *reach.iter().max().ok_or(())?;
        let mut winners = reach
            .iter()
            .enumerate()
            .filter_map(|(k, &r)| (r == best).then_some(k));
        let winner = winners.next().ok_or(())?;
        if best == usize::MAX || winners.clone().next().is_none() {
            return f(self, winner).map(|_| winner);
        }
        // SLL and then full LL find every configuration of both alternatives in one ATN
        // state and stack after some token: an ambiguity, resolved to the first.
        if word_tail
            && let [left, right] = paths.as_slice()
            && left.iter().any(|p| right.contains(p))
        {
            return f(self, 0).map(|_| 0);
        }
        // All die on one token: getAltThatFinishedDecisionEntryRule takes the first
        // alternative that had already ended the rule, and the caller meets the token.
        if let Some(k) = std::iter::once(winner).chain(winners).find(|&k| ended[k]) {
            return f(self, k).map(|_| k);
        }
        let expected = first;
        self.note(expected);
        self.no_viable(start, best, expected).map(|_| 0)
    }

    // ---- script ---------------------------------------------------------
    pub fn script(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.script_hb())
    }
    fn script_hb(&mut self) -> R {
        self.enter(RULE_script);
        // H1: whether the last sync point is a NEWLINE* loop-back state (297 or 310 in
        // the ATN) rather than a loop entry (295, 308 or 313).
        let mut back = self.newlines_n() > 0;
        loop {
            let t = self.la(1);
            if t == EOF {
                self.note(TS::of(&[EOF]));
                break;
            }
            match t {
                TYPE | ENUM | CONSTRAINT | DERIVE | SHAPE | SOURCE | TABLE | QUERY | DEF
                | CHECK => self.declaration(|p| p.definition())?,
                RELATIONSHIP => self.declaration(|p| {
                    p.choose(2, |p, k| {
                        if k == 0 {
                            p.relationship_definition()
                        } else {
                            p.relationship_template()
                        }
                    })
                    .map(|_| ())
                })?,
                IMPORT | FROM | EXPORT => self.declaration(|p| p.module_statement())?,
                CHANGE => self.declaration(|p| p.change_definition())?,
                MODEL => self.declaration(|p| p.model_definition())?,
                CONSTANT_NAME => self.declaration(|p| p.constant_definition())?,
                _ => {
                    let expecting = SCRIPT_NEXT;
                    self.note(expecting);
                    if !self.live() || self.abort {
                        return self.mismatch();
                    }
                    if self.pending_error() {
                        return Err(());
                    }
                    if self.err_mode {
                        // sync does nothing in error-recovery mode: both loops end and
                        // `EOF` is matched (recoverInline).
                        self.cand = TS::EMPTY;
                        break;
                    }
                    let f = self.fail_here(FailKind::Unwanted, self.cand);
                    if back {
                        // STAR_LOOP_BACK: reportUnwantedToken, then consume until what
                        // may follow the loop iteration (script's own recovery set is empty).
                        self.report(f);
                        self.consume_until(expecting);
                    } else if expecting.has(self.la(2)) {
                        // STAR_LOOP_ENTRY: singleTokenDeletion.
                        self.report(f);
                        self.pos += 1;
                        self.end_error_condition();
                    } else {
                        // InputMismatchException, caught by script: recovery consumes to EOF.
                        return self.mismatch();
                    }
                    back = self.newlines_n() > 0;
                    continue;
                }
            }
            back = self.newlines_n() > 0;
        }
        self.expect(EOF)?;
        self.exit()?;
        Ok(())
    }
    /// A declaration of `script`, as a place the H1 pass resumes at.  An insertion taken on
    /// trust at its end that the next token cannot follow (one the loop's sync reports) is
    /// disproved here, as that sync would (each such declaration parsed the script again
    /// from its start, quadratic).
    fn declaration(&mut self, run: impl Fn(&mut P<'a>) -> R) -> R {
        self.resuming(|p| {
            run(p)?;
            if p.live()
                && !p.abort
                && p.pending_ins.is_some_and(|(at, _)| at == p.pos)
                && !SCRIPT_NEXT.has(p.la(1))
                && p.pending_error()
            {
                return Err(());
            }
            Ok(())
        })
    }

    fn definition(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.definition_hb())
    }
    fn definition_hb(&mut self) -> R {
        self.enter(RULE_definition);
        match self.la(1) {
            TYPE => self.type_definition()?,
            ENUM => self.enum_definition()?,
            CONSTRAINT => self.body_definition(RULE_constraintDefinition, RULE_constraintBody)?,
            DERIVE => self.body_definition(RULE_deriveDefinition, RULE_deriveBody)?,
            SHAPE => self.shape_definition()?,
            SOURCE => self.source_definition()?,
            TABLE | QUERY => self.relation_definition()?,
            CHECK => self.check_rule_definition()?,
            _ => self.function_definition()?,
        }
        self.exit()?;
        Ok(())
    }

    fn constant_definition(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.constant_definition_hb())
    }
    fn constant_definition_hb(&mut self) -> R {
        self.enter(RULE_constantDefinition);
        self.tok();
        self.expect(COLON)?;
        self.type_expression()?;
        self.expect(ASSIGN)?;
        self.expression()?;
        self.expect(NEWLINE)?;
        self.exit()?;
        Ok(())
    }

    fn block_open(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.block_open_hb())
    }
    fn block_open_hb(&mut self) -> R {
        // NEWLINE NEWLINE* INDENT
        self.expect(NEWLINE)?;
        let looped = self.is(NEWLINE);
        self.newlines();
        if self.is(INDENT) || !self.live() || self.abort || !(looped || self.err_mode) {
            // Not looped and not recovering: sync at the loop entry raises InputMismatch.
            return self.expect(INDENT);
        }
        if self.pending_error() {
            return Err(());
        }
        if !self.err_mode {
            // sync at the loop back: reportUnwantedToken, then consumeUntil what may follow.
            let expected = TS::of(&[NEWLINE, INDENT]);
            loop {
                let f = self.fail_here(FailKind::Unwanted, expected);
                self.report(f);
                let set = expected.union(self.recovery_set());
                self.consume_until(set);
                // A NEWLINE matched ends the error condition; the next sync reports again.
                if self.newlines_n() == 0 || self.is(INDENT) {
                    break;
                }
            }
            if self.is(INDENT) {
                self.tok();
                return Ok(());
            }
        }
        // match(INDENT) -> recoverInline: singleTokenInsertion (its report is suppressed in
        // error-recovery mode), taken on trust as `expect_in` takes one.
        let (pos, rule) = (self.pos, self.ctx_rules().0);
        let known = self.ins_at.get(&(pos, rule)).copied();
        if known == Some(false) {
            return self.expect(INDENT);
        }
        if known.is_none() {
            self.pending_ins = Some((pos, rule));
        }
        Ok(())
    }

    // modelDefinition
    fn model_definition(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.model_definition_hb())
    }
    fn model_definition_hb(&mut self) -> R {
        self.enter(RULE_modelDefinition);
        self.tok();
        self.identifier()?;
        self.expect(COLON)?;
        self.block_open()?;
        self.rule(move |p: &mut P<'a>| p.model_body_hb())?;
        self.expect(DEDENT)?;
        self.exit()?;
        Ok(())
    }
    /// modelBody: `NEWLINE* modelItem (modelItem | NEWLINE)*`.
    fn model_body_hb(&mut self) -> R {
        self.enter(RULE_modelBody);
        self.body_newlines(NAME)?;
        self.model_item()?;
        loop {
            if self.is(NEWLINE) {
                self.tok();
            } else if self.is_in(NAME) {
                self.model_item()?;
            } else {
                break;
            }
        }
        self.exit()?;
        Ok(())
    }
    fn model_item(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.model_item_hb())
    }
    fn model_item_hb(&mut self) -> R {
        self.enter(RULE_modelItem);
        self.choose(2, |p, k| {
            p.field_name()?;
            p.expect(ASSIGN)?;
            if k == 0 {
                p.identifier()?;
                p.expect(ON)?;
            }
            p.expression()?;
            p.expect(NEWLINE)
        })?;
        self.exit()?;
        Ok(())
    }
    // relationshipDefinition
    fn relationship_definition(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.relationship_definition_hb())
    }
    fn relationship_definition_hb(&mut self) -> R {
        self.enter(RULE_relationshipDefinition);
        self.choose(2, |p, k| {
            p.expect(RELATIONSHIP)?;
            p.identifier()?;
            p.expect(COLON)?;
            if k == 0 {
                p.block_open()?;
                p.relationship_body()?;
                p.expect(DEDENT)
            } else {
                p.expression()?;
                p.expect(NEWLINE)
            }
        })?;
        self.exit()?;
        Ok(())
    }
    fn relationship_body(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.relationship_body_hb())
    }
    fn relationship_body_hb(&mut self) -> R {
        self.enter(RULE_relationshipBody);
        let endpoint = |p: &mut P<'a>| {
            if !p.is(ENDPOINT) {
                return p.mismatch();
            }
            p.relationship_endpoint()
        };
        self.newlines_then(endpoint)?;
        self.newlines_then(endpoint)?;
        self.newlines();
        if self.is(ON) {
            self.enter(RULE_relationshipMatchClause);
            self.tok();
            self.expression()?;
            self.expect(NEWLINE)?;
            self.exit()?;
            self.newlines();
        }
        self.exit()?;
        Ok(())
    }
    fn relationship_endpoint(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.relationship_endpoint_hb())
    }
    fn relationship_endpoint_hb(&mut self) -> R {
        self.enter(RULE_relationshipEndpoint);
        self.expect(ENDPOINT)?;
        self.identifier()?;
        self.expect(COLON)?;
        self.identifier()?;
        self.expect(NEWLINE)?;
        self.exit()?;
        Ok(())
    }
    fn relationship_template(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.relationship_template_hb())
    }
    fn relationship_template_hb(&mut self) -> R {
        self.enter(RULE_relationshipTemplate);
        self.tok();
        self.identifier()?;
        self.expect(LPAREN)?;
        self.relationship_parameter()?;
        self.list_rest(
            |p| p.list_next(NAME, RPAREN),
            |p| p.relationship_parameter(),
            |p| p.comma_end(RPAREN),
        )?;
        self.expect(COLON)?;
        self.sync_block(EXPR.union(TS::of(&[NEWLINE])))?;
        if self.is(NEWLINE) {
            self.block_open()?;
            self.expression()?;
            self.expect(NEWLINE)?;
            self.newlines();
            self.expect(DEDENT)?;
        } else {
            self.expression()?;
            self.expect(NEWLINE)?;
        }
        self.exit()?;
        Ok(())
    }
    fn relationship_parameter(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.relationship_parameter_hb())
    }
    fn relationship_parameter_hb(&mut self) -> R {
        self.enter(RULE_relationshipParameter);
        self.field_name()?;
        while self.is(COMMA) {
            self.tok();
            self.field_name()?;
        }
        self.expect(COLON)?;
        self.identifier()?;
        self.exit()?;
        Ok(())
    }

    // ---- modules --------------------------------------------------------
    fn module_statement(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.module_statement_hb())
    }
    fn module_statement_hb(&mut self) -> R {
        self.enter(RULE_moduleStatement);
        if self.la(1) == EXPORT {
            self.export_statement()?;
        } else {
            self.import_statement()?;
        }
        self.exit()?;
        Ok(())
    }
    fn import_statement(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.import_statement_hb())
    }
    fn import_statement_hb(&mut self) -> R {
        self.enter(RULE_importStatement);
        self.choose(3, |p, k| {
            if k == 0 {
                p.expect(IMPORT)?;
                p.import_target()?;
                p.expect(COLON)?;
                p.block_open()?;
                p.import_body()?;
                p.expect(DEDENT)
            } else {
                p.expect(FROM)?;
                p.import_target()?;
                p.expect(IMPORT)?;
                if k == 2 {
                    p.expect(LPAREN)?;
                }
                p.import_item(false)?;
                p.list_rest(
                    |p| p.module_list_next(k),
                    |p| p.import_item(false),
                    |p| p.module_list_end(k),
                )
            }
        })?;
        self.exit()?;
        Ok(())
    }
    fn import_body(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.module_body(RULE_importBody))
    }
    fn export_body(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.module_body(RULE_exportBody))
    }
    /// Whether `COMMA item` follows in a one-line (`k` = 1) or parenthesized (2) import or
    /// export list.
    fn module_list_next(&mut self, k: usize) -> Result<bool, ()> {
        if !self.is(COMMA) || (k == 2 && self.la(2) == RPAREN) {
            return Ok(false);
        }
        if k == 2 && !DECL_KINDS.has(self.la(2)) {
            // ANTLR decides `(COMMA item)* COMMA? RPAREN` on two tokens.
            let start = self.pos;
            return self
                .no_viable(start, start + 1, TS::of(&[COMMA, RPAREN]))
                .map(|()| false);
        }
        Ok(true)
    }
    /// The end of a one-line (`k` = 1) or parenthesized (2) import or export list.
    fn module_list_end(&mut self, k: usize) -> R {
        if k == 2 {
            self.comma_end(RPAREN)?;
        }
        self.expect(NEWLINE)
    }
    /// importBody / exportBody: `NEWLINE* item (item | NEWLINE)*`.
    fn module_body(&mut self, rule: u16) -> R {
        let item = |p: &mut P<'a>| {
            if rule == RULE_importBody {
                p.import_item(true)
            } else {
                p.export_item(true)
            }
        };
        self.enter(rule);
        self.body_newlines(DECL_KINDS)?;
        item(self)?;
        loop {
            if self.is(NEWLINE) {
                self.tok();
            } else if self.is_in(DECL_KINDS) {
                item(self)?;
            } else {
                break;
            }
        }
        self.exit()?;
        Ok(())
    }
    fn import_target(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.import_target_hb())
    }
    fn import_target_hb(&mut self) -> R {
        self.enter(RULE_importTarget);
        self.expect(STRING)?;
        self.exit()?;
        Ok(())
    }
    fn import_item(&mut self, body: bool) -> R {
        self.rule(move |p: &mut P<'a>| p.import_item_hb(body))
    }
    fn import_item_hb(&mut self, body: bool) -> R {
        self.enter(RULE_importItem);
        self.module_declaration_kind()?;
        self.identifier()?;
        if self.is(AS) {
            self.tok();
            self.identifier()?;
        }
        if self.item_newline(body, true) {
            self.tok();
        }
        self.exit()?;
        Ok(())
    }
    /// The `NEWLINE?` ending an import or export item. ANTLR's SLL prediction chases
    /// every caller of the item (the block form too), so on a one-line statement it
    /// keeps the NEWLINE unless the next line can still begin a declaration: when
    /// both readings fail on the same token it takes the first alternative.
    fn item_newline(&mut self, body: bool, import: bool) -> bool {
        if !self.is(NEWLINE) {
            return false;
        }
        let next = self.la(2);
        if body || matches!(next, NEWLINE | COMMA | RPAREN) {
            return true;
        }
        if !DECL_KINDS.has(next) {
            return !(matches!(next, EOF | DEDENT | CONSTANT_NAME | CHANGE)
                || DECLARATION.has(next));
        }
        // `kind name` reads both as a block item and as a declaration.
        if !IDENT.has(self.la(3)) {
            return true;
        }
        let item = if import {
            TS::of(&[AS, NEWLINE, DEDENT])
        } else {
            TS::of(&[NEWLINE, DEDENT])
        };
        let declaration = match next {
            TYPE => TS::of(&[ASSIGN]),
            ENUM => IDENT.union(TS::of(&[COLON])),
            SOURCE => TS::of(&[COLON, IS, ASSIGN]),
            QUERY | RELATIONSHIP => TS::of(&[COLON, LPAREN]),
            DEF => TS::of(&[LPAREN]),
            _ => TS::of(&[COLON]),
        };
        // shortcut: a fourth token both readings accept (`enum E def ...`) counts as
        // viable without looking further; model deeper if a mutant needs it.
        !(item.union(DECL_KINDS).union(declaration).has(self.la(4)))
    }
    fn module_declaration_kind(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.module_declaration_kind_hb())
    }
    fn module_declaration_kind_hb(&mut self) -> R {
        self.enter(RULE_moduleDeclarationKind);
        self.expect_in(DECL_KINDS)?;
        self.exit()?;
        Ok(())
    }
    fn export_statement(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.export_statement_hb())
    }
    fn export_statement_hb(&mut self) -> R {
        self.enter(RULE_exportStatement);
        self.choose(3, |p, k| {
            p.expect(EXPORT)?;
            if k == 0 {
                p.expect(COLON)?;
                p.block_open()?;
                p.export_body()?;
                p.expect(DEDENT)
            } else {
                if k == 2 {
                    p.expect(LPAREN)?;
                }
                p.export_item(false)?;
                p.list_rest(
                    |p| p.module_list_next(k),
                    |p| p.export_item(false),
                    |p| p.module_list_end(k),
                )
            }
        })?;
        self.exit()?;
        Ok(())
    }
    fn export_item(&mut self, body: bool) -> R {
        self.rule(move |p: &mut P<'a>| p.export_item_hb(body))
    }
    fn export_item_hb(&mut self, body: bool) -> R {
        self.enter(RULE_exportItem);
        self.module_declaration_kind()?;
        self.identifier()?;
        if self.item_newline(body, false) {
            self.tok();
        }
        self.exit()?;
        Ok(())
    }

    // ---- types ------------------------------------------------------------
    fn type_definition(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.type_definition_hb())
    }
    fn type_definition_hb(&mut self) -> R {
        self.enter(RULE_typeDefinition);
        self.choose(3, |p, k| {
            p.expect(TYPE)?;
            p.identifier()?;
            p.expect(ASSIGN)?;
            p.type_expression()?;
            match k {
                0 => p.expect(NEWLINE),
                1 => {
                    p.expect(ENSURE)?;
                    p.expression()?;
                    p.expect(NEWLINE)
                }
                _ => {
                    p.expect(COLON)?;
                    p.block_open()?;
                    p.framed(Self::type_body_hb)?;
                    p.expect(DEDENT)
                }
            }
        })?;
        self.exit()?;
        Ok(())
    }
    fn type_body_hb(&mut self) -> R {
        self.enter(RULE_typeBody);
        let mut n = 0;
        loop {
            if self.is(ENSURE) {
                self.framed(|p| {
                    p.enter(RULE_ensureClause);
                    p.tok();
                    p.expression()?;
                    p.expect(NEWLINE)?;
                    p.exit()?;
                    Ok(())
                })?;
            } else if self.is(NEWLINE) {
                self.tok();
            } else if n == 0 {
                return self.mismatch();
            } else {
                break;
            }
            n += 1;
        }
        self.exit()?;
        Ok(())
    }
    fn type_expression(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.type_expression_hb())
    }
    fn type_expression_hb(&mut self) -> R {
        self.enter(RULE_typeExpression);
        self.enter(RULE_typeReference);
        self.identifier()?;
        if self.is(LPAREN) {
            self.type_arguments()?;
        }
        self.exit()?;
        if self.is_in(TS::of(&[NULLABLE, PIPE, NOT])) {
            self.enter(RULE_nullabilityModifier);
            match self.la(1) {
                NULLABLE => self.tok(),
                PIPE => {
                    self.tok();
                    self.expect(NONE)?;
                }
                _ => {
                    self.tok();
                    self.expect(NULL)?;
                }
            }
            self.exit()?;
        }
        self.exit()?;
        Ok(())
    }
    fn type_arguments(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.type_arguments_hb())
    }
    fn type_arguments_hb(&mut self) -> R {
        self.enter(RULE_typeArguments);
        self.tok();
        if self.is(RPAREN) {
            self.tok();
        } else {
            self.type_argument()?;
            self.list_rest(
                |p| p.list_next(EXPR, RPAREN),
                |p| p.type_argument(),
                |p| p.comma_end(RPAREN),
            )?;
        }
        self.exit()?;
        Ok(())
    }
    fn type_argument(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.type_argument_hb())
    }
    fn type_argument_hb(&mut self) -> R {
        self.enter(RULE_typeArgument);
        if IDENT.has(self.la(1)) && self.la(2) == ASSIGN {
            self.enter(RULE_typeArgumentName);
            self.identifier()?;
            self.exit()?;
            self.tok();
            self.expression()?;
        } else {
            self.expression()?;
        }
        self.exit()?;
        Ok(())
    }

    fn enum_definition(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.enum_definition_hb())
    }
    fn enum_definition_hb(&mut self) -> R {
        self.enter(RULE_enumDefinition);
        self.choose(2, |p, k| {
            p.expect(ENUM)?;
            p.identifier()?;
            if k == 0 {
                p.expect(COLON)?;
                p.block_open()?;
                p.enum_body()?;
                p.expect(DEDENT)
            } else {
                p.opt(COLON);
                p.enum_line()?;
                if p.is(INDENT) {
                    p.tok();
                    p.enum_body()?;
                    p.expect(DEDENT)?;
                }
                Ok(())
            }
        })?;
        self.exit()?;
        Ok(())
    }
    fn enum_body(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.enum_body_hb())
    }
    fn enum_body_hb(&mut self) -> R {
        self.enter(RULE_enumBody);
        let mut n = 0;
        loop {
            if self.is(NEWLINE) {
                self.tok();
            } else if self.is_in(IDENT) {
                self.enum_line()?;
            } else if n == 0 {
                return self.mismatch();
            } else {
                break;
            }
            n += 1;
        }
        self.exit()?;
        Ok(())
    }
    fn enum_line(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.enum_line_hb())
    }
    fn enum_line_hb(&mut self) -> R {
        self.enter(RULE_enumLine);
        self.identifier()?;
        self.list_rest(
            |p| {
                if !p.is(COMMA) || p.la(2) == NEWLINE {
                    return Ok(false);
                }
                if !IDENT.has(p.la(2)) {
                    // ANTLR decides `(COMMA identifier)* COMMA? NEWLINE` on two tokens.
                    let start = p.pos;
                    return p
                        .no_viable(start, start + 1, TS::of(&[COMMA, NEWLINE]))
                        .map(|()| false);
                }
                Ok(true)
            },
            |p| p.identifier(),
            |p| p.comma_end(NEWLINE),
        )?;
        self.exit()?;
        Ok(())
    }

    fn parameter_list(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.parameter_list_hb())
    }
    fn parameter_list_hb(&mut self) -> R {
        self.enter(RULE_parameterList);
        self.parameter()?;
        // When both continuations fail, ANTLR takes the one that already ended the
        // decision's rule (the trailing comma), so iterate only before a name.
        while self.is(COMMA) && NAME.has(self.la(2)) {
            self.tok();
            self.parameter()?;
        }
        self.opt(COMMA);
        self.exit()?;
        Ok(())
    }
    fn parameter(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.parameter_hb())
    }
    fn parameter_hb(&mut self) -> R {
        self.enter(RULE_parameter);
        self.field_name()?;
        self.expect(COLON)?;
        self.type_expression()?;
        self.exit()?;
        Ok(())
    }
    fn signature(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.signature_hb())
    }
    fn signature_hb(&mut self) -> R {
        // identifier LPAREN parameterList? RPAREN ARROW typeExpression COLON
        self.identifier()?;
        self.expect(LPAREN)?;
        if self.is_in(NAME) {
            self.parameter_list()?;
        }
        self.expect(RPAREN)?;
        self.expect(ARROW)?;
        self.type_expression()?;
        self.expect(COLON)
    }
    /// constraintDefinition / deriveDefinition: one alternative with an inner block choice.
    fn body_definition(&mut self, rule: u16, body: u16) -> R {
        self.rule(move |p: &mut P<'a>| p.body_definition_hb(rule, body))
    }
    fn body_definition_hb(&mut self, rule: u16, body: u16) -> R {
        self.enter(rule);
        self.tok();
        self.signature()?;
        if self.is(NEWLINE) {
            self.block_open()?;
            self.body(body)?;
            self.expect(DEDENT)?;
        } else {
            self.expect(RETURN)?;
            self.expression()?;
            self.expect(NEWLINE)?;
        }
        self.exit()?;
        Ok(())
    }
    /// constraintBody / deriveBody (`NEWLINE* RETURN? expression NEWLINE NEWLINE*`) and
    /// functionBody (`RETURN` required), each recovering in its own frame.
    fn body(&mut self, rule: u16) -> R {
        self.rule(move |p: &mut P<'a>| p.body_hb(rule))
    }
    fn body_hb(&mut self, rule: u16) -> R {
        self.enter(rule);
        self.body_newlines(if rule == RULE_functionBody {
            TS::of(&[RETURN])
        } else {
            EXPR.union(TS::of(&[RETURN]))
        })?;
        if rule == RULE_functionBody {
            self.expect(RETURN)?;
            self.expression()?;
            self.expect(NEWLINE)?;
        } else if self.is(RETURN) {
            // `RETURN?`: the keyword or the name `return` (a call `return(a, b)`).
            self.word_tail = !self.fast;
            self.choose(2, |p, k| {
                if k == 0 {
                    p.tok();
                }
                p.expression()?;
                p.expect(NEWLINE)
            })?;
        } else {
            self.expression()?;
            self.expect(NEWLINE)?;
        }
        self.newlines();
        self.exit()?;
        Ok(())
    }
    fn function_definition(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.function_definition_hb())
    }
    fn function_definition_hb(&mut self) -> R {
        self.enter(RULE_functionDefinition);
        self.choose(2, |p, k| {
            p.expect(DEF)?;
            p.signature()?;
            if k == 0 {
                p.block_open()?;
                p.body(RULE_functionBody)?;
                p.expect(DEDENT)
            } else {
                p.expect(RETURN)?;
                p.expression()?;
                p.expect(NEWLINE)
            }
        })?;
        self.exit()?;
        Ok(())
    }

    // ---- shapes -----------------------------------------------------------
    fn shape_definition(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.shape_definition_hb())
    }
    fn shape_definition_hb(&mut self) -> R {
        self.enter(RULE_shapeDefinition);
        self.tok();
        self.identifier()?;
        self.expect(COLON)?;
        self.block_open()?;
        self.framed(|p| {
            p.enter(RULE_shapeBody);
            p.body_newlines(NAME)?;
            p.shape_item()?;
            loop {
                if p.is(NEWLINE) {
                    p.tok();
                } else if p.is_in(NAME) {
                    p.shape_item()?;
                } else {
                    break;
                }
            }
            p.exit()?;
            Ok(())
        })?;
        self.expect(DEDENT)?;
        self.exit()?;
        Ok(())
    }
    fn shape_item(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.shape_item_hb())
    }
    fn shape_item_hb(&mut self) -> R {
        self.enter(RULE_shapeItem);
        let start = self.pos;
        let saved = self.fail.take();
        let r = self.choose(4, |p, k| match k {
            0 => p.field_definition(),
            1 => p.check_definition(),
            2 => p.unique_definition(RULE_uniqueDefinition, UNIQUE),
            _ => p.unique_definition(RULE_indexDefinition, INDEX),
        });
        if r.is_err() && !self.fast && self.predicting == 0 && !self.abort {
            // _PiettoSimulator: a name followed by neither ':' nor '=' is predicted a field.
            if let Some(f) = &self.fail
                && f.kind == FailKind::NoViable
                && f.start == start
                && f.at == start + 1
                && IDENT.has(self.t[start].ty)
            {
                self.fail = saved;
                self.pos = start;
                self.field_definition()?;
                self.exit()?;
                return Ok(());
            }
        }
        if self.fail.is_none() {
            self.fail = saved;
        }
        r?;
        self.exit()?;
        Ok(())
    }
    fn field_definition(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.field_definition_hb())
    }
    fn field_definition_hb(&mut self) -> R {
        self.enter(RULE_fieldDefinition);
        self.field_name()?;
        self.expect(COLON)?;
        self.type_expression()?;
        if self.is(DERIVE) {
            self.enter(RULE_fieldDeriveClause);
            self.tok();
            self.expression()?;
            self.exit()?;
        }
        loop {
            if self.is(AT) {
                self.enter(RULE_fieldModifier);
                self.enter(RULE_annotation);
                self.tok();
                self.identifier()?;
                self.exit()?;
                self.exit()?;
            } else if self.is(ENSURE) {
                self.enter(RULE_fieldModifier);
                self.enter(RULE_fieldEnsureClause);
                self.tok();
                self.expression()?;
                self.exit()?;
                self.exit()?;
            } else {
                break;
            }
        }
        self.expect(NEWLINE)?;
        self.exit()?;
        Ok(())
    }
    fn check_definition(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.check_definition_hb())
    }
    fn check_definition_hb(&mut self) -> R {
        self.enter(RULE_checkDefinition);
        if self.la(1) == CHECK {
            self.tok();
            self.identifier()?;
            self.expect(COLON)?;
            self.predicate_suite()?;
        } else {
            self.identifier()?;
            self.expect(ASSIGN)?;
            self.expect(CHECK)?;
            self.expect(LPAREN)?;
            self.expression()?;
            self.expect(RPAREN)?;
            self.expect(NEWLINE)?;
        }
        self.exit()?;
        Ok(())
    }
    fn unique_definition(&mut self, rule: u16, word: u16) -> R {
        self.rule(move |p: &mut P<'a>| p.unique_definition_hb(rule, word))
    }
    fn unique_definition_hb(&mut self, rule: u16, word: u16) -> R {
        self.enter(rule);
        let paren = self.la(1) != word;
        if paren {
            self.identifier()?;
            self.expect(ASSIGN)?;
            self.expect(word)?;
            self.expect(LPAREN)?;
        } else {
            self.tok();
            self.identifier()?;
            self.expect(ON)?;
        }
        // fieldNames: `fieldName (COMMA fieldName)*`, whose own method neither enters a
        // frame nor recovers (a field name never fails but by an abort).
        self.field_name()?;
        self.list_rest(
            |p| Ok(p.is(COMMA)),
            |p| p.field_name(),
            |p| {
                if paren {
                    p.expect(RPAREN)?;
                }
                if word == INDEX && p.is(WHEN) {
                    p.tok();
                    p.expression()?;
                }
                p.expect(NEWLINE)
            },
        )?;
        self.exit()?;
        Ok(())
    }
    fn source_definition(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.source_definition_hb())
    }
    fn source_definition_hb(&mut self) -> R {
        self.enter(RULE_sourceDefinition);
        self.tok();
        self.identifier()?;
        if self.is(COLON) {
            self.tok();
            self.identifier()?;
        }
        self.expect_in(TS::of(&[IS, ASSIGN]))?;
        self.expression()?;
        self.expect(NEWLINE)?;
        self.exit()?;
        Ok(())
    }

    // ---- relations ----------------------------------------------------------
    fn relation_definition(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.relation_definition_hb())
    }
    fn relation_definition_hb(&mut self) -> R {
        let table = self.la(1) == TABLE;
        self.enter(if table {
            RULE_tableDefinition
        } else {
            RULE_queryDefinition
        });
        self.tok();
        if table {
            self.identifier()?;
        } else {
            self.query_header()?;
        }
        self.expect(COLON)?;
        self.block_open()?;
        loop {
            if self.la(1) != LET {
                self.relation_body()?;
                self.expect(DEDENT)?;
                break;
            }
            // letRelationDefinition* : another relation let, or the body's own lets.
            let k = self.choose(2, |p, k| {
                if k == 0 {
                    p.let_relation_definition()
                } else {
                    p.relation_body()?;
                    p.expect(DEDENT)
                }
            })?;
            if k == 1 {
                break;
            }
        }
        self.exit()?;
        Ok(())
    }
    fn query_header(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.query_header_hb())
    }
    fn query_header_hb(&mut self) -> R {
        self.enter(RULE_queryHeader);
        self.identifier()?;
        if self.is(LPAREN) {
            self.tok();
            self.parameter_list()?;
            self.expect(RPAREN)?;
        }
        self.exit()?;
        Ok(())
    }
    fn relation_body(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.relation_body_hb())
    }
    fn relation_body_hb(&mut self) -> R {
        if !self.is_in(TS::of(&[LET, FROM, UNION, INTERSECT, EXCEPT, VALUES])) {
            return self.mismatch();
        }
        if self.is_in(TS::of(&[UNION, INTERSECT, EXCEPT])) {
            self.set_operation_body()
        } else if self.is(VALUES) {
            self.values_body()
        } else {
            self.table_body()
        }
    }
    fn let_relation_definition(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.let_relation_definition_hb())
    }
    fn let_relation_definition_hb(&mut self) -> R {
        self.enter(RULE_letRelationDefinition);
        self.expect(LET)?;
        self.identifier()?;
        self.expect(COLON)?;
        self.block_open()?;
        if self.is(RECURSIVE) {
            self.recursive_body()?;
            self.expect(DEDENT)?;
            self.exit()?;
            return Ok(());
        }
        while self.is(CAPTURE) {
            self.framed(|p| {
                p.enter(RULE_captureClause);
                p.expect(CAPTURE)?;
                p.identifier()?;
                p.expect(NEWLINE)?;
                p.exit()?;
                Ok(())
            })?;
            self.newlines();
        }
        self.relation_body()?;
        self.expect(DEDENT)?;
        self.exit()?;
        Ok(())
    }
    fn values_body(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.values_body_hb())
    }
    fn values_body_hb(&mut self) -> R {
        self.enter(RULE_valuesBody);
        self.tok();
        self.expect(LPAREN)?;
        self.parameter_list()?;
        self.expect(RPAREN)?;
        if self.is(COLON) {
            self.tok();
            self.block_open()?;
            self.values_row()?;
            loop {
                if self.is(NEWLINE) {
                    self.tok();
                } else if self.is_in(EXPR) {
                    self.values_row()?;
                } else {
                    break;
                }
            }
            self.expect(DEDENT)?;
        } else {
            self.expect(NEWLINE)?;
            self.newlines();
        }
        self.exit()?;
        Ok(())
    }
    fn values_row(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.values_row_hb())
    }
    fn values_row_hb(&mut self) -> R {
        self.enter(RULE_valuesRow);
        self.expression()?;
        while self.is(COMMA) {
            self.tok();
            self.expression()?;
        }
        self.expect(NEWLINE)?;
        self.exit()?;
        Ok(())
    }
    fn set_operation_body(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.set_operation_body_hb())
    }
    fn set_operation_body_hb(&mut self) -> R {
        self.enter(RULE_setOperationBody);
        self.choose(2, |p, k| {
            p.enter(RULE_setOperationKind);
            p.expect_in(TS::of(&[UNION, INTERSECT, EXCEPT]))?;
            p.exit()?;
            if p.is_in(TS::of(&[ALL, DISTINCT])) {
                if p.la(2) == COLON || IDENT.has(p.la(2)) {
                    p.enter(RULE_setQuantifier);
                    p.tok();
                    p.exit()?;
                } else {
                    // The quantifier reading lives one token longer.
                    p.path_dies_at(p.pos + 1);
                }
            }
            if k == 0 {
                p.expect(COLON)?;
                p.block_open()?;
                p.set_operand()?;
                // `(setOperand | NEWLINE)* DEDENT`; `true`: an operand.
                while p.newlines_then(|p| {
                    if p.is(FROM) {
                        p.set_operand()?;
                        return Ok(true);
                    }
                    p.expect(DEDENT).map(|()| false)
                })? {}
                Ok(())
            } else {
                p.identifier()?;
                if !p.is(COMMA) && !p.err_mode && p.la(2) != COMMA {
                    // `(COMMA identifier)+` opens with a sync, which never conjures the COMMA.
                    return p.mismatch();
                }
                p.expect(COMMA)?;
                p.identifier()?;
                p.list_rest(
                    |p| Ok(p.is(COMMA)),
                    |p| p.identifier(),
                    |p| {
                        p.expect(NEWLINE)?;
                        p.newlines();
                        Ok(())
                    },
                )
            }
        })?;
        self.exit()?;
        Ok(())
    }
    fn set_operand(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.set_operand_hb())
    }
    fn set_operand_hb(&mut self) -> R {
        self.enter(RULE_setOperand);
        self.expect(FROM)?;
        self.identifier()?;
        self.expect(NEWLINE)?;
        self.exit()?;
        Ok(())
    }

    fn table_body(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.table_body_hb(false))
    }
    // checkRuleDefinition
    fn check_rule_definition(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.check_rule_definition_hb())
    }
    fn check_rule_definition_hb(&mut self) -> R {
        self.enter(RULE_checkRuleDefinition);
        self.tok();
        self.identifier()?;
        self.expect(COLON)?;
        self.block_open()?;
        self.rule(move |p: &mut P<'a>| p.table_body_hb(true))?;
        self.expect(DEDENT)?;
        self.exit()?;
        Ok(())
    }
    /// tableBody, or with `check` checkBody, which shares its lets, FROM and relation steps.
    fn table_body_hb(&mut self, check: bool) -> R {
        self.enter(if check {
            RULE_checkBody
        } else {
            RULE_tableBody
        });
        let rest = move |p: &mut P<'a>| {
            if check {
                p.check_body_rest()
            } else {
                p.table_body_rest()
            }
        };
        // `(queryLetDeclaration NEWLINE*)* fromClause`; `true`: a declaration.
        let lets = |p: &mut P<'a>| {
            if p.is(LET) {
                p.query_let_declaration()?;
                return Ok(true);
            }
            if !p.is(FROM) && !p.err_mode {
                return p.mismatch().map(|()| false);
            }
            // In error-recovery mode the sync does nothing: fromClause's match recovers.
            p.from_clause().map(|()| false)
        };
        if lets(self)? {
            while self.newlines_then(lets)? {}
        }
        // `NEWLINE* (relationStep NEWLINE*)*` and the rest; `true`: a step.
        while self.newlines_then(|p| {
            let a = p.la(1);
            p.note(TS::of(&[LET, WINDOW, WHERE, ASOF]).union(JOIN_KINDS));
            if a == LET {
                // (relationStep NEWLINE*)* or the `let:` clause after the steps.
                let k = p.choose(2, |p, k| if k == 0 { p.relation_step() } else { rest(p) })?;
                return Ok(k == 0);
            }
            if matches!(a, WINDOW | WHERE | ASOF) || JOIN_KINDS.has(a) {
                p.relation_step()?;
                return Ok(true);
            }
            rest(p).map(|()| false)
        })? {}
        self.exit()?;
        Ok(())
    }
    /// tableBody after its relation steps: `(letClause ...)? (groupByClause ...)? selectClause ...`.
    fn table_body_rest(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.table_body_rest_hb())
    }
    fn table_body_rest_hb(&mut self) -> R {
        let mut at = self.table_body_clause(0)?;
        while let Some(stage) = at {
            at = self.newlines_then(|p| p.table_body_clause(stage))?;
        }
        Ok(())
    }
    /// The rest's first clause at or after `stage` (0 let, 1 where after the let, 2 group
    /// by, 3 select, 4 a named window, 5 satisfying, 6 qualify, 7 order by, 8 limit) and
    /// the stage after it; `None`: no clause follows.
    fn table_body_clause(&mut self, stage: u8) -> Result<Option<u8>, ()> {
        if stage == 0 && self.is(LET) {
            self.let_clause()?;
            return Ok(Some(1));
        }
        if stage == 1 && self.is(WHERE) {
            self.where_clause()?;
            return Ok(Some(2));
        }
        if stage <= 2 && self.is(GROUP) {
            self.group_by_clause()?;
            return Ok(Some(3));
        }
        if stage <= 3 {
            if !self.is(SELECT) {
                return self.mismatch().map(|()| None);
            }
            self.select_clause()?;
            return Ok(Some(4));
        }
        if stage == 4 && self.is_in(TS::of(&[WINDOW, LET])) {
            self.named_window_declaration()?;
            return Ok(Some(4));
        }
        if stage <= 5 && self.is_in(TS::of(&[SATISFYING, HAVING])) {
            self.satisfying_clause()?;
            return Ok(Some(6));
        }
        if stage <= 6 && self.is(QUALIFY) {
            self.qualify_clause()?;
            return Ok(Some(7));
        }
        if stage <= 7 && self.is(ORDER) {
            self.order_by_clause()?;
            return Ok(Some(8));
        }
        if stage <= 8 && self.is(LIMIT) {
            self.enter(RULE_limitClause);
            self.tok();
            self.expression()?;
            self.expect(NEWLINE)?;
            self.exit()?;
            return Ok(Some(9));
        }
        Ok(None)
    }
    /// checkBody after its relation steps: `(letClause ...)? ... (selectClause ...)?
    /// (satisfyingClause ...)? ENSURE expression NEWLINE NEWLINE*`.
    fn check_body_rest(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.check_body_rest_hb())
    }
    fn check_body_rest_hb(&mut self) -> R {
        let mut at = self.check_body_clause(0)?;
        while let Some(stage) = at {
            at = self.newlines_then(|p| p.check_body_clause(stage))?;
        }
        Ok(())
    }
    /// The check body's first clause at or after `stage` (0 let, 1 where after the let, 2
    /// group by, 3 select, 4 satisfying, 5 ensure) and the stage after it; `None`: the
    /// `ensure` line has ended the body.
    fn check_body_clause(&mut self, stage: u8) -> Result<Option<u8>, ()> {
        if stage == 0 && self.is(LET) {
            self.let_clause()?;
            return Ok(Some(1));
        }
        if stage == 1 && self.is(WHERE) {
            self.where_clause()?;
            return Ok(Some(2));
        }
        if stage <= 2 && self.is(GROUP) {
            self.group_by_clause()?;
            return Ok(Some(3));
        }
        if stage <= 3 && self.is(SELECT) {
            self.select_clause()?;
            return Ok(Some(4));
        }
        if stage <= 4 && self.is_in(TS::of(&[SATISFYING, HAVING])) {
            self.satisfying_clause()?;
            return Ok(Some(5));
        }
        if stage <= 5 {
            self.expect(ENSURE)?;
            self.expression()?;
            self.expect(NEWLINE)?;
            return Ok(Some(6));
        }
        Ok(None)
    }
    fn relation_step(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.relation_step_hb())
    }
    fn relation_step_hb(&mut self) -> R {
        self.enter(RULE_relationStep);
        self.choose(4, |p, k| match k {
            0 => p.query_let_declaration(),
            1 => p.named_window_declaration(),
            2 => p.where_clause(),
            _ => p.join_clause(),
        })?;
        self.exit()?;
        Ok(())
    }
    fn query_let_declaration(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.query_let_declaration_hb())
    }
    fn query_let_declaration_hb(&mut self) -> R {
        self.enter(RULE_queryLetDeclaration);
        self.expect(LET)?;
        self.field_name()?;
        self.expect(ASSIGN)?;
        self.expression()?;
        self.expect(NEWLINE)?;
        self.exit()?;
        Ok(())
    }
    fn from_clause(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.from_clause_hb())
    }
    fn from_clause_hb(&mut self) -> R {
        self.enter(RULE_fromClause);
        self.expect(FROM)?;
        self.identifier()?;
        if self.is(NEWLINE) {
            self.tok();
        } else if self.is(LPAREN) {
            self.call_suffix()?;
            self.expect(AS)?;
            self.identifier()?;
            self.expect(NEWLINE)?;
        } else {
            return self.mismatch();
        }
        self.exit()?;
        Ok(())
    }
    fn join_kind(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.join_kind_hb())
    }
    fn join_kind_hb(&mut self) -> R {
        self.enter(RULE_joinKind);
        self.expect_in(JOIN_KINDS)?;
        self.exit()?;
        Ok(())
    }
    fn join_clause(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.join_clause_hb())
    }
    fn join_clause_hb(&mut self) -> R {
        self.enter(RULE_joinClause);
        self.choose(5, |p, k| {
            if k == 4 {
                p.expect(ASOF)?;
            }
            p.join_kind()?;
            p.expect(JOIN)?;
            p.identifier()?;
            match k {
                0..=2 => {
                    p.expect(AS)?;
                    p.identifier()?;
                    if k == 1 {
                        return p.expect(NEWLINE);
                    }
                    p.expect(COLON)?;
                    if k == 0 {
                        p.block_open()?;
                        p.join_body()?;
                        p.expect(DEDENT)
                    } else {
                        p.join_inline_step()
                    }
                }
                _ => {
                    if p.is(ON) {
                        p.tok();
                        p.expression()?;
                    }
                    p.expect(NEWLINE)
                }
            }
        })?;
        self.exit()?;
        Ok(())
    }
    fn join_inline_step(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.join_inline_step_hb())
    }
    fn join_inline_step_hb(&mut self) -> R {
        self.enter(RULE_joinInlineStep);
        if self.is(FROM) {
            self.tok();
            self.identifier()?;
            self.expect(NEWLINE)?;
        } else if self.is(VIA) {
            self.join_traversal_step()?;
        } else if self.is(ON) {
            self.join_on_clause()?;
        } else {
            return self.no_viable_here(TS::of(&[FROM, VIA, ON]));
        }
        self.exit()?;
        Ok(())
    }
    fn join_body(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.join_body_hb())
    }
    fn join_body_hb(&mut self) -> R {
        self.enter(RULE_joinBody);
        self.newlines();
        if self.is(FROM) {
            self.tok();
            self.identifier()?;
            self.expect(NEWLINE)?;
            self.newlines();
        }
        while self.is(VIA) {
            self.join_traversal_step()?;
            self.newlines();
        }
        if self.is(ON) {
            self.join_on_clause()?;
            self.newlines();
        }
        self.exit()?;
        Ok(())
    }
    fn join_traversal_step(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.join_traversal_step_hb())
    }
    fn join_traversal_step_hb(&mut self) -> R {
        self.enter(RULE_joinTraversalStep);
        self.tok();
        self.identifier()?;
        if self.is(COLON) {
            self.tok();
            self.identifier()?;
            self.expect(ARROW)?;
            self.identifier()?;
        }
        self.expect(NEWLINE)?;
        self.exit()?;
        Ok(())
    }
    fn join_on_clause(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.join_on_clause_hb())
    }
    fn join_on_clause_hb(&mut self) -> R {
        self.enter(RULE_joinOnClause);
        self.tok();
        self.expression()?;
        self.expect(NEWLINE)?;
        self.exit()?;
        Ok(())
    }

    /// One alternative of a list clause: `WORDS DISTINCT? COLON NEWLINE block` (k = 0)
    /// or `WORDS DISTINCT? COLON? line (INDENT block DEDENT)?` (k = 1).
    fn list_alt(
        &mut self,
        k: usize,
        words: &[u16],
        distinct: bool,
        colon_required: bool,
        body_rule: u16,
        line: fn(&mut P<'a>) -> R,
        line_first: TS,
    ) -> R {
        self.rule(move |p: &mut P<'a>| {
            p.list_alt_hb(
                k,
                words,
                distinct,
                colon_required,
                body_rule,
                line,
                line_first,
            )
        })
    }
    fn list_alt_hb(
        &mut self,
        k: usize,
        words: &[u16],
        distinct: bool,
        colon_required: bool,
        body_rule: u16,
        line: fn(&mut P<'a>) -> R,
        line_first: TS,
    ) -> R {
        for &w in words {
            self.expect(w)?;
        }
        let rest =
            move |p: &mut P<'a>| p.list_alt_rest(k, colon_required, body_rule, line, line_first);
        if distinct && self.is(DISTINCT) {
            // `DISTINCT?`: the keyword or the name `distinct` (a call `distinct(a, b)`).
            self.word_tail = !self.fast;
            self.choose(2, |p, j| {
                if j == 0 {
                    p.tok();
                }
                rest(p)
            })?;
            return Ok(());
        }
        rest(self)
    }
    fn list_alt_rest(
        &mut self,
        k: usize,
        colon_required: bool,
        body_rule: u16,
        line: fn(&mut P<'a>) -> R,
        line_first: TS,
    ) -> R {
        if k == 0 {
            self.expect(COLON)?;
            self.block_open()?;
            self.list_body(body_rule, line, line_first)?;
            self.expect(DEDENT)
        } else {
            if colon_required {
                self.expect(COLON)?;
            } else {
                self.opt(COLON);
            }
            line(self)?;
            if self.is(INDENT) && (body_rule != RULE_orderByBody || self.order_block_enters()) {
                self.tok();
                self.list_body(body_rule, line, line_first)?;
                self.expect(DEDENT)?;
            }
            Ok(())
        }
    }
    /// `(INDENT orderByBody DEDENT)?` after a one-line `order by`: SLL also reads on
    /// past the clause, which can end a window item on a select header line, into that
    /// line's `(INDENT selectBody DEDENT)?`; a block that fails no later than that
    /// reading is skipped (the reading dies last or ended the rule).
    fn order_block_enters(&mut self) -> bool {
        if self.predicting > 0 {
            return true;
        }
        let m = self.mark();
        let outer_far = self.spec_far;
        self.spec += 1;
        self.predicting += 1;
        let reach = |p: &mut Self, select: bool| {
            p.spec_far = 0;
            p.tok();
            let r = if select {
                p.list_body(RULE_selectBody, P::select_line, EXPR)
            } else {
                p.list_body(RULE_orderByBody, P::order_by_line, EXPR)
                    .and_then(|()| p.expect(DEDENT))
            };
            let at = if r.is_ok() {
                usize::MAX
            } else {
                p.spec_fail.max(p.spec_far)
            };
            p.reset(&m);
            at
        };
        let block = reach(self, false);
        let select = reach(self, true);
        self.predicting -= 1;
        self.spec -= 1;
        self.spec_far = outer_far;
        block == usize::MAX || block > select
    }
    fn list_body(&mut self, body_rule: u16, line: fn(&mut P<'a>) -> R, line_first: TS) -> R {
        self.rule(move |p: &mut P<'a>| p.list_body_hb(body_rule, line, line_first))
    }
    fn list_body_hb(&mut self, body_rule: u16, line: fn(&mut P<'a>) -> R, line_first: TS) -> R {
        self.enter(body_rule);
        self.body_newlines(line_first)?;
        self.list_line(line, line_first)?;
        loop {
            if self.is(NEWLINE) {
                self.tok();
            } else if self.is_in(line_first) {
                self.list_line(line, line_first)?;
            } else {
                break;
            }
        }
        self.exit()?;
        Ok(())
    }
    /// `line` of a list body, as a place the H1 pass resumes at.  An insertion taken on trust
    /// at its end that neither another line nor the DEDENT every caller expects after the
    /// body can follow is disproved here, as the caller's DEDENT would (each line of a body
    /// after a missing NEWLINE parsed the body again from its start, quadratic).
    fn list_line(&mut self, line: fn(&mut P<'a>) -> R, line_first: TS) -> R {
        self.resuming(|p| {
            line(p)?;
            if p.live()
                && !p.abort
                && p.pending_ins.is_some_and(|(at, _)| at == p.pos)
                && !p.is(NEWLINE)
                && !p.is_in(line_first)
                && p.la(1) != DEDENT
                && p.pending_error()
            {
                return Err(());
            }
            Ok(())
        })
    }
    fn let_clause(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.let_clause_hb())
    }
    fn let_clause_hb(&mut self) -> R {
        self.enter(RULE_letClause);
        self.choose(2, |p, k| {
            p.list_alt(k, &[LET], false, true, RULE_letBody, P::let_line, NAME)
        })?;
        self.exit()?;
        Ok(())
    }
    fn let_line(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.let_line_hb())
    }
    fn let_line_hb(&mut self) -> R {
        self.enter(RULE_letLine);
        self.let_binding()?;
        self.list_rest(
            |p| p.list_next(NAME, NEWLINE),
            |p| p.let_binding(),
            |p| p.comma_end(NEWLINE),
        )?;
        self.exit()?;
        Ok(())
    }
    fn let_binding(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.let_binding_hb())
    }
    fn let_binding_hb(&mut self) -> R {
        self.enter(RULE_letBinding);
        self.field_name()?;
        self.expect(ASSIGN)?;
        self.expression()?;
        self.exit()?;
        Ok(())
    }
    fn where_clause(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.where_clause_hb())
    }
    fn where_clause_hb(&mut self) -> R {
        self.enter(RULE_whereClause);
        self.choose(2, |p, k| {
            p.expect(WHERE)?;
            if k == 0 {
                p.expression()?;
                p.expect(NEWLINE)?;
                if p.is(INDENT) {
                    p.tok();
                    p.predicate_body()?;
                    p.expect(DEDENT)?;
                }
                Ok(())
            } else {
                p.expect(COLON)?;
                p.predicate_suite()
            }
        })?;
        self.exit()?;
        Ok(())
    }
    fn predicate_suite(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.predicate_suite_hb())
    }
    fn predicate_suite_hb(&mut self) -> R {
        self.enter(RULE_predicateSuite);
        if !self.is_in(EXPR.union(TS::of(&[NEWLINE, AND, OR]))) {
            return self.no_viable_here(TS::EMPTY);
        }
        if self.is(NEWLINE) {
            self.block_open()?;
            self.predicate_body()?;
            self.expect(DEDENT)?;
        } else {
            self.predicate_line()?;
            if self.is(INDENT) {
                self.tok();
                self.predicate_body()?;
                self.expect(DEDENT)?;
            }
        }
        self.exit()?;
        Ok(())
    }
    fn predicate_body(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.predicate_body_hb())
    }
    fn predicate_body_hb(&mut self) -> R {
        self.list_body(
            RULE_predicateBody,
            P::predicate_line,
            EXPR.union(TS::of(&[AND, OR])),
        )
    }
    fn predicate_line(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.predicate_line_hb())
    }
    fn predicate_line_hb(&mut self) -> R {
        self.enter(RULE_predicateLine);
        if self.is_in(TS::of(&[AND, OR])) {
            self.tok();
        }
        self.expression()?;
        self.expect(NEWLINE)?;
        self.exit()?;
        Ok(())
    }
    fn group_by_clause(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.group_by_clause_hb())
    }
    fn group_by_clause_hb(&mut self) -> R {
        self.enter(RULE_groupByClause);
        self.choose(2, |p, k| {
            p.list_alt(
                k,
                &[GROUP, BY],
                false,
                false,
                RULE_groupByBody,
                P::group_by_line,
                GROUP_KEY,
            )
        })?;
        self.exit()?;
        Ok(())
    }
    fn group_by_line(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.group_by_line_hb())
    }
    fn group_by_line_hb(&mut self) -> R {
        self.enter(RULE_groupByLine);
        self.group_by_item()?;
        self.list_rest(
            |p| p.list_next(GROUP_KEY, NEWLINE),
            |p| p.group_by_item(),
            |p| p.comma_end(NEWLINE),
        )?;
        self.exit()?;
        Ok(())
    }
    fn group_by_item(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.group_by_item_hb())
    }
    fn group_by_item_hb(&mut self) -> R {
        self.enter(RULE_groupByItem);
        if self.is(NUMBER) {
            self.tok();
        } else if self.is_in(NAME) {
            self.dotted_name()?;
        } else if self.is_in(GROUPING_SETS) {
            self.grouping_sets()?;
        } else {
            return self.no_viable_here(GROUP_KEY);
        }
        self.exit()?;
        Ok(())
    }
    fn grouping_sets(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.grouping_sets_hb())
    }
    fn grouping_sets_hb(&mut self) -> R {
        self.enter(RULE_groupingSets);
        let sets = self.is(GROUPING);
        self.tok();
        if sets {
            self.expect(SETS)?;
        }
        self.expect(LPAREN)?;
        if sets {
            self.name_list(NAME.union(TS::of(&[LPAREN])), P::grouping_set)?;
        } else {
            self.name_list(NAME, P::dotted_name)?;
        }
        self.exit()?;
        Ok(())
    }
    fn grouping_set(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.grouping_set_hb())
    }
    fn grouping_set_hb(&mut self) -> R {
        self.enter(RULE_groupingSet);
        if self.is(LPAREN) {
            self.tok();
            if self.is(RPAREN) {
                self.tok();
            } else {
                self.name_list(NAME, P::dotted_name)?;
            }
        } else {
            self.dotted_name()?;
        }
        self.exit()?;
        Ok(())
    }
    /// `item (COMMA item)* COMMA? RPAREN`, where a token of `first` starts each item.
    fn name_list(&mut self, first: TS, item: fn(&mut P<'a>) -> R) -> R {
        item(self)?;
        self.list_rest(
            |p| p.list_next(first, RPAREN),
            item,
            |p| p.comma_end(RPAREN),
        )
    }
    fn select_clause(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.select_clause_hb())
    }
    fn select_clause_hb(&mut self) -> R {
        self.enter(RULE_selectClause);
        self.choose(2, |p, k| {
            p.list_alt(
                k,
                &[SELECT],
                true,
                false,
                RULE_selectBody,
                P::select_line,
                EXPR,
            )
        })?;
        self.exit()?;
        Ok(())
    }
    /// The token after the `)` of the dotted call that starts at `i` and ends on its line.
    fn after_call(&self, mut i: usize) -> Option<usize> {
        let ty = |i: usize| if i < self.t.len() { self.t[i].ty } else { EOF };
        if !NAME.has(ty(i)) {
            return None;
        }
        i += 1;
        while ty(i) == DOT && NAME.has(ty(i + 1)) {
            i += 2;
        }
        if ty(i) != LPAREN {
            return None;
        }
        let mut depth = 0i64;
        while i < self.t.len() {
            let k = ty(i);
            depth += (k == LPAREN) as i64 - (k == RPAREN) as i64;
            if depth == 0 {
                return Some(i + 1);
            }
            if is_layout_ty(k) {
                return None;
            }
            i += 1;
        }
        None
    }
    /// Whether a window part follows the dotted call at `i`.
    fn window_call_at(&self, i: usize) -> bool {
        (self.after_call(i))
            .is_some_and(|end| self.t.get(end).is_some_and(|t| WINDOW_TAIL.has(t.ty)))
    }
    /// Whether a window that is a block follows the dotted call at `i`.
    fn window_block_at(&self, i: usize) -> bool {
        let ty = |i: usize| self.t.get(i).map_or(EOF, |token| token.ty);
        (self.after_call(i))
            .and_then(|end| self.window_part_at(end))
            .is_some_and(|window| ty(window + 1 + usize::from(IDENT.has(ty(window + 1)))) == COLON)
    }
    fn select_line(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.select_line_hb())
    }
    fn select_line_hb(&mut self) -> R {
        self.enter(RULE_selectLine);
        self.choose(2, |p, k| {
            if k == 0 {
                if p.fast && !p.window_block_at(p.pos + 2) {
                    return p.mismatch();
                }
                p.enter(RULE_selectWindowItem);
                p.field_name()?;
                p.expect(ASSIGN)?;
                p.window_expression()?;
                p.exit()?;
                Ok(())
            } else {
                p.select_item()?;
                p.list_rest(
                    |p| p.list_next(EXPR, NEWLINE),
                    |p| p.select_item(),
                    |p| p.comma_end(NEWLINE),
                )
            }
        })?;
        self.exit()?;
        Ok(())
    }
    fn select_item(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.select_item_hb())
    }
    fn select_item_hb(&mut self) -> R {
        self.enter(RULE_selectItem);
        let collect = NAME.has(self.la(1))
            && self.la(2) == ASSIGN
            && self.la(3) == COLLECT
            && IDENT.has(self.la(4));
        if self.predicting == 0 && collect {
            // ANTLR predicts `name = collect relation`; _PiettoSimulator keeps it only
            // when the item ends there, else it is `name = expression`.
            self.field_name()?;
            self.expect(ASSIGN)?;
            if matches!(self.la(3), COMMA | NEWLINE) {
                self.expect(COLLECT)?;
                self.identifier()?;
            } else {
                self.expression()?;
            }
            self.exit()?;
            return Ok(());
        }
        self.choose(3, |p, k| match k {
            0 => {
                p.field_name()?;
                p.expect(ASSIGN)?;
                p.expect(COLLECT)?;
                p.identifier()?;
                p.follow(TS::of(&[COMMA, NEWLINE]))
            }
            1 => {
                p.field_name()?;
                p.expect(ASSIGN)?;
                p.expression()?;
                p.follow(TS::of(&[COMMA, NEWLINE]))
            }
            _ => {
                p.expression()?;
                p.follow(TS::of(&[COMMA, NEWLINE]))
            }
        })?;
        self.exit()?;
        Ok(())
    }
    fn window_expression(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.window_expression_hb())
    }
    fn window_expression_hb(&mut self) -> R {
        self.enter(RULE_windowExpression);
        self.dotted_name()?;
        self.call_suffix()?;
        self.window_modifiers()?;
        self.window_spec()?;
        self.exit()?;
        Ok(())
    }
    /// The `window` of a call's window part that starts at `i`: its direction and NULL treatment,
    /// if any, and `window`. A clause word after a call, such as `from`, starts none by itself.
    fn window_part_at(&self, mut i: usize) -> Option<usize> {
        let ty = |i: usize| self.t.get(i).map_or(EOF, |token| token.ty);
        if ty(i) == FROM && matches!(ty(i + 1), FIRST | LAST) {
            i += 2;
        }
        if matches!(ty(i), RESPECT | IGNORE) && ty(i + 1) == NULLS {
            i += 2;
        }
        (ty(i) == WINDOW).then_some(i)
    }
    /// Whether an expression here may hold a window call: one in a select item, and one in a
    /// window call, where the builder refuses it by name.
    fn takes_window(&self) -> bool {
        self.stack.iter().any(|&node| {
            matches!(
                self.nodes[node as usize].rule,
                RULE_selectLine | RULE_qualifyWindowExpression
            )
        })
    }
    fn expression_window(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.expression_window_hb())
    }
    fn expression_window_hb(&mut self) -> R {
        self.enter(RULE_expressionWindow);
        self.window_modifiers()?;
        self.expect(WINDOW)?;
        if self.is_in(IDENT) {
            self.identifier()?;
            if self.is(LPAREN) {
                self.compact_parens()?;
            }
        } else {
            self.compact_parens()?;
        }
        self.exit()?;
        Ok(())
    }
    fn window_modifiers(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.window_modifiers_hb())
    }
    fn window_modifiers_hb(&mut self) -> R {
        // A window spec starts with WINDOW.
        self.sync_block(TS::of(&[FROM, RESPECT, IGNORE, WINDOW]))?;
        if self.is(FROM) {
            self.enter(RULE_nthValueDirection);
            self.tok();
            self.expect_in(TS::of(&[FIRST, LAST]))?;
            self.exit()?;
        }
        self.sync_block(TS::of(&[RESPECT, IGNORE, WINDOW]))?;
        if self.is_in(TS::of(&[RESPECT, IGNORE])) {
            self.enter(RULE_nullTreatment);
            self.tok();
            self.expect(NULLS)?;
            self.exit()?;
        }
        Ok(())
    }
    fn window_spec(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.window_spec_hb())
    }
    fn window_spec_hb(&mut self) -> R {
        self.enter(RULE_windowSpec);
        self.choose(3, |p, k| {
            p.expect(WINDOW)?;
            match k {
                0 => {
                    p.expect(COLON)?;
                    p.block_open()?;
                    p.window_spec_body()?;
                    p.expect(DEDENT)
                }
                1 => {
                    p.identifier()?;
                    p.expect(COLON)?;
                    p.block_open()?;
                    p.window_spec_body()?;
                    p.expect(DEDENT)
                }
                _ => {
                    if p.is_in(IDENT) {
                        p.identifier()?;
                    }
                    p.expect(COLON)?;
                    p.window_inline_clause()
                }
            }
        })?;
        self.exit()?;
        Ok(())
    }
    fn compact_parens(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.compact_parens_hb())
    }
    fn compact_parens_hb(&mut self) -> R {
        self.expect(LPAREN)?;
        if self.is_in(TS::of(&[PARTITION, ORDER, ROWS, RANGE, GROUPS])) {
            self.compact_window_spec()?;
        }
        self.expect(RPAREN)
    }
    fn qualify_inline_window_spec(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.qualify_inline_window_spec_hb())
    }
    fn qualify_inline_window_spec_hb(&mut self) -> R {
        self.enter(RULE_qualifyInlineWindowSpec);
        if self.is(WINDOW) && !matches!(self.la(2), COLON | LPAREN) {
            // Both alternatives start with WINDOW: ANTLR decides on the second token.
            let start = self.pos;
            return self.no_viable(start, start + 1, TS::of(&[COLON, LPAREN]));
        }
        self.expect(WINDOW)?;
        if self.is(COLON) {
            self.tok();
            self.block_open()?;
            self.window_spec_body()?;
            self.expect(DEDENT)?;
        } else {
            self.compact_parens()?;
        }
        self.exit()?;
        Ok(())
    }
    fn named_window_declaration(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.named_window_declaration_hb())
    }
    fn named_window_declaration_hb(&mut self) -> R {
        self.enter(RULE_namedWindowDeclaration);
        self.choose(5, |p, k| {
            if k <= 2 {
                p.expect(WINDOW)?;
                p.identifier()?;
                if p.is(ASSIGN) {
                    p.tok();
                    p.identifier()?;
                }
                match k {
                    0 => p.expect(NEWLINE),
                    1 => {
                        p.expect(COLON)?;
                        p.block_open()?;
                        p.window_spec_body()?;
                        p.expect(DEDENT)
                    }
                    _ => {
                        p.expect(COLON)?;
                        p.window_inline_clause()
                    }
                }
            } else {
                p.expect(LET)?;
                p.identifier()?;
                p.expect(ASSIGN)?;
                p.expect(WINDOW)?;
                if k == 3 {
                    if p.is_in(IDENT) {
                        p.identifier()?;
                    }
                    p.compact_parens()?;
                } else {
                    p.identifier()?;
                }
                p.expect(NEWLINE)
            }
        })?;
        self.exit()?;
        Ok(())
    }
    fn order_items(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.order_items_hb())
    }
    fn order_items_hb(&mut self) -> R {
        self.order_item()?;
        while self.is(COMMA) {
            self.tok();
            self.order_item()?;
        }
        Ok(())
    }
    fn compact_window_spec(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.compact_window_spec_hb())
    }
    fn compact_window_spec_hb(&mut self) -> R {
        self.enter(RULE_compactWindowSpec);
        if self.is(PARTITION) {
            self.tok();
            self.expect(BY)?;
            self.expression()?;
            while self.is(COMMA) {
                self.tok();
                self.expression()?;
            }
            if self.is(ORDER) {
                self.tok();
                self.expect(BY)?;
                self.order_items()?;
            }
            if self.is_in(TS::of(&[ROWS, RANGE, GROUPS])) {
                self.window_frame(RULE_compactWindowFrame, false)?;
            }
        } else if self.is(ORDER) {
            self.tok();
            self.expect(BY)?;
            self.order_items()?;
            if self.is_in(TS::of(&[ROWS, RANGE, GROUPS])) {
                self.window_frame(RULE_compactWindowFrame, false)?;
            }
        } else {
            self.window_frame(RULE_compactWindowFrame, false)?;
        }
        self.exit()?;
        Ok(())
    }
    fn window_frame(&mut self, rule: u16, newline: bool) -> R {
        self.rule(move |p: &mut P<'a>| p.window_frame_hb(rule, newline))
    }
    fn window_frame_hb(&mut self, rule: u16, newline: bool) -> R {
        self.enter(rule);
        self.expect_in(TS::of(&[ROWS, RANGE, GROUPS]))?;
        if self.is(BETWEEN) {
            self.tok();
            self.frame_bound()?;
            self.expect(AND)?;
            self.frame_bound()?;
        } else {
            self.frame_bound()?;
        }
        if self.is(EXCLUDE) {
            self.tok();
            match self.la(1) {
                NO => {
                    self.tok();
                    self.expect(OTHERS)?;
                }
                CURRENT => {
                    self.tok();
                    self.expect(ROW)?;
                }
                GROUP | TIES => self.tok(),
                _ => return self.no_viable_here(TS::of(&[NO, CURRENT, GROUP, TIES])),
            }
        }
        if newline {
            self.expect(NEWLINE)?;
        }
        self.exit()?;
        Ok(())
    }
    fn frame_bound(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.frame_bound_hb())
    }
    fn frame_bound_hb(&mut self) -> R {
        // What ANTLR's prediction takes after a one-name expression in frameBound
        // (tools/syntax/look_after_name.py).
        const BOUND_NAME_NEXT: TS = TS::of(&[
            AND, BETWEEN, DOT, EQ, FOLLOWING, GE, GT, IF, IN, IS, LE, LIKE, LPAREN, LT, MINUS, NE,
            NOT, OR, PERCENT, PLUS, PRECEDING, SLASH, STAR,
        ]);
        self.enter(RULE_frameBound);
        if (self.la(1) == UNBOUNDED && matches!(self.la(2), PRECEDING | FOLLOWING))
            || (self.la(1) == CURRENT && self.la(2) == ROW)
        {
            self.tok();
            self.tok();
        } else if matches!(self.la(1), UNBOUNDED | CURRENT) && !BOUND_NAME_NEXT.has(self.la(2)) {
            // The keyword reading and the name reading both die on the second token.
            let start = self.pos;
            return self.no_viable(start, start + 1, EXPR);
        } else {
            self.expression()?;
            self.expect_in(TS::of(&[PRECEDING, FOLLOWING]))?;
        }
        self.exit()?;
        Ok(())
    }
    fn window_inline_clause(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.window_inline_clause_hb())
    }
    fn window_inline_clause_hb(&mut self) -> R {
        self.enter(RULE_windowInlineClause);
        if self.is(PARTITION) {
            self.partition_by_clause()?;
        } else if self.is(ORDER) {
            self.order_by_clause()?;
        } else if self.is_in(TS::of(&[ROWS, RANGE, GROUPS])) {
            self.window_frame(RULE_windowFrameClause, true)?;
        } else {
            return self.no_viable_here(TS::of(&[PARTITION, ORDER, ROWS, RANGE, GROUPS]));
        }
        self.exit()?;
        Ok(())
    }
    fn window_spec_body(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.window_spec_body_hb())
    }
    fn window_spec_body_hb(&mut self) -> R {
        self.enter(RULE_windowSpecBody);
        self.newlines_then(|p| {
            if p.is(PARTITION) {
                p.partition_by_clause()?;
                p.newlines();
                if p.is(ORDER) {
                    p.order_by_clause()?;
                    p.newlines();
                }
                if p.is_in(TS::of(&[ROWS, RANGE, GROUPS])) {
                    p.window_frame(RULE_windowFrameClause, true)?;
                    p.newlines();
                }
            } else if p.is(ORDER) {
                p.order_by_clause()?;
                p.newlines();
                if p.is_in(TS::of(&[ROWS, RANGE, GROUPS])) {
                    p.window_frame(RULE_windowFrameClause, true)?;
                    p.newlines();
                }
            } else if p.is_in(TS::of(&[ROWS, RANGE, GROUPS])) {
                p.window_frame(RULE_windowFrameClause, true)?;
                p.newlines();
            } else {
                return p.no_viable_here(TS::of(&[PARTITION, ORDER, ROWS, RANGE, GROUPS]));
            }
            Ok(())
        })?;
        self.exit()?;
        Ok(())
    }
    fn partition_by_clause(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.partition_by_clause_hb())
    }
    fn partition_by_clause_hb(&mut self) -> R {
        self.enter(RULE_partitionByClause);
        self.choose(2, |p, k| {
            p.list_alt(
                k,
                &[PARTITION, BY],
                false,
                false,
                RULE_windowPartitionBody,
                P::window_partition_line,
                EXPR,
            )
        })?;
        self.exit()?;
        Ok(())
    }
    fn window_partition_line(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.window_partition_line_hb())
    }
    fn window_partition_line_hb(&mut self) -> R {
        self.enter(RULE_windowPartitionLine);
        self.window_partition_item()?;
        self.list_rest(
            |p| p.list_next(EXPR, NEWLINE),
            |p| p.window_partition_item(),
            |p| p.comma_end(NEWLINE),
        )?;
        self.exit()?;
        Ok(())
    }
    fn window_partition_item(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.window_partition_item_hb())
    }
    fn window_partition_item_hb(&mut self) -> R {
        self.enter(RULE_windowPartitionItem);
        self.expression()?;
        self.exit()?;
        Ok(())
    }
    fn satisfying_clause(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.satisfying_clause_hb())
    }
    fn satisfying_clause_hb(&mut self) -> R {
        self.enter(RULE_satisfyingClause);
        self.choose(2, |p, k| {
            if k == 0 {
                p.expect_in(TS::of(&[SATISFYING, HAVING]))?;
                p.expect(COLON)?;
                p.predicate_suite()
            } else {
                p.expect(HAVING)?;
                p.expression()?;
                p.expect(NEWLINE)
            }
        })?;
        self.exit()?;
        Ok(())
    }
    fn qualify_clause(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.qualify_clause_hb())
    }
    fn qualify_clause_hb(&mut self) -> R {
        self.enter(RULE_qualifyClause);
        self.choose(2, |p, k| {
            p.expect(QUALIFY)?;
            if k == 0 {
                p.expect(COLON)?;
                p.block_open()?;
                p.list_body(
                    RULE_qualifyBody,
                    P::qualify_line,
                    EXPR.union(TS::of(&[AND, OR])),
                )?;
                p.expect(DEDENT)
            } else {
                p.qexpression()?;
                p.expect(NEWLINE)
            }
        })?;
        self.exit()?;
        Ok(())
    }
    fn qualify_line(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.qualify_line_hb())
    }
    fn qualify_line_hb(&mut self) -> R {
        self.enter(RULE_qualifyLine);
        if self.is_in(TS::of(&[AND, OR])) {
            self.tok();
        }
        self.qexpression()?;
        self.expect(NEWLINE)?;
        self.exit()?;
        Ok(())
    }
    fn order_by_clause(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.order_by_clause_hb())
    }
    fn order_by_clause_hb(&mut self) -> R {
        self.enter(RULE_orderByClause);
        self.choose(2, |p, k| {
            p.list_alt(
                k,
                &[ORDER, BY],
                false,
                false,
                RULE_orderByBody,
                P::order_by_line,
                EXPR,
            )
        })?;
        self.exit()?;
        Ok(())
    }
    fn order_by_line(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.order_by_line_hb())
    }
    fn order_by_line_hb(&mut self) -> R {
        self.enter(RULE_orderByLine);
        self.order_item()?;
        self.list_rest(
            |p| p.list_next(EXPR, NEWLINE),
            |p| p.order_item(),
            |p| p.comma_end(NEWLINE),
        )?;
        self.exit()?;
        Ok(())
    }
    fn order_item(&mut self) -> R {
        let outer = self.order_item_start;
        let result = self.rule(move |p: &mut P<'a>| p.order_item_hb());
        self.order_item_start = outer;
        result
    }
    /// Whether the token at `pos` belongs to the key of an order item and not to brackets in it:
    /// `nulls first` may follow there.
    fn in_order_key(&self) -> bool {
        let mut open = 0_i32;
        self.order_item_start <= self.pos
            && (self.order_item_start..self.pos).all(|at| {
                match self.t[at].ty {
                    LPAREN => open += 1,
                    RPAREN => open -= 1,
                    _ => {}
                }
                open >= 0
            })
            && open == 0
    }
    fn order_item_hb(&mut self) -> R {
        self.enter(RULE_orderItem);
        self.order_item_start = self.pos;
        self.expression()?;
        if self.is_in(TS::of(&[ASC, DESC])) {
            self.tok();
        }
        if self.is(NULLS) {
            self.tok();
            self.expect_in(TS::of(&[FIRST, LAST]))?;
        }
        self.exit()?;
        Ok(())
    }

    // ---- expressions (q = the qualify copy of the expression rules) ------
    pub fn expression(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.expression_hb())
    }
    fn expression_hb(&mut self) -> R {
        self.enter(RULE_expression);
        self.conditional(false)?;
        self.exit()?;
        Ok(())
    }
    fn qexpression(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.qexpression_hb())
    }
    fn qexpression_hb(&mut self) -> R {
        self.enter(RULE_qualifyExpression);
        self.conditional(true)?;
        self.exit()?;
        Ok(())
    }
    fn conditional(&mut self, q: bool) -> R {
        self.rule(move |p: &mut P<'a>| p.conditional_hb(q))
    }
    fn conditional_hb(&mut self, q: bool) -> R {
        self.enter(if q {
            RULE_qualifyConditionalExpression
        } else {
            RULE_conditionalExpression
        });
        self.or_expr(q)?;
        if self.is(IF) {
            self.tok();
            self.or_expr(q)?;
            self.expect(ELSE)?;
            self.conditional(q)?;
        }
        self.exit()?;
        Ok(())
    }
    fn or_expr(&mut self, q: bool) -> R {
        self.rule(move |p: &mut P<'a>| p.or_expr_hb(q))
    }
    fn or_expr_hb(&mut self, q: bool) -> R {
        self.enter(if q {
            RULE_qualifyOrExpression
        } else {
            RULE_orExpression
        });
        self.and_expr(q)?;
        while self.is(OR) {
            self.resuming(|p| {
                p.tok();
                p.and_expr(q)
            })?;
        }
        self.exit()?;
        Ok(())
    }
    fn and_expr(&mut self, q: bool) -> R {
        self.rule(move |p: &mut P<'a>| p.and_expr_hb(q))
    }
    fn and_expr_hb(&mut self, q: bool) -> R {
        self.enter(if q {
            RULE_qualifyAndExpression
        } else {
            RULE_andExpression
        });
        self.not_expr(q)?;
        while self.is(AND) {
            self.resuming(|p| {
                p.tok();
                p.not_expr(q)
            })?;
        }
        self.exit()?;
        Ok(())
    }
    fn not_expr(&mut self, q: bool) -> R {
        self.rule(move |p: &mut P<'a>| p.not_expr_hb(q))
    }
    fn not_expr_hb(&mut self, q: bool) -> R {
        self.enter(if q {
            RULE_qualifyNotExpression
        } else {
            RULE_notExpression
        });
        if self.is(NOT) {
            self.tok();
            self.not_expr(q)?;
        } else if self.is_in(OPERAND) {
            self.comparison(q)?;
        } else {
            return self.no_viable_here(EXPR);
        }
        self.exit()?;
        Ok(())
    }
    fn comparison(&mut self, q: bool) -> R {
        self.rule(move |p: &mut P<'a>| p.comparison_hb(q))
    }
    fn comparison_hb(&mut self, q: bool) -> R {
        self.enter(if q {
            RULE_qualifyComparisonExpression
        } else {
            RULE_comparisonExpression
        });
        self.additive(q)?;
        self.note(COMPARE_OPS.union(TS::of(&[NOT, BETWEEN, IS, IN])));
        let a = self.la(1);
        if COMPARE_OPS.has(a) || (a == NOT && self.la(2) == LIKE) {
            // The loop back predicts on NOT alone: nothing after the loop starts with it.
            while COMPARE_OPS.has(self.la(1)) || self.la(1) == NOT {
                self.resuming(|p| {
                    p.framed(|p| {
                        p.enter(RULE_comparisonOperator);
                        if p.is(NOT) {
                            p.tok();
                            p.expect(LIKE)?;
                        } else {
                            p.tok();
                        }
                        p.exit()?;
                        Ok(())
                    })?;
                    p.additive(q)
                })?;
            }
        } else if a == BETWEEN {
            self.tok();
            self.additive(q)?;
            self.expect(AND)?;
            self.additive(q)?;
        } else if a == IS {
            self.tok();
            self.opt(NOT);
            self.expect_in(TS::of(&[NULL, NONE]))?;
        } else if a == IN || (a == NOT && self.la(2) == IN) {
            self.opt(NOT);
            self.expect(IN)?;
            if self.is(LPAREN) {
                self.tok();
                if self.is(RPAREN) {
                    self.tok();
                } else {
                    self.expr_q(q)?;
                    self.list_rest(
                        |p| p.list_next(EXPR, RPAREN),
                        |p| p.expr_q(q),
                        |p| p.comma_end(RPAREN),
                    )?;
                }
            } else if self.is_in(IDENT) {
                self.identifier()?;
            } else {
                return self.no_viable_here(IDENT.union(TS::of(&[LPAREN])));
            }
        } else if a == NOT {
            // `NOT LIKE` and `NOT IN` read the NOT and die on the next token; nothing
            // else follows an operand with NOT.
            let start = self.pos;
            return self.no_viable(start, start + 1, TS::of(&[LIKE, IN]));
        }
        self.exit()?;
        Ok(())
    }
    fn expr_q(&mut self, q: bool) -> R {
        self.rule(move |p: &mut P<'a>| p.expr_q_hb(q))
    }
    fn expr_q_hb(&mut self, q: bool) -> R {
        if q {
            self.qexpression()
        } else {
            self.expression()
        }
    }
    fn additive(&mut self, q: bool) -> R {
        self.rule(move |p: &mut P<'a>| p.additive_hb(q))
    }
    fn additive_hb(&mut self, q: bool) -> R {
        self.enter(if q {
            RULE_qualifyAdditiveExpression
        } else {
            RULE_additiveExpression
        });
        self.multiplicative(q)?;
        while self.is_in(TS::of(&[PLUS, MINUS])) {
            self.resuming(|p| {
                p.tok();
                p.multiplicative(q)
            })?;
        }
        self.exit()?;
        Ok(())
    }
    fn multiplicative(&mut self, q: bool) -> R {
        self.rule(move |p: &mut P<'a>| p.multiplicative_hb(q))
    }
    fn multiplicative_hb(&mut self, q: bool) -> R {
        self.enter(if q {
            RULE_qualifyMultiplicativeExpression
        } else {
            RULE_multiplicativeExpression
        });
        self.unary(q)?;
        while self.is_in(TS::of(&[STAR, SLASH, PERCENT])) {
            self.resuming(|p| {
                p.tok();
                p.unary(q)
            })?;
        }
        self.exit()?;
        Ok(())
    }
    fn unary(&mut self, q: bool) -> R {
        self.rule(move |p: &mut P<'a>| p.unary_hb(q))
    }
    fn unary_hb(&mut self, q: bool) -> R {
        self.enter(if q {
            RULE_qualifyUnaryExpression
        } else {
            RULE_unaryExpression
        });
        if self.is_in(TS::of(&[PLUS, MINUS])) {
            self.tok();
            self.unary(q)?;
        } else if self.is_in(PRIMARY) {
            self.primary(q)?;
        } else {
            return self.no_viable_here(OPERAND);
        }
        self.exit()?;
        Ok(())
    }
    fn primary(&mut self, q: bool) -> R {
        self.rule(move |p: &mut P<'a>| p.primary_hb(q))
    }
    fn primary_hb(&mut self, q: bool) -> R {
        self.enter(if q {
            RULE_qualifyPrimaryExpression
        } else {
            RULE_primaryExpression
        });
        let (a, b, c) = (self.la(1), self.la(2), self.la(3));
        // ANTLR reads both `CAST LPAREN ...` and the call `cast(...)` to where they die.
        let (cast, call) = if a == CAST && b == LPAREN {
            self.cast_call_reach(q)
        } else {
            (0, usize::MAX)
        };
        // Likewise `any(...)` and the call `any(...)`: the one read further is predicted.
        let (any, call) = if a == ANY && b == LPAREN {
            self.any_call_reach()
        } else {
            (0, call)
        };
        if LITERALS.has(a) {
            self.enter(RULE_literal);
            self.tok();
            self.exit()?;
        } else if a == LPAREN {
            self.tok();
            self.expr_q(q)?;
            self.expect(RPAREN)?;
        } else if a == ANY && b == LPAREN && (any > call || any == usize::MAX) {
            self.any_expression()?;
        } else if a == ANY && b == LPAREN && any == call {
            // ANTLR's prediction reads both alternatives on and both die on one token.
            let start = self.pos;
            return self.no_viable(start, any, PRIMARY);
        } else if a == CAST && b == LPAREN && cast == call {
            let start = self.pos;
            return self.no_viable(start, cast, PRIMARY);
        } else if a == CAST && b == LPAREN && cast > call {
            self.tok();
            self.tok();
            self.expr_q(q)?;
            self.expect(AS)?;
            self.type_expression()?;
            self.expect(RPAREN)?;
        } else if a == EXISTS
            && IDENT.has(b)
            && !match b {
                ASC | DESC => {
                    self.order_item_start == self.pos
                        && matches!(c, NEWLINE | COMMA | RPAREN | ROWS | RANGE | GROUPS | NULLS)
                }
                NULLS => matches!(c, FIRST | LAST) && self.in_order_key(),
                _ => false,
            }
        {
            self.tok();
            self.identifier()?;
        } else if a == SCALAR && IDENT.has(b) && (c == DOT || b == IDENTIFIER) {
            // No IDENTIFIER follows a primary anywhere, so `scalar name` is this alternative.
            self.tok();
            self.identifier()?;
            self.expect(DOT)?;
            self.field_name()?;
        } else if q && NAME.has(a) && !self.fast {
            if a == SCALAR && IDENT.has(b) {
                self.path_dies_at(self.pos + 2);
            }
            self.choose(2, |p, k| {
                if k == 0 {
                    p.enter(RULE_qualifyWindowExpression);
                    p.dotted_name()?;
                    p.call_suffix()?;
                    p.window_modifiers()?;
                    p.qualify_inline_window_spec()?;
                    p.exit()?;
                } else {
                    p.dotted_name()?;
                    if p.is(LPAREN) {
                        p.qualify_call_suffix()?;
                    }
                    // ANTLR's prediction reads on into what follows the primary.
                    if p.predicting > 0 && WINDOW_TAIL.has(p.la(1)) {
                        return p.mismatch();
                    }
                }
                Ok(())
            })?;
        } else if q && NAME.has(a) && self.window_call_at(self.pos) {
            self.enter(RULE_qualifyWindowExpression);
            self.dotted_name()?;
            self.call_suffix()?;
            self.window_modifiers()?;
            self.qualify_inline_window_spec()?;
            self.exit()?;
        } else if NAME.has(a) {
            if a == SCALAR && IDENT.has(b) {
                // `SCALAR identifier DOT fieldName` reads on to the missing DOT.
                self.path_dies_at(self.pos + 2);
            }
            self.dotted_name()?;
            if self.is(LPAREN) {
                if q {
                    self.qualify_call_suffix()?;
                } else {
                    self.call_arguments()?;
                    if self.window_part_at(self.pos).is_some() && self.takes_window() {
                        self.expression_window()?;
                    }
                }
            }
        } else {
            return self.no_viable_here(PRIMARY);
        }
        self.exit()?;
        Ok(())
    }
    /// How far `any(...)` and the call `any(...)` read (`usize::MAX`: it parses).
    fn any_call_reach(&mut self) -> (usize, usize) {
        self.decide(Some(0), P::any_call_reading)
    }
    fn any_call_reading(&mut self) -> (usize, usize) {
        let m = self.mark();
        self.spec += 1;
        let any = match self.any_expression() {
            Ok(()) => usize::MAX,
            Err(()) => self.spec_fail,
        };
        self.reset(&m);
        let call = match self.dotted_name() {
            Ok(()) => self.call_arguments(),
            failed => failed,
        };
        let call = if call.is_ok() {
            usize::MAX
        } else {
            self.spec_fail
        };
        self.spec -= 1;
        self.reset(&m);
        (any, call)
    }
    /// How far the cast and the call `cast(...)` read (`usize::MAX`: the cast parses,
    /// and the call is not tried).
    fn cast_call_reach(&mut self, q: bool) -> (usize, usize) {
        self.decide(Some(u32::from(q)), |p| p.cast_call_reading(q))
    }
    fn cast_call_reading(&mut self, q: bool) -> (usize, usize) {
        let m = self.mark();
        self.spec += 1;
        let cast = match (|| -> R {
            self.tok();
            self.tok();
            self.expr_q(q)?;
            self.expect(AS)?;
            self.type_expression()?;
            self.expect(RPAREN)
        })() {
            Ok(()) => usize::MAX,
            Err(()) => self.spec_fail,
        };
        self.reset(&m);
        let call = if cast == usize::MAX {
            0
        } else {
            let call = match self.dotted_name() {
                Ok(()) => self.call_arguments(),
                failed => failed,
            };
            self.reset(&m);
            if call.is_ok() {
                usize::MAX
            } else {
                self.spec_fail
            }
        };
        self.spec -= 1;
        (cast, call)
    }
    fn any_expression(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.any_expression_hb())
    }
    fn any_expression_hb(&mut self) -> R {
        self.enter(RULE_anyExpression);
        self.expect(ANY)?;
        self.expect(LPAREN)?;
        self.expression()?;
        self.expect(FOR)?;
        self.field_name()?;
        self.expect(IN)?;
        self.identifier()?;
        self.expect(RPAREN)?;
        self.exit()?;
        Ok(())
    }
    fn call_arguments(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.call_arguments_hb())
    }
    fn call_arguments_hb(&mut self) -> R {
        self.enter(RULE_callArguments);
        self.tok();
        if !self.is(RPAREN) {
            self.expression()?;
            if self.is(FOR) {
                self.enter(RULE_generatorTail);
                self.tok();
                self.field_name()?;
                self.expect(IN)?;
                self.dotted_name()?;
                if self.is(IF) {
                    self.tok();
                    self.or_expr(false)?;
                }
                self.exit()?;
            } else if self.is(COMMA) {
                if self.la(2) == RPAREN {
                    self.tok();
                } else {
                    self.list_rest(
                        |p| p.list_next(EXPR, RPAREN),
                        |p| p.call_argument_tail(),
                        |p| p.comma_end(RPAREN),
                    )?;
                    self.exit()?;
                    return Ok(());
                }
            }
        }
        self.expect(RPAREN)?;
        self.exit()?;
        Ok(())
    }
    fn call_argument_tail(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.call_argument_tail_hb())
    }
    fn call_argument_tail_hb(&mut self) -> R {
        if self.is(BY) {
            // `by` is also a name: `by - 1` stays an expression, as ANTLR's first alternative.
            return self
                .choose(2, |p, k| {
                    if k == 1 {
                        p.tok();
                    }
                    p.expression()?;
                    if (p.fast || p.predicting > 0) && !p.is_in(TS::of(&[COMMA, RPAREN])) {
                        return p.mismatch();
                    }
                    Ok(())
                })
                .map(|_| ());
        }
        if self.la(1) != ORDER || self.fast {
            return if self.la(1) == ORDER && self.la(2) == BY {
                self.argument_order_by()
            } else {
                self.expression()
            };
        }
        // `order` is also a name: ANTLR predicts on into what follows the argument.
        self.choose(2, |p, k| {
            if k == 0 {
                p.argument_order_by()?;
            } else {
                p.expression()?;
            }
            if p.predicting > 0 && !p.is_in(TS::of(&[COMMA, RPAREN])) {
                return p.mismatch();
            }
            Ok(())
        })
        .map(|_| ())
    }
    fn argument_order_by(&mut self) -> R {
        self.expect(ORDER)?;
        self.expect(BY)?;
        self.order_item()?;
        // shortcut: `by` before a name that can also go on after a name (`by if`, `by desc`)
        // reads as an order item; predict as ANTLR does if a mutant needs it.
        let key = NAME.minus(TS::of(&[ASC, DESC, NULLS, IF, IN, IS]));
        while self.is(COMMA) && self.la(2) != RPAREN && !(self.la(2) == BY && key.has(self.la(3))) {
            self.tok();
            self.order_item()?;
        }
        Ok(())
    }
    fn call_suffix(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.call_suffix_hb())
    }
    fn call_suffix_hb(&mut self) -> R {
        self.enter(RULE_callSuffix);
        self.expect(LPAREN)?;
        if self.is(RPAREN) {
            self.tok();
        } else {
            self.expression()?;
            self.list_rest(
                |p| p.list_next(EXPR, RPAREN),
                |p| p.call_argument_tail(),
                |p| p.comma_end(RPAREN),
            )?;
        }
        self.exit()?;
        Ok(())
    }
    fn qualify_call_suffix(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.qualify_call_suffix_hb())
    }
    fn qualify_call_suffix_hb(&mut self) -> R {
        self.enter(RULE_qualifyCallSuffix);
        self.tok();
        if self.is(RPAREN) {
            self.tok();
        } else {
            self.qexpression()?;
            self.list_rest(
                |p| p.list_next(EXPR, RPAREN),
                |p| p.qexpression(),
                |p| p.comma_end(RPAREN),
            )?;
        }
        self.exit()?;
        Ok(())
    }
    fn dotted_name(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.dotted_name_hb())
    }
    fn dotted_name_hb(&mut self) -> R {
        self.enter(RULE_dottedName);
        self.name_part()?;
        while self.is(DOT) {
            self.tok();
            self.name_part()?;
        }
        self.exit()?;
        Ok(())
    }
    fn name_part(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.name_part_hb())
    }
    fn name_part_hb(&mut self) -> R {
        self.enter(RULE_namePart);
        if self.is_in(IDENT) {
            self.identifier()?;
        } else if self.is_in(SOFT) {
            self.enter(RULE_softKeyword);
            self.tok();
            self.exit()?;
        } else {
            return self.no_viable_here(NAME);
        }
        self.exit()?;
        Ok(())
    }
    fn field_name(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.field_name_hb())
    }
    fn field_name_hb(&mut self) -> R {
        self.enter(RULE_fieldName);
        self.name_part()?;
        self.exit()?;
        Ok(())
    }
    fn identifier(&mut self) -> R {
        self.rule(move |p: &mut P<'a>| p.identifier_hb())
    }
    fn identifier_hb(&mut self) -> R {
        self.enter(RULE_identifier);
        self.expect_in(IDENT)?;
        self.exit()?;
        Ok(())
    }
}

#[inline]
fn is_layout_ty(t: u16) -> bool {
    LAYOUT.has(t)
}

/// Parse the parser token list into a CST from token `from` (a declaration start);
/// on failure return the first error, from the faithful slow pass.
pub fn parse(t: &[Tok], from: usize, fast: bool) -> (Vec<Node>, Option<Fail>, bool) {
    let mut p = P::new(t);
    p.fast = fast;
    p.pos = from;
    let ok = p.script().is_ok() && p.deep.is_none();
    let fail = match p.deep {
        Some(at) => Some(p.too_deep(at)),
        None if ok => None,
        None => p.fail.take(),
    };
    (p.nodes, fail, ok)
}

/// H1: the recovering pass over a failing source.  Returns the recovered CST, every
/// reported error in report order, and the probe counters.  A pass that took a
/// single-token insertion which the next action disproved starts again, keeping the
/// insertion decisions it learnt (the parse is deterministic up to that point).
pub fn parse_h1(t: &[Tok]) -> (Vec<Node>, Vec<Fail>, [u32; 6]) {
    let mut ins: Vec<(usize, u16, bool)> = Vec::new();
    let mut del: Vec<(usize, u16, usize, TS)> = Vec::new();
    let mut restarts = 0u32;
    // Rule methods parsed again and passes restarted: each follows a decision learnt anew.
    let mut budget =
        u32::try_from(t.len()).map_or(u32::MAX, |n| n.saturating_mul(8).saturating_add(10_000));
    let (mut resumes, mut steps) = (0u32, 0u32);
    loop {
        let mut p = P::new(t);
        p.fast = false;
        p.rec = true;
        p.learnt(std::mem::take(&mut ins), std::mem::take(&mut del));
        p.budget = budget;
        let _ = p.script();
        resumes += p.stats[ST_RESUMES];
        steps = steps.saturating_add(p.stats[ST_STEPS]);
        (p.stats[ST_RESUMES], p.stats[ST_STEPS]) = (resumes, steps);
        budget = p.budget;
        if let Some(at) = p.deep {
            let f = p.too_deep(at);
            return (p.nodes, vec![f], p.stats);
        }
        if let Some((pos, rule)) = p.pending_ins.take() {
            // Nothing matched the token after the inserted one: not viable.
            p.ins.push((pos, rule, false));
            p.abort = true;
        }
        if p.abort && budget > 0 {
            ins = std::mem::take(&mut p.ins);
            del = std::mem::take(&mut p.del);
            restarts += 1;
            budget -= 1;
            continue;
        }
        p.stats[ST_RESTARTS] = restarts;
        return (p.nodes, p.errors, p.stats);
    }
}

#[cfg(test)]
#[test]
fn speculative_rules_restore_the_virtual_root() {
    let mut parser = P::new(&[]);
    let start = parser.mark();
    assert!(parser.exit().is_err());
    assert!(parser.nodes[0].kids.is_empty());
    parser.enter(RULE_script);
    parser.enter(RULE_expression);
    parser.reset(&start);
    parser.enter(RULE_script);
    assert!(parser.exit().is_ok());
    assert!(matches!(parser.nodes[0].kids.as_slice(), [Ch::N(1)]));
    parser.fast = false;
    assert!(parser.choose(0, |_, _| Ok(())).is_err());
}
