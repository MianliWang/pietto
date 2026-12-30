#![allow(clippy::wrong_self_convention, clippy::type_complexity)] // AstBuilder's method names
#![cfg_attr(
    not(test),
    deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)
)]
//! Mirror of `pietto.ast_builder` (`src/pietto/ast_builder.py`, Pietto 191f0eed):
//! `AstBuilder` over the CST. It writes the dataclass tree as a generic [`J`]
//! with enum values and typed numbers ready for `json::ast_value`.

use crate::cst::{Ch, Cst, NO_PARENT};
use crate::frames_bases::{BASES, DEEPEST_BASE};
use crate::json::J;
use crate::tokens::*;
use pyvalue::PyInt;
use pyvalue::decimal::PyDecimal;

mod recursive;

pub struct BuildError {
    pub message: String,
    pub line: u32,
    pub column: u32,
}
type BR<T> = Result<T, BuildError>;

/// CPython's recursion limit (blueprint 3.5): a visit whose oracle frames
/// reach past it stops the build, as the oracle runs out of frames.
pub const MAX_VISIT_FRAMES: usize = 1000;

/// Calibration trace (tests/depth.rs `visit_frames`, stage2/prep/syntaxdepth/vcompare.py):
/// (start token, rule, frames plus the peak above) per visit, while `TRACING` is set.
#[doc(hidden)]
pub static TRACING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[doc(hidden)]
pub static TRACE: std::sync::Mutex<Vec<(u32, u16, usize)>> = std::sync::Mutex::new(Vec::new());

/// The most Python frames from the oracle's visit of a context of `rule`
/// (after its stepping) to a nested visit, over the corpus
/// (tools/syntax/depth_frames.py; stage2/prep/syntaxdepth/vcompare.py on
/// 0.2.3); a rule the corpus never nested a visit under counts the largest.
/// Primaries and comparisons count their least path here and add the rest
/// where their longer paths branch (`deeper`).
/// shortcut: a per-rule maximum elsewhere, so the build over-refuses where a rule's path to a nested visit is shorter (R-CPY); add `deeper` where such a band shows.
fn frames_to_nested_visit(rule: u16) -> usize {
    match rule {
        RULE_anyExpression
        | RULE_checkDefinition
        | RULE_constantDefinition
        | RULE_definition
        | RULE_ensureClause
        | RULE_fieldEnsureClause
        | RULE_frameBound
        | RULE_functionDefinition
        | RULE_indexDefinition
        | RULE_joinClause
        | RULE_limitClause
        | RULE_moduleStatement
        | RULE_parameter
        | RULE_primaryExpression
        | RULE_qualifyPrimaryExpression
        | RULE_qualifyUnaryExpression
        | RULE_queryLetDeclaration
        | RULE_script
        | RULE_selectItem
        | RULE_selectWindowItem
        | RULE_shapeItem
        | RULE_sourceDefinition
        | RULE_typeArgument
        | RULE_unaryExpression => 3,
        RULE_additiveExpression
        | RULE_andExpression
        | RULE_comparisonExpression
        | RULE_conditionalExpression
        | RULE_exportStatement
        | RULE_fieldDefinition
        | RULE_fromClause
        | RULE_groupByClause
        | RULE_importStatement
        | RULE_multiplicativeExpression
        | RULE_notExpression
        | RULE_orExpression
        | RULE_orderByClause
        | RULE_orderItem
        | RULE_qualifyAdditiveExpression
        | RULE_qualifyAndExpression
        | RULE_qualifyClause
        | RULE_qualifyComparisonExpression
        | RULE_qualifyConditionalExpression
        | RULE_qualifyNotExpression
        | RULE_qualifyOrExpression
        | RULE_relationshipTemplate
        | RULE_setOperationBody
        | RULE_shapeDefinition
        | RULE_typeDefinition
        | RULE_valuesBody
        | RULE_valuesRow => 4,
        RULE_constraintDefinition
        | RULE_deriveDefinition
        | RULE_satisfyingClause
        | RULE_typeExpression
        | RULE_whereClause => 5,
        RULE_namedWindowDeclaration | RULE_qualifyInlineWindowSpec | RULE_windowSpec => 6,
        RULE_letRelationDefinition | RULE_qualifyWindowExpression | RULE_windowExpression => 7,
        _ => 8,
    }
}

const HEADER_LINE_THEN_BLOCK: &str = "This clause already has its content on the header line after ':'; an indented block cannot follow it.";
const WHERE_LINE_THEN_BLOCK: &str = "A `where` condition ends with its line; write one condition per line in a `where:` block, or continue a condition inside parentheses.";
const TRAILING_COMMA: &str =
    "A trailing comma does not continue a list on the next line; remove the comma.";
const WINDOW_ITEM_LINE: &str = "A window item must be on its own line in a `select:` block.";
const NESTED_WINDOW: &str = "A window call cannot stand in another window call: name the inner one in a query, and use that name in a query that reads the first with `from`.";
const GENERATOR_WINDOW: &str = "A generator has no window: name the call in a query, and use that name in a query that reads the first with `from`.";
const COMPOUND_SAME_LINE: &str = "A compound clause cannot follow ':' on the same line; put the window clauses in an indented block.";
const REPEATED_BY: &str = "Write `by` once, before the first key: `by a, b`.";
const CHECK_DISTINCT: &str = "A check reads every row of its body; remove `distinct`, or group by the fields whose values must not repeat.";
const PREDICATE_LINE_OPERATOR: &str = "A condition line cannot start with `and` or `or`; the lines of a condition block are joined with `and`, and parentheses continue one condition across lines.";

fn obj(ty: &'static str, mut fields: Vec<(&'static str, J)>) -> J {
    fields.insert(0, ("$type", J::s(ty)));
    J::Obj(fields)
}
fn opt(v: Option<J>) -> J {
    v.unwrap_or(J::Null)
}
fn get<'j>(j: &'j J, key: &str) -> Option<&'j J> {
    match j {
        J::Obj(f) => f.iter().find(|(k, _)| *k == key).map(|(_, v)| v),
        _ => None,
    }
}
fn type_of(j: &J) -> &str {
    match get(j, "$type") {
        Some(J::Str(s)) => s,
        _ => "",
    }
}
/// The precision and scale of the type `Decimal(precision, scale)`, as a header parameter
/// declares it (`query_parameters::declared_decimal`); null for another type.
fn declared_decimal(declared: &J) -> J {
    let number = |argument: &J| match (get(argument, "name"), get(argument, "value")) {
        (Some(J::Null), Some(value)) if type_of(value) == "LiteralExpr" => {
            match get(value, "value") {
                Some(J::Int(number)) => number.decimal_unlimited().parse::<i64>().ok(),
                _ => None,
            }
        }
        _ => None,
    };
    if let (Some(J::Str(name)), Some(J::Arr(arguments))) =
        (get(declared, "name"), get(declared, "arguments"))
        && name == "Decimal"
        && let [precision, scale] = &arguments[..]
        && let (Some(precision), Some(scale)) = (number(precision), number(scale))
        && (1..=65).contains(&precision)
        && (0..=precision).contains(&scale)
    {
        return J::Arr(vec![J::int(precision), J::int(scale)]);
    }
    J::Null
}
#[derive(Clone)]
struct Param {
    ordinal: usize,
    type_name: String,
    nullability: J,
    decimal: J,
}

pub struct B<'c, 'a> {
    c: &'c Cst<'a>,
    path: Option<pyvalue::PyStr>,
    header: Vec<(String, Param)>,
    captures: Vec<(String, usize)>,
    occurrence: u64,
    copies: u64,
    /// A shared shape name becomes one owned string per role. Bound the extra copies
    /// across the file before allocating them, independently of explicit annotations.
    shared_shape_bytes_left: usize,
    /// The expressions that chains inside the copy of another chain may still write again, in
    /// every file of a project together. Each level doubles them, so 20 levels hold a million.
    /// The one copy that a chain in no other makes is as long as its text, and is not counted.
    chain_expressions_left: &'c mut usize,
    /// Whether the visit is in a copy that a chain makes inside another chain's copy.
    nested_copy: bool,
    // Recursive sugar may expand well beyond the number of authored tokens.
    recursive_budget: recursive::Budget,
    /// The private 0.1.4 reader: a bare type is IMPLICIT and a `def` type states it.
    legacy: bool,
    /// Whether the visit is inside a window call, whose arguments and keys hold no other one.
    in_window: bool,
    /// The oracle's Python depth at the visit being built (0: no visit yet).
    frames: usize,
    /// The start token of the visit that passed [`MAX_VISIT_DEPTH`]
    /// (py: `deepest` when the build raised `RecursionError`); the build failed.
    pub deep: Option<u32>,
}

impl<'c, 'a> B<'c, 'a> {
    pub fn new(
        c: &'c Cst<'a>,
        path: Option<&pyvalue::PyStr>,
        legacy: bool,
        chain_expressions_left: &'c mut usize,
    ) -> Self {
        B {
            c,
            legacy,
            in_window: false,
            frames: 0,
            deep: None,
            path: path.cloned(),
            header: Vec::new(),
            captures: Vec::new(),
            occurrence: 0,
            copies: 0,
            shared_shape_bytes_left: crate::parser_api::_MAX_SOURCE_UTF8_BYTES,
            chain_expressions_left,
            nested_copy: false,
            recursive_budget: recursive::Budget::default(),
        }
    }

    // ---- spans -----------------------------------------------------------
    fn end_position(&self, k: u32) -> (u32, u32) {
        let t = self.c.tk(k);
        let text = self.c.tk_text(k);
        if let Some((before, tail)) = text.rsplit_once('\n') {
            let breaks = before.matches('\n').count() as u32 + 1;
            (t.line + breaks, tail.chars().count() as u32 + 1)
        } else {
            (t.line, t.col + text.chars().count() as u32 + 1)
        }
    }
    fn span_j(&self, line: u32, column: u32, end: (u32, u32), occurrence: u64) -> J {
        obj(
            "Span",
            vec![
                ("path", J::opt_path(self.path.clone())),
                ("line", J::int(line)),
                ("column", J::int(column)),
                ("end_line", J::int(end.0)),
                ("end_column", J::int(end.1)),
                ("occurrence", J::int(occurrence)),
            ],
        )
    }
    fn span(&self, n: u32) -> J {
        let st = self.c.tk(self.c.n(n).start);
        let end = match self.c.last_sig(n) {
            None => (st.line, st.col + 1),
            Some(k) => self.end_position(k),
        };
        self.span_j(st.line, st.col + 1, end, self.occurrence)
    }
    fn span_between(&self, a: u32, b: u32) -> BR<J> {
        self.span_from_token(self.c.n(a).start, b)
    }
    fn span_from_token(&self, k: u32, b: u32) -> BR<J> {
        let st = self.c.tk(k);
        let last = self.c.last_sig(b).ok_or_else(|| self.incomplete(b))?;
        Ok(self.span_j(
            st.line,
            st.col + 1,
            self.end_position(last),
            self.occurrence,
        ))
    }
    fn err(&self, message: &str, k: u32) -> BuildError {
        let t = self.c.tk(k);
        BuildError {
            message: message.to_string(),
            line: t.line,
            column: t.col + 1,
        }
    }

    // ---- small accessors ----------------------------------------------------
    // A successful parse supplies these children. Refuse an incomplete
    // tree at its owning rule, before a partial AST reaches the reader.
    fn incomplete(&self, n: u32) -> BuildError {
        self.err("Incomplete syntax tree.", self.c.n(n).start)
    }
    fn required(&self, n: u32, rule: u16) -> BR<u32> {
        self.r(n, rule).ok_or_else(|| self.incomplete(n))
    }
    fn token(&self, n: u32, ty: u16) -> BR<u32> {
        self.t(n, ty).ok_or_else(|| self.incomplete(n))
    }
    fn field<'j>(&self, n: u32, object: &'j J, key: &str) -> BR<&'j J> {
        get(object, key).ok_or_else(|| self.incomplete(n))
    }
    fn field_text(&self, n: u32, object: &J, key: &str) -> BR<String> {
        match get(object, key) {
            Some(J::Str(s)) => Ok(s.clone()),
            _ => Err(self.incomplete(n)),
        }
    }
    fn span_start(&self, n: u32, span: &J) -> BR<(u32, u32)> {
        let coordinate = |key| match get(span, key) {
            Some(J::Int(s)) => s
                .decimal_unlimited()
                .parse()
                .map_err(|_| self.incomplete(n)),
            _ => Err(self.incomplete(n)),
        };
        Ok((coordinate("line")?, coordinate("column")?))
    }
    fn r(&self, n: u32, rule: u16) -> Option<u32> {
        self.c.rule(n, rule)
    }
    fn rs(&self, n: u32, rule: u16) -> Vec<u32> {
        self.c.rules(n, rule)
    }
    fn t(&self, n: u32, ty: u16) -> Option<u32> {
        self.c.tok(n, ty)
    }
    fn text(&self, n: u32) -> String {
        self.c.text(n)
    }
    fn names(&self, n: u32, paired: bool) -> BR<(u32, Option<u32>)> {
        match (self.rs(n, RULE_identifier).as_slice(), paired) {
            ([name], false) => Ok((*name, None)),
            ([name, second], true) => Ok((*name, Some(*second))),
            _ => Err(self.incomplete(n)),
        }
    }
    fn trailing_comma(&self, n: u32) -> Option<u32> {
        let [.., Ch::T(comma), Ch::T(newline)] = self.c.n(n).kids.as_slice() else {
            return None;
        };
        (self.c.tk(*comma).ty == COMMA && self.c.tk(*newline).ty == NEWLINE).then_some(*comma)
    }
    fn kid_node(&self, n: u32, i: usize) -> BR<u32> {
        match self.c.n(n).kids.get(i) {
            Some(Ch::N(k)) => Ok(*k),
            _ => Err(self.incomplete(n)),
        }
    }

    // ---- script --------------------------------------------------------------
    pub fn script(&mut self, n: u32) -> BR<J> {
        let mut defs = Vec::new();
        let mut rels = Vec::new();
        let mut tmpls = Vec::new();
        let mut mods = Vec::new();
        let mut consts = Vec::new();
        let mut models = Vec::new();
        for ch in self.c.n(n).kids.clone() {
            if let Ch::N(k) = ch {
                match self.c.rule_of(k) {
                    RULE_definition => defs.push(self.definition(k)?),
                    RULE_relationshipDefinition => rels.push(self.relationship_definition(k)?),
                    RULE_relationshipTemplate => tmpls.push(self.relationship_template(k)?),
                    RULE_moduleStatement => mods.push(self.module_statement(k)?),
                    RULE_constantDefinition => consts.push(self.constant_definition(k)?),
                    RULE_modelDefinition => models.push(self.model_definition(k)?),
                    _ => {}
                }
            }
        }
        let mut fields = vec![
            ("span", self.span(n)),
            ("definitions", J::Arr(defs)),
            ("relationships", J::Arr(rels)),
            ("module_statements", J::Arr(mods)),
            ("relationship_templates", J::Arr(tmpls)),
            ("constants", J::Arr(consts)),
        ];
        // The codec reads no key as no models.
        if !models.is_empty() {
            fields.push(("models", J::Arr(models)));
        }
        Ok(obj("Script", fields))
    }
    /// `model NAME:`: a path has `on`; the expression of any other item decides its kind.
    fn model_definition(&mut self, n: u32) -> BR<J> {
        let name = self.required(n, RULE_identifier)?;
        let body = self.required(n, RULE_modelBody)?;
        let mut items = Vec::new();
        for item in self.rs(body, RULE_modelItem) {
            let member = self.required(item, RULE_fieldName)?;
            let expression = self.required(item, RULE_expression)?;
            let mut fields = vec![
                ("span", self.span(item)),
                ("name", J::s(self.text(member))),
                ("name_span", self.span(member)),
            ];
            let kind = if self.t(item, ON).is_some() {
                let relation = self.required(item, RULE_identifier)?;
                fields.push(("relation_name", J::s(self.text(relation))));
                fields.push(("relation_span", self.span(relation)));
                fields.push(("predicate", self.visit(expression)?));
                "ModelPathDef"
            } else {
                fields.push(("expression", self.visit(expression)?));
                "ModelMemberDef"
            };
            items.push(obj(kind, fields));
        }
        Ok(obj(
            "ModelDef",
            vec![
                ("span", self.span(n)),
                ("name", J::s(self.text(name))),
                ("name_span", self.span(name)),
                ("items", J::Arr(items)),
            ],
        ))
    }
    fn constant_definition(&mut self, n: u32) -> BR<J> {
        let span = self.span(n);
        let name = self.c.tk_text(self.token(n, CONSTANT_NAME)?).to_string();
        let ty = self.type_expression(self.required(n, RULE_typeExpression)?)?;
        let value = self.visit(self.required(n, RULE_expression)?)?;
        Ok(obj(
            "ConstantDef",
            vec![
                ("span", span),
                ("name", J::s(name)),
                ("type", ty),
                ("value", value),
            ],
        ))
    }
    fn module_statement(&mut self, n: u32) -> BR<J> {
        if let Some(i) = self.r(n, RULE_importStatement) {
            return self.import_statement(i);
        }
        self.export_statement(self.required(n, RULE_exportStatement)?)
    }
    fn import_statement(&mut self, n: u32) -> BR<J> {
        let target = self.required(n, RULE_importTarget)?;
        let span = self.span(n);
        let target_text = self.decode_string(self.token(target, STRING)?)?;
        let target_span = self.span(target);
        let items = match self.r(n, RULE_importBody) {
            Some(b) => self.rs(b, RULE_importItem),
            None => self.rs(n, RULE_importItem),
        };
        let mut built = Vec::new();
        for i in items {
            built.push(self.import_item(i)?);
        }
        Ok(obj(
            "ImportStatement",
            vec![
                ("span", span),
                ("target", J::s(target_text)),
                ("target_span", target_span),
                ("items", J::Arr(built)),
            ],
        ))
    }
    fn import_item(&self, n: u32) -> BR<J> {
        let (exported, local) = self.names(n, self.t(n, AS).is_some())?;
        let kind = self.required(n, RULE_moduleDeclarationKind)?;
        Ok(obj(
            "ImportItem",
            vec![
                ("span", self.span(n)),
                ("declaration_kind", J::s(self.text(kind))),
                ("exported_name", J::s(self.text(exported))),
                ("local_name", opt(local.map(|id| J::s(self.text(id))))),
                ("declaration_kind_span", self.span(kind)),
                ("exported_name_span", self.span(exported)),
                ("local_name_span", opt(local.map(|id| self.span(id)))),
            ],
        ))
    }
    fn export_statement(&mut self, n: u32) -> BR<J> {
        let items = match self.r(n, RULE_exportBody) {
            Some(b) => self.rs(b, RULE_exportItem),
            None => self.rs(n, RULE_exportItem),
        };
        let span = self.span(n);
        let built: Vec<J> = items
            .into_iter()
            .map(|i| {
                let id = self.required(i, RULE_identifier)?;
                let kind = self.required(i, RULE_moduleDeclarationKind)?;
                Ok(obj(
                    "ExportItem",
                    vec![
                        ("span", self.span(i)),
                        ("declaration_kind", J::s(self.text(kind))),
                        ("local_name", J::s(self.text(id))),
                        ("declaration_kind_span", self.span(kind)),
                        ("local_name_span", self.span(id)),
                    ],
                ))
            })
            .collect::<BR<_>>()?;
        Ok(obj(
            "ExportStatement",
            vec![("span", span), ("items", J::Arr(built))],
        ))
    }

    fn definition(&mut self, n: u32) -> BR<J> {
        let k = self.kid_node(n, 0)?;
        match self.c.rule_of(k) {
            RULE_typeDefinition => self.type_definition(k),
            RULE_enumDefinition => self.enum_definition(k),
            RULE_constraintDefinition => {
                self.body_def(k, "ConstraintDef", Some(RULE_constraintBody))
            }
            RULE_deriveDefinition => self.body_def(k, "DeriveDef", Some(RULE_deriveBody)),
            RULE_shapeDefinition => self.shape_definition(k),
            RULE_sourceDefinition => self.source_definition(k),
            RULE_tableDefinition => {
                let id = self.required(k, RULE_identifier)?;
                self.relation_definition(k, "table", id, Vec::new())
            }
            RULE_functionDefinition => self.function_definition(k),
            RULE_checkRuleDefinition => self.check_rule_definition(k),
            _ => self.query_definition(k),
        }
    }
    /// `check NAME:`: its body before `ensure` as a `SelectBody`, whose select may be empty.
    fn check_rule_definition(&mut self, n: u32) -> BR<J> {
        let name = self.text(self.required(n, RULE_identifier)?);
        let body = self.required(n, RULE_checkBody)?;
        if let Some(k) = self
            .r(body, RULE_selectClause)
            .and_then(|s| self.t(s, DISTINCT))
        {
            return Err(self.err(CHECK_DISTINCT, k));
        }
        let select_body = self.select_body(body)?;
        let ensure = self.visit(self.required(body, RULE_expression)?)?;
        Ok(obj(
            "CheckRuleDef",
            vec![
                ("span", self.span(n)),
                ("name", J::s(name)),
                ("body", select_body),
                ("ensure", ensure),
            ],
        ))
    }
    fn type_definition(&mut self, n: u32) -> BR<J> {
        let base = self.type_expression(self.required(n, RULE_typeExpression)?)?;
        let mut ensures = Vec::new();
        if let Some(e) = self.r(n, RULE_expression) {
            let expression = self.visit(e)?;
            ensures.push(obj(
                "EnsureClause",
                vec![("span", self.span(e)), ("expression", expression)],
            ));
        }
        if let Some(b) = self.r(n, RULE_typeBody) {
            for e in self.rs(b, RULE_ensureClause) {
                let span = self.span(e);
                let expression = self.visit(self.required(e, RULE_expression)?)?;
                ensures.push(obj(
                    "EnsureClause",
                    vec![("span", span), ("expression", expression)],
                ));
            }
        }
        Ok(obj(
            "TypeDef",
            vec![
                ("span", self.span(n)),
                ("name", J::s(self.text(self.required(n, RULE_identifier)?))),
                ("base", base),
                ("ensures", J::Arr(ensures)),
            ],
        ))
    }
    fn nullability(&self, m: Option<u32>) -> J {
        match m {
            Some(m) if self.t(m, NULLABLE).is_some() || self.t(m, PIPE).is_some() => {
                J::s("nullable")
            }
            Some(_) => J::s("not_null"),
            None if self.legacy => J::s("implicit"),
            None => J::s("not_null"),
        }
    }
    /// py: `AstBuilder._require_nullability` (only the legacy reader builds IMPLICIT).
    fn require_nullability(&self, n: u32, type_expr: &J, role: &str) -> BR<()> {
        let implicit = matches!(
            get(type_expr, "nullability"),
            Some(J::Str(name)) if name == "implicit"
        );
        if !implicit {
            return Ok(());
        }
        let (line, column) = self.span_start(n, self.field(n, type_expr, "span")?)?;
        Err(BuildError {
            message: format!(
                "A `def` {role} must state its nullability: write nullable or not null after the type."
            ),
            line,
            column,
        })
    }
    fn type_expression(&mut self, n: u32) -> BR<J> {
        let reference = self.required(n, RULE_typeReference)?;
        let nullability = self.nullability(self.r(n, RULE_nullabilityModifier));
        let mut arguments = Vec::new();
        if let Some(a) = self.r(reference, RULE_typeArguments) {
            for item in self.rs(a, RULE_typeArgument) {
                let span = self.span(item);
                let name = if self.t(item, ASSIGN).is_some() {
                    J::s(self.text(self.required(item, RULE_typeArgumentName)?))
                } else {
                    J::Null
                };
                let value = self.visit(self.required(item, RULE_expression)?)?;
                arguments.push(obj(
                    "TypeArgument",
                    vec![("span", span), ("name", name), ("value", value)],
                ));
            }
        }
        Ok(obj(
            "TypeExpr",
            vec![
                ("span", self.span(n)),
                (
                    "name",
                    J::s(self.text(self.required(reference, RULE_identifier)?)),
                ),
                ("arguments", J::Arr(arguments)),
                ("nullability", nullability),
            ],
        ))
    }
    /// ast_builder._clause_lines: the header line or the block lines, with the
    /// trailing-comma and header-then-block refusals raised after each line.
    fn clause_lines(
        &mut self,
        n: u32,
        line_rule: u16,
        body_rule: u16,
        mut each: impl FnMut(&mut Self, u32) -> BR<()>,
    ) -> BR<()> {
        let header = self.r(n, line_rule);
        let body = self.r(n, body_rule);
        let lines = match header {
            Some(h) => vec![h],
            None => self.rs(body.ok_or_else(|| self.incomplete(n))?, line_rule),
        };
        for line in lines {
            each(self, line)?;
            if let Some(comma) = self.trailing_comma(line) {
                return Err(self.err(TRAILING_COMMA, comma));
            }
        }
        if header.is_some() && body.is_some() {
            let message = if self.t(n, COLON).is_some() {
                HEADER_LINE_THEN_BLOCK
            } else {
                "For an indented list, end the header with ':' and put every item in the block."
            };
            return Err(self.err(message, self.token(n, INDENT)?));
        }
        Ok(())
    }
    fn enum_definition(&mut self, n: u32) -> BR<J> {
        let span = self.span(n);
        let name = self.text(self.required(n, RULE_identifier)?);
        let mut members = Vec::new();
        self.clause_lines(n, RULE_enumLine, RULE_enumBody, |b, line| {
            for id in b.rs(line, RULE_identifier) {
                members.push(J::s(b.text(id)));
            }
            Ok(())
        })?;
        Ok(obj(
            "EnumDef",
            vec![
                ("span", span),
                ("name", J::s(name)),
                ("members", J::Arr(members)),
            ],
        ))
    }
    fn parameter(&mut self, p: u32, ty: &'static str) -> BR<J> {
        let span = self.span(p);
        let name = self.text(self.required(p, RULE_fieldName)?);
        let t = self.type_expression(self.required(p, RULE_typeExpression)?)?;
        Ok(obj(
            ty,
            vec![("span", span), ("name", J::s(name)), ("type", t)],
        ))
    }
    fn body_def(&mut self, n: u32, ty: &'static str, body_rule: Option<u16>) -> BR<J> {
        let span = self.span(n);
        let name = self.text(self.required(n, RULE_identifier)?);
        // A `def` checks each type as it is built, so errors come in source order.
        let def = ty == "FunctionDef";
        let mut parameters = Vec::new();
        if let Some(l) = self.r(n, RULE_parameterList) {
            for p in self.rs(l, RULE_parameter) {
                let parameter = self.parameter(p, "Parameter")?;
                if def {
                    self.require_nullability(p, self.field(p, &parameter, "type")?, "parameter")?;
                }
                parameters.push(parameter);
            }
        }
        let return_type = self.type_expression(self.required(n, RULE_typeExpression)?)?;
        if def {
            self.require_nullability(n, &return_type, "return type")?;
        }
        let owner = body_rule.and_then(|r| self.r(n, r)).unwrap_or(n);
        let body = self.visit(self.required(owner, RULE_expression)?)?;
        Ok(obj(
            ty,
            vec![
                ("span", span),
                ("name", J::s(name)),
                ("parameters", J::Arr(parameters)),
                ("return_type", return_type),
                ("body", body),
            ],
        ))
    }
    fn function_definition(&mut self, n: u32) -> BR<J> {
        self.body_def(n, "FunctionDef", Some(RULE_functionBody))
    }
    fn shape_definition(&mut self, n: u32) -> BR<J> {
        let span = self.span(n);
        let name = self.text(self.required(n, RULE_identifier)?);
        let body = self.required(n, RULE_shapeBody)?;
        let mut items = Vec::new();
        for item in self.rs(body, RULE_shapeItem) {
            let k = self.kid_node(item, 0)?;
            items.push(match self.c.rule_of(k) {
                RULE_fieldDefinition => self.field_definition(k)?,
                RULE_checkDefinition => self.check_definition(k)?,
                RULE_uniqueDefinition => self.unique_definition(k, "UniqueDef")?,
                _ => self.unique_definition(k, "IndexDef")?,
            });
        }
        Ok(obj(
            "ShapeDef",
            vec![
                ("span", span),
                ("name", J::s(name)),
                ("items", J::Arr(items)),
            ],
        ))
    }
    fn field_definition(&mut self, n: u32) -> BR<J> {
        let span = self.span(n);
        let name = self.text(self.required(n, RULE_fieldName)?);
        let type_expr = self.type_expression(self.required(n, RULE_typeExpression)?)?;
        let derive = match self.r(n, RULE_fieldDeriveClause) {
            Some(d) => self.visit(self.required(d, RULE_expression)?)?,
            None => J::Null,
        };
        let modifiers = self.rs(n, RULE_fieldModifier);
        let mut annotations = Vec::new();
        for m in &modifiers {
            if let Some(a) = self.r(*m, RULE_annotation) {
                annotations.push(obj(
                    "Annotation",
                    vec![
                        ("span", self.span(a)),
                        ("name", J::s(self.text(self.required(a, RULE_identifier)?))),
                    ],
                ));
            }
        }
        let mut ensures = Vec::new();
        for m in &modifiers {
            if let Some(e) = self.r(*m, RULE_fieldEnsureClause) {
                let span = self.span(e);
                let expression = self.visit(self.required(e, RULE_expression)?)?;
                ensures.push(obj(
                    "EnsureClause",
                    vec![("span", span), ("expression", expression)],
                ));
            }
        }
        Ok(obj(
            "FieldDef",
            vec![
                ("span", span),
                ("name", J::s(name)),
                ("type_expr", type_expr),
                ("derive_expression", derive),
                ("annotations", J::Arr(annotations)),
                ("ensure_clauses", J::Arr(ensures)),
            ],
        ))
    }
    fn check_definition(&mut self, n: u32) -> BR<J> {
        let span = self.span(n);
        let name = self.text(self.required(n, RULE_identifier)?);
        let expression = match self.r(n, RULE_predicateSuite) {
            Some(s) => self.predicate_suite(s)?,
            None => self.visit(self.required(n, RULE_expression)?)?,
        };
        Ok(obj(
            "CheckDef",
            vec![
                ("span", span),
                ("name", J::s(name)),
                ("expression", expression),
            ],
        ))
    }
    fn unique_definition(&mut self, n: u32, ty: &'static str) -> BR<J> {
        let span = self.span(n);
        let name = self.text(self.required(n, RULE_identifier)?);
        let fields: Vec<J> = self
            .rs(n, RULE_fieldName)
            .into_iter()
            .map(|f| J::s(self.text(f)))
            .collect();
        let mut out = vec![
            ("span", span),
            ("name", J::s(name)),
            ("field_names", J::Arr(fields)),
        ];
        if ty == "IndexDef" {
            let predicate = match self.r(n, RULE_expression) {
                Some(e) => self.visit(e)?,
                None => J::Null,
            };
            out.push(("predicate", predicate));
        }
        Ok(obj(ty, out))
    }
    fn source_definition(&mut self, n: u32) -> BR<J> {
        let (name, shape) = self.names(n, self.t(n, COLON).is_some())?;
        let span = self.span(n);
        let shape = opt(shape.map(|id| J::s(self.text(id))));
        let connector = self.visit(self.required(n, RULE_expression)?)?;
        Ok(obj(
            "SourceDef",
            vec![
                ("span", span),
                ("name", J::s(self.text(name))),
                ("shape_name", shape),
                ("connector", connector),
            ],
        ))
    }
    fn relationship_template(&mut self, n: u32) -> BR<J> {
        let span = self.span(n);
        let name = self.text(self.required(n, RULE_identifier)?);
        let mut params = Vec::new();
        for p in self.rs(n, RULE_relationshipParameter) {
            let shape = self.required(p, RULE_identifier)?;
            let shape_name = self.c.tk_text(self.c.n(shape).start);
            for role in self.rs(p, RULE_fieldName) {
                let span = if self.c.tk(self.c.n(role).end).ty == COLON {
                    self.span_between(role, shape)?
                } else {
                    let Some(left) = self.shared_shape_bytes_left.checked_sub(shape_name.len())
                    else {
                        return Err(self.err(
                            "Grouped relationship parameters exceed the shared shape name byte limit.",
                            self.c.n(role).start,
                        ));
                    };
                    self.shared_shape_bytes_left = left;
                    self.span(role)
                };
                params.push(obj(
                    "RelationshipParameter",
                    vec![
                        ("span", span),
                        ("name", J::s(self.text(role))),
                        ("shape_name", J::s(shape_name)),
                    ],
                ));
            }
        }
        let body = self.visit(self.required(n, RULE_expression)?)?;
        Ok(obj(
            "RelationshipTemplate",
            vec![
                ("span", span),
                ("name", J::s(name)),
                ("parameters", J::Arr(params)),
                ("body", body),
            ],
        ))
    }
    /// py: `visitRelationshipDefinition` (retired: only an unadmitted or legacy read builds it).
    fn relationship_definition(&mut self, n: u32) -> BR<J> {
        let Some(body) = self.r(n, RULE_relationshipBody) else {
            return self.one_line_relationship(n);
        };
        let mut endpoints = Vec::new();
        for e in self.rs(body, RULE_relationshipEndpoint) {
            let Ok([local, relation]) = <[u32; 2]>::try_from(self.rs(e, RULE_identifier)) else {
                return Err(self.incomplete(e));
            };
            endpoints.push(obj(
                "RelationshipEndpoint",
                vec![
                    ("span", self.span(e)),
                    ("local_name", J::s(self.text(local))),
                    ("relation_name", J::s(self.text(relation))),
                ],
            ));
        }
        if endpoints.len() != 2 {
            return Err(self.incomplete(body));
        }
        let base_match = match self.r(body, RULE_relationshipMatchClause) {
            None => J::Null,
            Some(m) => {
                let span = self.span(m);
                let expression = self.visit(self.required(m, RULE_expression)?)?;
                obj(
                    "RelationshipMatchClause",
                    vec![("span", span), ("expression", expression)],
                )
            }
        };
        Ok(obj(
            "RelationshipMetadata",
            vec![
                ("span", self.span(n)),
                ("name", J::s(self.text(self.required(n, RULE_identifier)?))),
                ("endpoints", J::Arr(endpoints)),
                ("base_match", base_match),
            ],
        ))
    }
    /// py: `_one_line_relationship` — `relationship r: a.x == b.y and ...` as its
    /// endpoint block, each role its relation name at its first occurrence.
    fn one_line_relationship(&mut self, n: u32) -> BR<J> {
        let expression = self.visit(self.required(n, RULE_expression)?)?;
        let shape_error = |span: &J| {
            let Ok((line, column)) = self.span_start(n, span) else {
                return self.incomplete(n);
            };
            BuildError {
                message: "A one-line relationship compares fields of two different relations with `==`, joined by `and`, as in `a.x == b.y`; use the endpoint block form for any other match.".into(),
                line,
                column,
            }
        };
        let mut first_seen: Vec<(String, J)> = Vec::new();
        let mut pending = vec![&expression];
        while let Some(item) = pending.pop() {
            let operator = match get(item, "operator") {
                Some(J::Str(s)) => s.as_str(),
                _ => "",
            };
            if type_of(item) == "BinaryExpr" && operator == "and" {
                pending.push(self.field(n, item, "right")?);
                pending.push(self.field(n, item, "left")?);
                continue;
            }
            let sides: Vec<&J> = if type_of(item) == "ComparisonExpr" && operator == "==" {
                vec![self.field(n, item, "left")?, self.field(n, item, "right")?]
            } else {
                Vec::new()
            };
            let names: Vec<(&J, String)> = sides
                .iter()
                .filter_map(|side| match get(side, "parts") {
                    Some(J::Arr(parts)) if type_of(side) == "DottedNameExpr" => {
                        match parts.as_slice() {
                            [J::Str(name), _] => Some((*side, name.clone())),
                            _ => None,
                        }
                    }
                    _ => None,
                })
                .collect();
            let item_span = self.field(n, item, "span")?;
            if !matches!(names.as_slice(), [(_, a), (_, b)] if a != b) {
                return Err(shape_error(item_span));
            }
            for (side, name) in names {
                if first_seen.iter().any(|(seen, _)| *seen == name) {
                    continue;
                }
                let (line, column) = self.span_start(n, self.field(n, side, "span")?)?;
                let end_column = column + name.chars().count() as u32;
                let span = obj(
                    "Span",
                    vec![
                        ("path", J::opt_path(self.path.clone())),
                        ("line", J::int(line)),
                        ("column", J::int(column)),
                        ("end_line", J::int(line)),
                        ("end_column", J::int(end_column)),
                        ("occurrence", J::int(0u64)),
                    ],
                );
                first_seen.push((name, span));
            }
            if first_seen.len() > 2 {
                return Err(shape_error(item_span));
            }
        }
        let expression_span = self.field(n, &expression, "span")?.clone();
        if first_seen.len() != 2 {
            return Err(shape_error(&expression_span));
        }
        let endpoints = first_seen
            .into_iter()
            .map(|(name, span)| {
                obj(
                    "RelationshipEndpoint",
                    vec![
                        ("span", span),
                        ("local_name", J::s(name.clone())),
                        ("relation_name", J::s(name)),
                    ],
                )
            })
            .collect();
        Ok(obj(
            "RelationshipMetadata",
            vec![
                ("span", self.span(n)),
                ("name", J::s(self.text(self.required(n, RULE_identifier)?))),
                ("endpoints", J::Arr(endpoints)),
                (
                    "base_match",
                    obj(
                        "RelationshipMatchClause",
                        vec![("span", expression_span), ("expression", expression)],
                    ),
                ),
            ],
        ))
    }

    // ---- relations -------------------------------------------------------
    fn query_definition(&mut self, n: u32) -> BR<J> {
        let header = self.required(n, RULE_queryHeader)?;
        let mut parameters = Vec::new();
        if let Some(list) = self.r(header, RULE_parameterList) {
            for p in self.rs(list, RULE_parameter) {
                parameters.push(self.parameter(p, "QueryParameter")?);
            }
        }
        for (ordinal, p) in parameters.iter().enumerate() {
            let name = self.field_text(header, p, "name")?;
            if self.header.iter().any(|(k, _)| *k == name) {
                continue;
            }
            let t = self.field(header, p, "type")?;
            let type_name = self.field_text(header, t, "name")?;
            let nullability = self.field(header, t, "nullability")?.clone();
            self.header.push((
                name,
                Param {
                    ordinal,
                    type_name,
                    nullability,
                    decimal: declared_decimal(t),
                },
            ));
        }
        let id = self.required(header, RULE_identifier)?;
        let r = self.relation_definition(n, "query", id, parameters);
        self.header.clear();
        r
    }
    fn relation_definition(
        &mut self,
        n: u32,
        kind: &str,
        name_ctx: u32,
        parameters: Vec<J>,
    ) -> BR<J> {
        let name = self.text(name_ctx);
        let mut lets = Vec::new();
        for l in self.rs(n, RULE_letRelationDefinition) {
            if let Some(body) = self.r(l, RULE_recursiveBody) {
                self.recursive_lets(l, body, &mut lets)?;
            } else {
                lets.push(self.let_relation_definition(l)?);
            }
        }
        let body = self.relation_body_node(n)?;
        let kind_j = J::s(kind);
        if lets.is_empty() {
            if type_of(&body) == "SetOperationBody" && parameters.is_empty() {
                return Ok(obj(
                    "SetRelationDef",
                    vec![
                        ("span", self.span(n)),
                        ("name", J::s(name)),
                        ("kind", kind_j),
                        ("body", body),
                    ],
                ));
            }
            if type_of(&body) == "SelectBody"
                && type_of(self.field(n, &body, "from_clause")?) == "FromClause"
            {
                let mut out = vec![("span", self.span(n)), ("name", J::s(name))];
                for key in [
                    "from_clause",
                    "where_clause",
                    "group_by_clause",
                    "select_items",
                    "order_by_clause",
                    "limit_clause",
                    "satisfying_clause",
                    "qualify_clause",
                    "let_clause",
                    "named_windows",
                    "join_clauses",
                    "distinct_clause",
                    "naming_declarations",
                    "join_filters",
                ] {
                    out.push((key, self.field(n, &body, key)?.clone()));
                }
                if kind == "table" {
                    return Ok(obj("TableDef", out));
                }
                out.push(("parameters", J::Arr(parameters)));
                return Ok(obj("QueryDef", out));
            }
        }
        Ok(obj(
            "BlockRelationDef",
            vec![
                ("span", self.span(n)),
                ("name", J::s(name)),
                ("kind", kind_j),
                ("parameters", J::Arr(parameters)),
                ("let_relations", J::Arr(lets)),
                ("body", body),
            ],
        ))
    }
    fn let_relation_definition(&mut self, n: u32) -> BR<J> {
        let mut captures = Vec::new();
        for c in self.rs(n, RULE_captureClause) {
            captures.push(obj(
                "CaptureClause",
                vec![
                    ("span", self.span(c)),
                    ("name", J::s(self.text(self.required(c, RULE_identifier)?))),
                ],
            ));
        }
        for (ordinal, c) in captures.iter().enumerate() {
            let name = self.field_text(n, c, "name")?;
            if !self.captures.iter().any(|(k, _)| *k == name) {
                self.captures.push((name, ordinal));
            }
        }
        let body = self.relation_body_node(n);
        self.captures.clear();
        let body = body?;
        Ok(obj(
            "LetRelationDef",
            vec![
                ("span", self.span(n)),
                ("name", J::s(self.text(self.required(n, RULE_identifier)?))),
                ("captures", J::Arr(captures)),
                ("body", body),
            ],
        ))
    }
    fn relation_body_node(&mut self, n: u32) -> BR<J> {
        if let Some(s) = self.r(n, RULE_setOperationBody) {
            return self.set_operation_body(s);
        }
        if let Some(v) = self.r(n, RULE_valuesBody) {
            return self.values_body(v);
        }
        self.select_body(self.required(n, RULE_tableBody)?)
    }
    /// The `SelectBody` of a tableBody or checkBody node.
    fn select_body(&mut self, body: u32) -> BR<J> {
        let parts = self.relation_body(body)?;
        let from = self.required(body, RULE_fromClause)?;
        let span = self.span_between(from, body)?;
        let distinct = if self.c.rule_of(body) == RULE_checkBody {
            J::Null
        } else {
            self.distinct_clause(body)?
        };
        let mut lets = Vec::new();
        let mut let_nodes = self.rs(body, RULE_queryLetDeclaration);
        for step in self.rs(body, RULE_relationStep) {
            if let Some(l) = self.r(step, RULE_queryLetDeclaration) {
                let_nodes.push(l);
            }
        }
        for l in let_nodes {
            lets.push(self.query_let(l)?);
        }
        let [
            from_clause,
            join_clauses,
            join_filters,
            let_clause,
            where_clause,
            group_by,
            select_items,
            named_windows,
            satisfying,
            qualify,
            order_by,
            limit,
        ] = parts;
        Ok(obj(
            "SelectBody",
            vec![
                ("span", span),
                ("from_clause", from_clause),
                ("where_clause", where_clause),
                ("group_by_clause", group_by),
                ("select_items", select_items),
                ("order_by_clause", order_by),
                ("limit_clause", limit),
                ("satisfying_clause", satisfying),
                ("qualify_clause", qualify),
                ("let_clause", let_clause),
                ("named_windows", named_windows),
                ("join_clauses", join_clauses),
                ("distinct_clause", distinct),
                ("naming_declarations", J::Arr(lets)),
                ("join_filters", join_filters),
            ],
        ))
    }
    fn query_let(&mut self, n: u32) -> BR<J> {
        let span = self.span(n);
        let f = self.required(n, RULE_fieldName)?;
        let name = self.text(f);
        let expression = self.visit(self.required(n, RULE_expression)?)?;
        Ok(obj(
            "QueryLetDeclaration",
            vec![
                ("span", span),
                ("name", J::s(name)),
                ("expression", expression),
                ("name_span", self.span(f)),
            ],
        ))
    }
    fn values_body(&mut self, n: u32) -> BR<J> {
        let span = self.span_from_token(self.token(n, VALUES)?, n)?;
        let list = self.required(n, RULE_parameterList)?;
        let mut columns = Vec::new();
        for p in self.rs(list, RULE_parameter) {
            columns.push(self.parameter(p, "ValuesColumn")?);
        }
        let mut rows = Vec::new();
        for row in self.rs(n, RULE_valuesRow) {
            let span = self.span(row);
            let mut values = Vec::new();
            for e in self.rs(row, RULE_expression) {
                values.push(self.visit(e)?);
            }
            rows.push(obj(
                "ValuesRow",
                vec![("span", span), ("values", J::Arr(values))],
            ));
        }
        Ok(obj(
            "ValuesBody",
            vec![
                ("span", span),
                ("columns", J::Arr(columns)),
                ("rows", J::Arr(rows)),
            ],
        ))
    }
    fn from_clause(&mut self, n: u32) -> BR<J> {
        let (source, binding) = self.names(n, self.t(n, AS).is_some())?;
        if let Some(cs) = self.r(n, RULE_callSuffix) {
            let function = source;
            let binding = binding.ok_or_else(|| self.incomplete(n))?;
            let span = self.span(n);
            let call_span = self.span_between(function, cs)?;
            let callee = obj(
                "NameExpr",
                vec![
                    ("span", self.span(function)),
                    ("name", J::s(self.text(function))),
                ],
            );
            let mut args = Vec::new();
            for e in self.rs(cs, RULE_expression) {
                args.push(self.visit(e)?);
            }
            let call = obj(
                "CallExpr",
                vec![
                    ("span", call_span),
                    ("callee", callee),
                    ("arguments", J::Arr(args)),
                    ("aggregate_order_by", J::Arr(vec![])),
                ],
            );
            return Ok(obj(
                "TableFunctionFromClause",
                vec![
                    ("span", span),
                    ("call", call),
                    ("binding_name", J::s(self.text(binding))),
                ],
            ));
        }
        Ok(obj(
            "FromClause",
            vec![
                ("span", self.span(n)),
                ("source_name", J::s(self.text(source))),
                ("binding_name", J::Null),
            ],
        ))
    }
    fn distinct_clause(&self, body: u32) -> BR<J> {
        let select = self.required(body, RULE_selectClause)?;
        Ok(match self.t(select, DISTINCT) {
            None => J::Null,
            Some(k) => {
                let st = self.c.tk(k);
                let end = self.end_position(k);
                obj(
                    "DistinctClause",
                    vec![("span", self.span_j(st.line, st.col + 1, end, 0))],
                )
            }
        })
    }
    fn join_clause(&mut self, n: u32) -> BR<J> {
        let (target, binding) = self.names(n, self.t(n, AS).is_some())?;
        let body = self.r(n, RULE_joinBody);
        let inline = self.r(n, RULE_joinInlineStep);
        let (source, steps, on_clause) = if let Some(b) = body {
            (
                self.r(b, RULE_identifier),
                self.rs(b, RULE_joinTraversalStep),
                self.r(b, RULE_joinOnClause),
            )
        } else if let Some(i) = inline {
            (
                self.r(i, RULE_identifier),
                self.rs(i, RULE_joinTraversalStep),
                self.r(i, RULE_joinOnClause),
            )
        } else {
            (None, Vec::new(), None)
        };
        let Some(binding) = binding else {
            let kind_text = self.text(self.required(n, RULE_joinKind)?);
            let span = self.span(n);
            let on = match self.r(n, RULE_expression) {
                None => J::Null,
                Some(e) => {
                    let on_span = self.span_from_token(self.token(n, ON)?, e)?;
                    let expression = self.visit(e)?;
                    obj(
                        "JoinOnClause",
                        vec![("span", on_span), ("expression", expression)],
                    )
                }
            };
            return Ok(obj(
                "JoinClause",
                vec![
                    ("span", span),
                    ("kind", J::s(kind_text)),
                    ("target_relation_name", J::s(self.text(target))),
                    ("target_binding_name", J::s(self.text(target))),
                    ("source_binding_name", J::Null),
                    ("traversal_steps", J::Arr(vec![])),
                    ("on_clause", on),
                    ("target_binding_span", self.span(target)),
                    ("uses_named_input", J::Bool(true)),
                    ("asof", J::Bool(self.t(n, ASOF).is_some())),
                ],
            ));
        };
        let kind_text = self.c.tk_text(self.c.n(n).start).to_string();
        let span = self.span(n);
        let mut built_steps = Vec::new();
        for s in steps {
            let ids = self.rs(s, RULE_identifier);
            let (relationship, roles) = match ids.as_slice() {
                [name] => (*name, None),
                [name, source, target] => (*name, Some((*source, *target))),
                _ => return Err(self.incomplete(s)),
            };
            built_steps.push(obj(
                "JoinTraversalStep",
                vec![
                    ("span", self.span(s)),
                    ("relationship_name", J::s(self.text(relationship))),
                    (
                        "source_endpoint_role",
                        opt(roles.map(|(id, _)| J::s(self.text(id)))),
                    ),
                    (
                        "target_endpoint_role",
                        opt(roles.map(|(_, id)| J::s(self.text(id)))),
                    ),
                ],
            ));
        }
        let on = match on_clause {
            None => J::Null,
            Some(o) => {
                let s = self.span(o);
                let e = self.visit(self.required(o, RULE_expression)?)?;
                obj("JoinOnClause", vec![("span", s), ("expression", e)])
            }
        };
        Ok(obj(
            "JoinClause",
            vec![
                ("span", span),
                ("kind", J::s(kind_text)),
                ("target_relation_name", J::s(self.text(target))),
                ("target_binding_name", J::s(self.text(binding))),
                (
                    "source_binding_name",
                    source.map(|s| J::s(self.text(s))).unwrap_or(J::Null),
                ),
                ("traversal_steps", J::Arr(built_steps)),
                ("on_clause", on),
                ("target_binding_span", self.span(binding)),
                ("uses_named_input", J::Bool(false)),
                ("asof", J::Bool(false)),
            ],
        ))
    }
    fn set_operation_body(&mut self, n: u32) -> BR<J> {
        let operator = self.required(n, RULE_setOperationKind)?;
        let quantifier = self.r(n, RULE_setQuantifier);
        let span = self.span_between(operator, n)?;
        let op = self.text(operator);
        let block = self.t(n, COLON).is_some();
        let mut operands = Vec::new();
        for item in self.rs(
            n,
            if block {
                RULE_setOperand
            } else {
                RULE_identifier
            },
        ) {
            let name = if block {
                self.required(item, RULE_identifier)?
            } else {
                item
            };
            operands.push(obj(
                "SetOperand",
                vec![
                    ("span", self.span(item)),
                    ("relation_name", J::s(self.text(name))),
                ],
            ));
        }
        Ok(obj(
            "SetOperationBody",
            vec![
                ("span", span),
                ("kind", J::s(op)),
                ("operator_span", self.span(operator)),
                (
                    "quantifier",
                    quantifier
                        .map(|q| {
                            let t = self.text(q);
                            J::s(t)
                        })
                        .unwrap_or(J::Null),
                ),
                (
                    "quantifier_span",
                    quantifier.map(|q| self.span(q)).unwrap_or(J::Null),
                ),
                ("operands", J::Arr(operands)),
            ],
        ))
    }
    fn where_clause(&mut self, n: u32) -> BR<J> {
        let expression = if self.t(n, COLON).is_some() {
            self.predicate_suite(self.required(n, RULE_predicateSuite)?)?
        } else if self.r(n, RULE_predicateBody).is_some() {
            return Err(self.err(WHERE_LINE_THEN_BLOCK, self.token(n, INDENT)?));
        } else {
            self.visit(self.required(n, RULE_expression)?)?
        };
        Ok(obj(
            "WhereClause",
            vec![("span", self.span(n)), ("expression", expression)],
        ))
    }
    fn let_clause(&mut self, n: u32) -> BR<J> {
        let span = self.span(n);
        let mut bindings = Vec::new();
        self.clause_lines(n, RULE_letLine, RULE_letBody, |b, line| {
            for item in b.rs(line, RULE_letBinding) {
                let span = b.span(item);
                let name = b.text(b.required(item, RULE_fieldName)?);
                let e = b.visit(b.required(item, RULE_expression)?)?;
                bindings.push(obj(
                    "LetBinding",
                    vec![("span", span), ("name", J::s(name)), ("expression", e)],
                ));
            }
            Ok(())
        })?;
        Ok(obj(
            "LetClause",
            vec![("span", span), ("bindings", J::Arr(bindings))],
        ))
    }
    fn group_by_clause(&mut self, n: u32) -> BR<J> {
        let span = self.span(n);
        let mut items = Vec::new();
        let mut grouping_sets = Vec::new();
        self.clause_lines(n, RULE_groupByLine, RULE_groupByBody, |b, line| {
            for item in b.rs(line, RULE_groupByItem) {
                if let Some(k) = b.t(item, NUMBER) {
                    return Err(b.err("Ordinal GROUP BY expressions are not supported.", k));
                }
                if let Some(form) = b.r(item, RULE_groupingSets) {
                    grouping_sets.push(b.grouping_sets(form, &mut items)?);
                } else {
                    items.push(b.group_by_item(b.required(item, RULE_dottedName)?)?);
                }
            }
            Ok(())
        })?;
        let mut fields = vec![("span", span), ("items", J::Arr(items))];
        if !grouping_sets.is_empty() {
            fields.push(("grouping_sets", J::Arr(grouping_sets)));
        }
        Ok(obj("GroupByClause", fields))
    }
    fn group_by_item(&self, name: u32) -> BR<J> {
        let key = self.dotted_name_expr(name)?;
        Ok(obj(
            "GroupByItem",
            vec![("span", self.span(name)), ("key", key)],
        ))
    }
    /// `rollup(...)`, `cube(...)` or `grouping sets(...)`; its names join `items`, where each of
    /// its sets reads them by position.
    fn grouping_sets(&self, n: u32, items: &mut Vec<J>) -> BR<J> {
        let (kind, written) = if self.t(n, ROLLUP).is_some() {
            ("rollup", vec![n])
        } else if self.t(n, CUBE).is_some() {
            ("cube", vec![n])
        } else {
            ("sets", self.rs(n, RULE_groupingSet))
        };
        let mut sets = Vec::new();
        for set in written {
            let mut keys = Vec::new();
            for name in self.rs(set, RULE_dottedName) {
                keys.push(J::int(items.len()));
                items.push(self.group_by_item(name)?);
            }
            sets.push(obj(
                "GroupingSet",
                vec![("span", self.span(set)), ("keys", J::Arr(keys))],
            ));
        }
        Ok(obj(
            "GroupingSets",
            vec![
                ("span", self.span(n)),
                ("kind", J::s(kind)),
                ("sets", J::Arr(sets)),
            ],
        ))
    }
    fn select_items(&mut self, n: u32) -> BR<J> {
        let header = self.r(n, RULE_selectLine);
        let mut items = Vec::new();
        self.clause_lines(n, RULE_selectLine, RULE_selectBody, |b, line| {
            let window = b.r(line, RULE_selectWindowItem);
            if let Some(w) = window
                && Some(line) == header
            {
                return Err(b.err(WINDOW_ITEM_LINE, b.c.n(w).start));
            }
            for item in b.rs(line, RULE_selectItem) {
                let built = b.select_item(item)?;
                items.push(built);
            }
            if let Some(w) = window {
                let span = b.span(w);
                let alias = b.text(b.required(w, RULE_fieldName)?);
                let e = b.window_expression(b.required(w, RULE_windowExpression)?)?;
                items.push(obj(
                    "SelectItem",
                    vec![("span", span), ("alias", J::s(alias)), ("expression", e)],
                ));
            }
            Ok(())
        })?;
        Ok(J::Arr(items))
    }
    fn select_item(&mut self, n: u32) -> BR<J> {
        let expression = if let Some(c) = self.t(n, COLLECT) {
            let id = self.required(n, RULE_identifier)?;
            obj(
                "CollectRelationExpr",
                vec![
                    ("span", self.span_from_token(c, id)?),
                    ("relation_name", J::s(self.text(id))),
                ],
            )
        } else {
            self.visit(self.required(n, RULE_expression)?)?
        };
        let alias = if self.t(n, ASSIGN).is_some() {
            J::s(self.text(self.required(n, RULE_fieldName)?))
        } else {
            J::Null
        };
        Ok(obj(
            "SelectItem",
            vec![
                ("span", self.span(n)),
                ("alias", alias),
                ("expression", expression),
            ],
        ))
    }
    /// A `selectWindowItem`'s call with its window block, or a call with an `expressionWindow`.
    fn window_expression(&mut self, n: u32) -> BR<J> {
        let use_ = match self.r(n, RULE_expressionWindow) {
            Some(tail) => tail,
            None => self.required(n, RULE_windowSpec)?,
        };
        let identifier = self.r(use_, RULE_identifier);
        let base = identifier.map(|i| {
            obj(
                "NamedWindowReference",
                vec![("span", self.span(i)), ("name", J::s(self.text(i)))],
            )
        });
        let use_kind = if base.is_none() {
            "inline"
        } else if self.r(use_, RULE_windowSpecBody).is_none() && self.t(use_, LPAREN).is_none() {
            "named_direct"
        } else {
            "named_extended"
        };
        self.window_expr_common(n, use_, use_kind, base)
    }
    fn window_expr_common(
        &mut self,
        n: u32,
        spec_ctx: u32,
        use_kind: &str,
        base: Option<J>,
    ) -> BR<J> {
        if self.in_window {
            let at = self.t(spec_ctx, WINDOW).ok_or_else(|| self.incomplete(n))?;
            return Err(self.err(NESTED_WINDOW, at));
        }
        self.in_window = true;
        let built = self.window_expr_parts(n, spec_ctx, use_kind, base);
        self.in_window = false;
        built
    }
    fn window_expr_parts(
        &mut self,
        n: u32,
        spec_ctx: u32,
        use_kind: &str,
        base: Option<J>,
    ) -> BR<J> {
        // py: its tail's token lookups climb 13 frames above its visit.
        self.touch(n, 13)?;
        let dotted = self.required(n, RULE_dottedName)?;
        // A call inside an expression keeps its arguments beside its window part.
        let (suffix, tail) = match self.r(n, RULE_callArguments) {
            Some(arguments) => (arguments, spec_ctx),
            None => (self.required(n, RULE_callSuffix)?, n),
        };
        let call = self.call_expr(dotted, suffix, 0)?;
        let parts = self.rs(dotted, RULE_namePart);
        let (name, namespace) = parts.split_last().ok_or_else(|| self.incomplete(dotted))?;
        let nth = self.r(tail, RULE_nthValueDirection).map(|d| {
            let first = self.t(d, FIRST).is_some();
            obj(
                "AuthoredWindowNthDirection",
                vec![
                    ("span", self.span(d)),
                    ("kind", if first { J::s("first") } else { J::s("last") }),
                ],
            )
        });
        let nulls = self.r(tail, RULE_nullTreatment).map(|d| {
            let respect = self.t(d, RESPECT).is_some();
            obj(
                "AuthoredWindowNullTreatment",
                vec![
                    ("span", self.span(d)),
                    (
                        "kind",
                        if respect {
                            J::s("respect")
                        } else {
                            J::s("ignore")
                        },
                    ),
                ],
            )
        });
        if self.c.rule_of(spec_ctx) == RULE_windowSpec {
            self.reject_inline_window_clause(spec_ctx)?;
        }
        // py: the spec is a visit of its own, 4 frames below the window
        // expression's and 6 above its expressions; the call's are 7 below.
        let spec = self.deeper(3, |b| match b.c.rule_of(spec_ctx) {
            RULE_windowSpec => {
                let span = b.span(spec_ctx);
                b.window_spec_from_body(b.required(spec_ctx, RULE_windowSpecBody)?, span)
            }
            RULE_expressionWindow => {
                let start = b.t(spec_ctx, WINDOW).ok_or_else(|| b.incomplete(n))?;
                let span = b.span_from_token(start, spec_ctx)?;
                b.compact_window_spec(b.r(spec_ctx, RULE_compactWindowSpec), span)
            }
            _ => b.qualify_inline_window_spec(spec_ctx),
        })?;
        let identity = obj(
            "WindowFunctionIdentity",
            vec![
                (
                    "namespace",
                    J::Arr(namespace.iter().map(|&p| J::s(self.text(p))).collect()),
                ),
                ("name", J::s(self.text(*name))),
                ("role", J::s("window_function")),
            ],
        );
        Ok(obj(
            "WindowExpr",
            vec![
                ("span", self.span(n)),
                ("call", call),
                ("spec", spec),
                ("identity", identity),
                ("use_kind", J::s(use_kind)),
                ("base", opt(base)),
                ("nth_direction", opt(nth)),
                ("null_treatment", opt(nulls)),
            ],
        ))
    }
    /// The deepest frame the oracle reaches above its visit of `n` before a
    /// visit this builder makes too (stage2/prep/syntaxdepth/vcompare.py over
    /// the corpus and the lane's shapes); 11 for a kind not measured.
    fn peak_above(&self, n: u32) -> usize {
        match self.c.rule_of(n) {
            RULE_primaryExpression | RULE_qualifyPrimaryExpression
                if self.c.kid_count(n) == 1
                    && (self.r(n, RULE_literal).is_some()
                        || self.r(n, RULE_dottedName).is_some()) =>
            {
                9
            }
            RULE_qualifyWindowExpression => 13,
            RULE_comparisonExpression | RULE_qualifyComparisonExpression => 8,
            RULE_conditionalExpression
            | RULE_orExpression
            | RULE_andExpression
            | RULE_notExpression
            | RULE_additiveExpression
            | RULE_multiplicativeExpression
            | RULE_qualifyConditionalExpression
            | RULE_qualifyOrExpression
            | RULE_qualifyAndExpression
            | RULE_qualifyNotExpression
            | RULE_qualifyAdditiveExpression => 7,
            RULE_unaryExpression | RULE_qualifyUnaryExpression | RULE_frameBound => 6,
            _ => 11,
        }
    }
    /// Stops the build where the oracle runs out of frames `peak` above a
    /// context of `n` it visits and this builder walks inline.
    fn touch(&mut self, n: u32, peak: usize) -> BR<()> {
        if self.frames > 0 && self.frames + peak > MAX_VISIT_FRAMES {
            self.deep = Some(self.c.n(n).start);
            return Err(self.err("", self.c.n(n).start));
        }
        if TRACING.load(std::sync::atomic::Ordering::Relaxed) && self.frames > 0 {
            TRACE
                .lock()
                .map_err(|_| self.err("The parser trace is unavailable.", self.c.n(n).start))?
                .push((self.c.n(n).start, self.c.rule_of(n), self.frames + peak));
        }
        Ok(())
    }
    /// Runs `f` with `k` more oracle frames below the current visit, where the
    /// oracle visits a context this builder walks inline.
    fn deeper<T>(&mut self, k: usize, f: impl FnOnce(&mut Self) -> BR<T>) -> BR<T> {
        let k = if self.frames == 0 { 0 } else { k };
        self.frames += k;
        let r = f(self);
        self.frames -= k;
        r
    }
    fn reject_inline_window_clause(&self, n: u32) -> BR<()> {
        if let Some(i) = self.r(n, RULE_windowInlineClause) {
            return Err(self.err(COMPOUND_SAME_LINE, self.c.n(i).start));
        }
        Ok(())
    }
    fn qualify_inline_window_spec(&mut self, n: u32) -> BR<J> {
        let span = self.span(n);
        if self.t(n, LPAREN).is_some() {
            return self.compact_window_spec(self.r(n, RULE_compactWindowSpec), span);
        }
        self.window_spec_from_body(self.required(n, RULE_windowSpecBody)?, span)
    }
    fn named_window_declaration(&mut self, n: u32) -> BR<J> {
        self.reject_inline_window_clause(n)?;
        let ids = self.rs(n, RULE_identifier);
        let (name, base) = match ids.as_slice() {
            [name] => (*name, J::Null),
            [name, base] => (
                *name,
                obj(
                    "NamedWindowReference",
                    vec![("span", self.span(*base)), ("name", J::s(self.text(*base)))],
                ),
            ),
            _ => return Err(self.incomplete(n)),
        };
        let body = self.r(n, RULE_windowSpecBody);
        let span = self.span(n);
        let spec = if self.t(n, LPAREN).is_some() {
            let s = self.span(n);
            self.compact_window_spec(self.r(n, RULE_compactWindowSpec), s)?
        } else if let Some(b) = body {
            let s = self.span(b);
            self.window_spec_from_body(b, s)?
        } else {
            J::Null
        };
        Ok(obj(
            "NamedWindowDeclaration",
            vec![
                ("span", span),
                ("name", J::s(self.text(name))),
                ("base", base),
                ("spec", spec),
            ],
        ))
    }
    fn compact_window_spec(&mut self, n: Option<u32>, span: J) -> BR<J> {
        let n = match n {
            None => {
                return Ok(obj(
                    "WindowSpec",
                    vec![
                        ("span", span),
                        ("partition_by", J::Arr(vec![])),
                        ("order_by", J::Arr(vec![])),
                        ("frame", omitted_frame()),
                    ],
                ));
            }
            Some(n) => n,
        };
        let frame = self.r(n, RULE_compactWindowFrame);
        let mut partition = Vec::new();
        for e in self.rs(n, RULE_expression) {
            partition.push(self.visit(e)?);
        }
        let mut order = Vec::new();
        for o in self.rs(n, RULE_orderItem) {
            order.push(self.order_item(o, false)?);
        }
        let frame = match frame {
            None => omitted_frame(),
            Some(f) => self.window_frame(f)?,
        };
        Ok(obj(
            "WindowSpec",
            vec![
                ("span", span),
                ("partition_by", J::Arr(partition)),
                ("order_by", J::Arr(order)),
                ("frame", frame),
            ],
        ))
    }
    fn window_spec_from_body(&mut self, body: u32, span: J) -> BR<J> {
        let partition_clause = self.r(body, RULE_partitionByClause);
        let order_clause = self.r(body, RULE_orderByClause);
        let mut partition = Vec::new();
        if let Some(pc) = partition_clause {
            self.clause_lines(
                pc,
                RULE_windowPartitionLine,
                RULE_windowPartitionBody,
                |b, line| {
                    for item in b.rs(line, RULE_windowPartitionItem) {
                        let e = b.visit(b.required(item, RULE_expression)?)?;
                        partition.push(e);
                    }
                    Ok(())
                },
            )?;
        }
        let mut order = Vec::new();
        if let Some(oc) = order_clause {
            let mut items = Vec::new();
            self.clause_lines(oc, RULE_orderByLine, RULE_orderByBody, |b, line| {
                for item in b.rs(line, RULE_orderItem) {
                    items.push(b.order_item(item, false)?);
                }
                Ok(())
            })?;
            order = items;
        }
        let frame = match self.r(body, RULE_windowFrameClause) {
            None => omitted_frame(),
            Some(f) => self.window_frame(f)?,
        };
        Ok(obj(
            "WindowSpec",
            vec![
                ("span", span),
                ("partition_by", J::Arr(partition)),
                ("order_by", J::Arr(order)),
                ("frame", frame),
            ],
        ))
    }
    fn window_frame(&mut self, n: u32) -> BR<J> {
        let mut bounds = Vec::new();
        for b in self.rs(n, RULE_frameBound) {
            bounds.push(self.frame_bound(b)?);
        }
        let unit = if self.t(n, ROWS).is_some() {
            "rows"
        } else if self.t(n, RANGE).is_some() {
            "range"
        } else {
            "groups"
        };
        let exclusion = if self.t(n, EXCLUDE).is_none() {
            "omitted"
        } else if self.t(n, NO).is_some() {
            "no_others"
        } else if self.t(n, CURRENT).is_some() {
            "current_row"
        } else if self.t(n, GROUP).is_some() {
            "group"
        } else {
            "ties"
        };
        let unit_j = J::s(unit);
        let excl = J::s(exclusion);
        let mut bounds = bounds.into_iter();
        let start = bounds.next().ok_or_else(|| self.incomplete(n))?;
        let (kind, end) = if self.t(n, BETWEEN).is_some() {
            (
                J::s("between"),
                bounds.next().ok_or_else(|| self.incomplete(n))?,
            )
        } else {
            (J::s("shorthand"), J::Null)
        };
        if bounds.next().is_some() {
            return Err(self.incomplete(n));
        }
        Ok(obj_plain(vec![
            ("kind", kind),
            ("unit", unit_j),
            ("start", start),
            ("end", end),
            ("exclusion", excl),
        ]))
    }
    fn frame_bound(&mut self, n: u32) -> BR<J> {
        // py: a visit of its own.
        self.touch(n, self.peak_above(n))?;
        let bound = |kind: &str, offset: J| {
            let mut f = vec![("kind", J::s(kind)), ("offset", offset)];
            f.insert(0, ("$type", J::s("WindowFrameBound")));
            J::Obj(f)
        };
        if self.t(n, UNBOUNDED).is_some() {
            let k = if self.t(n, PRECEDING).is_some() {
                "unbounded_preceding"
            } else {
                "unbounded_following"
            };
            return Ok(bound(k, J::Null));
        }
        if self.t(n, CURRENT).is_some() {
            return Ok(bound("current_row", J::Null));
        }
        let k = if self.t(n, PRECEDING).is_some() {
            "offset_preceding"
        } else {
            "offset_following"
        };
        // py: the bound is a visit of its own, 3 frames above its offset's.
        let offset = self.deeper(3, |b| b.visit(b.required(n, RULE_expression)?))?;
        Ok(bound(k, offset))
    }
    fn satisfying_clause(&mut self, n: u32) -> BR<J> {
        let expression = match self.r(n, RULE_predicateSuite) {
            Some(s) => self.predicate_suite(s)?,
            None => self.visit(self.required(n, RULE_expression)?)?,
        };
        Ok(obj(
            "SatisfyingClause",
            vec![("span", self.span(n)), ("expression", expression)],
        ))
    }
    fn qualify_clause(&mut self, n: u32) -> BR<J> {
        let expression = match self.r(n, RULE_qualifyBody) {
            None => self.visit(self.required(n, RULE_qualifyExpression)?)?,
            Some(b) => {
                let lines = self.rs(b, RULE_qualifyLine);
                self.joined_lines(
                    n,
                    lines.into_iter().map(Ok).collect(),
                    RULE_qualifyExpression,
                )?
            }
        };
        Ok(obj(
            "QualifyClause",
            vec![("span", self.span(n)), ("expression", expression)],
        ))
    }
    fn order_by_clause(&mut self, n: u32) -> BR<J> {
        let span = self.span(n);
        let mut items = Vec::new();
        self.clause_lines(n, RULE_orderByLine, RULE_orderByBody, |b, line| {
            for item in b.rs(line, RULE_orderItem) {
                items.push(b.order_item(item, true)?);
            }
            Ok(())
        })?;
        Ok(obj(
            "OrderByClause",
            vec![("span", span), ("items", J::Arr(items))],
        ))
    }
    fn predicate_suite(&mut self, n: u32) -> BR<J> {
        // _clause_lines(predicateLine, predicateBody) feeding _joined_lines lazily.
        let header = self.r(n, RULE_predicateLine);
        let body = self.r(n, RULE_predicateBody);
        let lines = match header {
            Some(h) => vec![h],
            None => self.rs(body.ok_or_else(|| self.incomplete(n))?, RULE_predicateLine),
        };
        let mut seq: Vec<BR<u32>> = Vec::new();
        for line in lines {
            seq.push(Ok(line));
            if let Some(comma) = self.trailing_comma(line) {
                seq.push(Err(self.err(TRAILING_COMMA, comma)));
                break;
            }
        }
        if header.is_some() && body.is_some() {
            seq.push(Err(self.err(HEADER_LINE_THEN_BLOCK, self.token(n, INDENT)?)));
        }
        self.joined_lines(n, seq, RULE_expression)
    }
    fn joined_lines(&mut self, n: u32, lines: Vec<BR<u32>>, expression_rule: u16) -> BR<J> {
        let mut first: Option<u32> = None;
        let mut result: Option<J> = None;
        for line in lines {
            let line = line?;
            let op = self.t(line, AND).or_else(|| self.t(line, OR));
            if let Some(o) = op {
                return Err(self.err(PREDICATE_LINE_OPERATOR, o));
            }
            let operand = self.visit(self.required(line, expression_rule)?)?;
            match (first, result.take()) {
                (Some(f), Some(r)) => {
                    let span = self.span_between(f, line)?;
                    result = Some(obj(
                        "BinaryExpr",
                        vec![
                            ("span", span),
                            ("left", r),
                            ("operator", J::s("and")),
                            ("right", operand),
                        ],
                    ));
                }
                _ => {
                    first = Some(line);
                    result = Some(operand);
                }
            }
        }
        result.ok_or_else(|| self.incomplete(n))
    }
    fn order_item(&mut self, n: u32, reject_ordinal: bool) -> BR<J> {
        let expression = self.visit(self.required(n, RULE_expression)?)?;
        if reject_ordinal
            && type_of(&expression) == "LiteralExpr"
            && let Some(J::Int(_)) = get(&expression, "value")
        {
            let (line, column) = self.span_start(n, self.field(n, &expression, "span")?)?;
            return Err(BuildError {
                message: "Ordinal ORDER BY expressions are not supported.".into(),
                line,
                column,
            });
        }
        let direction = if self.t(n, ASC).is_some() {
            J::s("asc")
        } else if self.t(n, DESC).is_some() {
            J::s("desc")
        } else {
            J::Null
        };
        let mut fields = vec![
            ("span", self.span(n)),
            ("expression", expression),
            ("direction", direction),
        ];
        for (token, word) in [(FIRST, "first"), (LAST, "last")] {
            if self.t(n, token).is_some() {
                fields.push(("nulls", J::s(word)));
            }
        }
        Ok(obj("OrderItem", fields))
    }
    #[allow(clippy::type_complexity)]
    fn relation_body(&mut self, n: u32) -> BR<[J; 12]> {
        let from = self.from_clause(self.required(n, RULE_fromClause)?)?;
        let steps = self.rs(n, RULE_relationStep);
        let joined: Vec<usize> = (0..steps.len())
            .filter(|&i| self.r(steps[i], RULE_joinClause).is_some())
            .collect();
        let tail = joined.last().map(|j| j + 1).unwrap_or(0);
        let mut joins = Vec::new();
        let mut filters = Vec::new();
        for &step in &steps[..tail] {
            if let Some(j) = self.r(step, RULE_joinClause) {
                joins.push(self.join_clause(j)?);
            } else if let Some(w) = self.r(step, RULE_whereClause) {
                let f = self.join_filter(w, joins.len())?;
                filters.push(f);
            }
        }
        let where_ = steps[tail..]
            .iter()
            .find_map(|&s| self.r(s, RULE_whereClause))
            .or_else(|| self.r(n, RULE_whereClause));
        let let_clause = match self.r(n, RULE_letClause) {
            Some(l) => self.let_clause(l)?,
            None => J::Null,
        };
        let where_j = match where_ {
            Some(w) => self.where_clause(w)?,
            None => J::Null,
        };
        let group = match self.r(n, RULE_groupByClause) {
            Some(g) => self.group_by_clause(g)?,
            None => J::Null,
        };
        let select = match self.r(n, RULE_selectClause) {
            Some(select) => self.select_items(select)?,
            None if self.c.rule_of(n) == RULE_checkBody => J::Arr(Vec::new()),
            None => return Err(self.incomplete(n)),
        };
        let mut windows = Vec::new();
        let mut wnodes: Vec<u32> = steps
            .iter()
            .filter_map(|&s| self.r(s, RULE_namedWindowDeclaration))
            .collect();
        wnodes.extend(self.rs(n, RULE_namedWindowDeclaration));
        for w in wnodes {
            windows.push(self.named_window_declaration(w)?);
        }
        let satisfying = match self.r(n, RULE_satisfyingClause) {
            Some(s) => self.satisfying_clause(s)?,
            None => J::Null,
        };
        let qualify = match self.r(n, RULE_qualifyClause) {
            Some(q) => self.qualify_clause(q)?,
            None => J::Null,
        };
        let order = match self.r(n, RULE_orderByClause) {
            Some(o) => self.order_by_clause(o)?,
            None => J::Null,
        };
        let limit = match self.r(n, RULE_limitClause) {
            Some(l) => {
                let span = self.span(l);
                let e = self.visit(self.required(l, RULE_expression)?)?;
                obj("LimitClause", vec![("span", span), ("expression", e)])
            }
            None => J::Null,
        };
        Ok([
            from,
            J::Arr(joins),
            J::Arr(filters),
            let_clause,
            where_j,
            group,
            select,
            J::Arr(windows),
            satisfying,
            qualify,
            order,
            limit,
        ])
    }
    fn join_filter(&mut self, w: u32, ordinal: usize) -> BR<J> {
        let clause = self.where_clause(w)?;
        let expression = self.field(w, &clause, "expression")?;
        let mut pending = vec![expression];
        while let Some(e) = pending.pop() {
            let t = type_of(e);
            let op = match get(e, "operator") {
                Some(J::Str(s)) => s.as_str(),
                _ => "",
            };
            if t == "BinaryExpr" && op == "and" {
                pending.push(self.field(w, e, "right")?);
                pending.push(self.field(w, e, "left")?);
            } else if !(t == "AnyExpr"
                || (t == "UnaryExpr"
                    && op == "not"
                    && type_of(self.field(w, e, "operand")?) == "AnyExpr"))
            {
                return Err(self.err(
                    "A WHERE before a later JOIN accepts only conjunctions of any(...) or not any(...); put ordinary row filters after the JOINs.",
                    self.c.n(w).start,
                ));
            }
        }
        let span = self.field(w, &clause, "span")?.clone();
        let expression = expression.clone();
        Ok(obj(
            "JoinFilterClause",
            vec![
                ("span", span),
                ("expression", expression),
                ("preceding_join_count", J::int(ordinal)),
            ],
        ))
    }

    // ---- expressions -------------------------------------------------------
    /// py: `AstBuilder.visit`; `frames` counts the oracle's Python frames at
    /// this visit, and past [`MAX_VISIT_FRAMES`] the build stops.
    pub fn visit(&mut self, n: u32) -> BR<J> {
        let root = self.frames == 0;
        if root {
            self.frames = self.base(n);
        }
        let built = self.visit_at(n);
        if root {
            self.frames = 0;
        }
        built
    }
    /// The oracle's depth at the first visit of an expression: by the rules
    /// above it (the trailing operand-only ones dropped), else the deepest seen.
    fn base(&self, n: u32) -> usize {
        let mut rules = Vec::new();
        let mut a = self.c.n(n).parent;
        while a != NO_PARENT && self.c.rule_of(a) != u16::MAX {
            rules.push(self.c.rule_of(a));
            a = self.c.n(a).parent;
        }
        let trailing = rules.iter().take_while(|r| is_pass_through(**r)).count();
        let key: Vec<&str> = rules[trailing..]
            .iter()
            .rev()
            .map(|r| RULES[*r as usize])
            .collect();
        let key = key.join("/");
        let base = BASES
            .binary_search_by(|(k, _)| (*k).cmp(key.as_str()))
            .map_or(DEEPEST_BASE, |i| BASES[i].1);
        usize::from(base)
    }
    fn visit_at(&mut self, mut n: u32) -> BR<J> {
        let start = self.c.n(n).start;
        loop {
            let r = self.c.rule_of(n);
            let count = self.c.kid_count(n);
            if is_pass_through(r) && count == 1 {
                n = self.kid_node(n, 0)?;
            } else if (r == RULE_primaryExpression || r == RULE_qualifyPrimaryExpression)
                && count == 3
                && self.t(n, LPAREN).is_some()
            {
                n = self.kid_node(n, 1)?;
            } else {
                break;
            }
        }
        if self.frames + self.peak_above(n) > MAX_VISIT_FRAMES {
            self.deep = Some(start);
            return Err(self.err("", start));
        }
        if self.nested_copy {
            let limit = crate::parser_api::MAX_CHAIN_EXPRESSIONS;
            let left = self.chain_expressions_left.checked_sub(1);
            *self.chain_expressions_left = left.ok_or_else(|| {
                self.err(
                    &format!("Nested comparison chains write their inner operands again as more than {limit} expressions, the most in one file or project; compute an inner operand in an earlier table."),
                    start,
                )
            })?;
        }
        if TRACING.load(std::sync::atomic::Ordering::Relaxed) {
            let rule = self.c.rule_of(n);
            TRACE
                .lock()
                .map_err(|_| self.err("The parser trace is unavailable.", self.c.n(n).start))?
                .push((self.c.n(n).start, rule, self.frames + self.peak_above(n)));
        }
        let weight = frames_to_nested_visit(self.c.rule_of(n));
        self.frames += weight;
        let built = self.visit_stepped(n);
        self.frames -= weight;
        built
    }
    fn visit_stepped(&mut self, n: u32) -> BR<J> {
        match self.c.rule_of(n) {
            RULE_conditionalExpression | RULE_qualifyConditionalExpression => {
                let ors = self.rs(
                    n,
                    if self.c.rule_of(n) == RULE_conditionalExpression {
                        RULE_orExpression
                    } else {
                        RULE_qualifyOrExpression
                    },
                );
                let when_false = self.kid_node(n, 4)?;
                let span = self.span(n);
                let [value, test] = ors.as_slice() else {
                    return Err(self.incomplete(n));
                };
                let when_true = self.visit(*value)?;
                let condition = self.visit(*test)?;
                let wf = self.visit(when_false)?;
                Ok(obj(
                    "ConditionalExpr",
                    vec![
                        ("span", span),
                        ("when_true", when_true),
                        ("condition", condition),
                        ("when_false", wf),
                    ],
                ))
            }
            RULE_orExpression
            | RULE_qualifyOrExpression
            | RULE_andExpression
            | RULE_qualifyAndExpression
            | RULE_additiveExpression
            | RULE_qualifyAdditiveExpression
            | RULE_multiplicativeExpression
            | RULE_qualifyMultiplicativeExpression => self.fold_binary(n),
            RULE_notExpression | RULE_qualifyNotExpression => {
                let span = self.span(n);
                let operand = self.visit(self.kid_node(n, 1)?)?;
                Ok(obj(
                    "UnaryExpr",
                    vec![
                        ("span", span),
                        ("operator", J::s("not")),
                        ("operand", operand),
                    ],
                ))
            }
            RULE_comparisonExpression | RULE_qualifyComparisonExpression => self.comparison(n),
            RULE_unaryExpression | RULE_qualifyUnaryExpression => {
                let span = self.span(n);
                let Some(Ch::T(k)) = self.c.n(n).kids.first() else {
                    return Err(self.incomplete(n));
                };
                let op = self.c.tk_text(*k).to_string();
                let operand = self.visit(self.kid_node(n, 1)?)?;
                Ok(obj(
                    "UnaryExpr",
                    vec![("span", span), ("operator", J::s(op)), ("operand", operand)],
                ))
            }
            RULE_primaryExpression | RULE_qualifyPrimaryExpression => self.primary(n),
            RULE_literal => self.literal(n),
            RULE_anyExpression => self.any_expression(n),
            RULE_windowExpression => self.window_expression(n),
            RULE_qualifyWindowExpression => {
                let spec = self.required(n, RULE_qualifyInlineWindowSpec)?;
                self.window_expr_common(n, spec, "inline", None)
            }
            RULE_expression | RULE_qualifyExpression => {
                let k = self.kid_node(n, 0)?;
                self.visit(k)
            }
            _ => Err(self.incomplete(n)),
        }
    }
    fn fold_binary(&mut self, n: u32) -> BR<J> {
        let [Ch::N(first), tail @ ..] = self.c.n(n).kids.as_slice() else {
            return Err(self.incomplete(n));
        };
        let mut result = self.visit(*first)?;
        let span = self.span(n);
        for pair in tail.chunks(2) {
            let [Ch::T(op), Ch::N(right)] = pair else {
                return Err(self.incomplete(n));
            };
            let op = self.c.tk_text(*op).to_string();
            let right = self.visit(*right)?;
            result = obj(
                "BinaryExpr",
                vec![
                    ("span", span.clone()),
                    ("left", result),
                    ("operator", J::s(op)),
                    ("right", right),
                ],
            );
        }
        Ok(result)
    }
    fn copy(&mut self, n: u32) -> BR<J> {
        let outer = (self.occurrence, self.nested_copy);
        self.nested_copy = self.occurrence != 0;
        self.copies += 1;
        self.occurrence = self.copies;
        let r = self.visit(n);
        (self.occurrence, self.nested_copy) = outer;
        r
    }
    fn comparison(&mut self, n: u32) -> BR<J> {
        let q = self.c.rule_of(n) == RULE_qualifyComparisonExpression;
        let operands = self.rs(
            n,
            if q {
                RULE_qualifyAdditiveExpression
            } else {
                RULE_additiveExpression
            },
        );
        let (&first, tail) = operands.split_first().ok_or_else(|| self.incomplete(n))?;
        let left = self.visit(first)?;
        let operators = self.rs(n, RULE_comparisonOperator);
        if !operators.is_empty() {
            if tail.len() != operators.len() {
                return Err(self.incomplete(n));
            }
            // Visit all operands in source order before copying a repeated one.
            let mut values = Vec::with_capacity(tail.len());
            for &o in tail {
                values.push(self.deeper(1, |b| b.visit(o))?);
            }
            if operators.len() == 2 && operators.iter().all(|&o| self.text(o) == "<=") {
                let [value, upper] = values.try_into().map_err(|_| self.incomplete(n))?;
                return Ok(obj(
                    "BetweenExpr",
                    vec![
                        ("span", self.span(n)),
                        ("value", value),
                        ("lower", left),
                        ("upper", upper),
                    ],
                ));
            }
            let mut first_value = Some(left);
            let mut result = None;
            for ((&start, &end), (op, right)) in operands
                .iter()
                .zip(tail)
                .zip(operators.into_iter().zip(values))
            {
                let span = self.span_between(start, end)?;
                let left = match first_value.take() {
                    Some(value) => value,
                    None => self.deeper(1, |b| b.copy(start))?,
                };
                let text = self.text(op);
                let operator = if text == "notlike" {
                    "not like".to_string()
                } else {
                    text
                };
                let comparison = obj(
                    "ComparisonExpr",
                    vec![
                        ("span", span),
                        ("left", left),
                        ("operator", J::s(operator)),
                        ("right", right),
                    ],
                );
                result = Some(match result {
                    None => comparison,
                    Some(previous) => obj(
                        "BinaryExpr",
                        vec![
                            ("span", self.span(n)),
                            ("left", previous),
                            ("operator", J::s("and")),
                            ("right", comparison),
                        ],
                    ),
                });
            }
            return result.ok_or_else(|| self.incomplete(n));
        }
        if self.t(n, BETWEEN).is_some() {
            let span = self.span(n);
            let [lower, upper] = tail else {
                return Err(self.incomplete(n));
            };
            let lower = self.visit(*lower)?;
            let upper = self.visit(*upper)?;
            return Ok(obj(
                "BetweenExpr",
                vec![
                    ("span", span),
                    ("value", left),
                    ("lower", lower),
                    ("upper", upper),
                ],
            ));
        }
        if self.t(n, IS).is_some() {
            return Ok(obj(
                "IsNullExpr",
                vec![
                    ("span", self.span(n)),
                    ("value", left),
                    ("negated", J::Bool(self.t(n, NOT).is_some())),
                ],
            ));
        }
        if self.t(n, IN).is_some() {
            if let Some(id) = self.r(n, RULE_identifier) {
                return Ok(obj(
                    "RelationMembershipExpr",
                    vec![
                        ("span", self.span(n)),
                        ("value", left),
                        ("relation_name", J::s(self.text(id))),
                        ("negated", J::Bool(self.t(n, NOT).is_some())),
                    ],
                ));
            }
            let span = self.span(n);
            let mut options = Vec::new();
            for o in self.rs(
                n,
                if q {
                    RULE_qualifyExpression
                } else {
                    RULE_expression
                },
            ) {
                // py: the options are visited from a generator, a frame deeper.
                options.push(self.deeper(1, |b| b.visit(o))?);
            }
            return Ok(obj(
                "MembershipExpr",
                vec![
                    ("span", span),
                    ("value", left),
                    ("options", J::Arr(options)),
                    ("negated", J::Bool(self.t(n, NOT).is_some())),
                ],
            ));
        }
        Ok(left)
    }
    fn primary(&mut self, n: u32) -> BR<J> {
        let q = self.c.rule_of(n) == RULE_qualifyPrimaryExpression;
        // py: a primary's nested visits are 3 frames below it (an any expression's
        // own visit, a literal's, a window's), a call's arguments 6 (a qualify
        // call's 5), its order items 7, a generator's 4 and a cast's value 4 at most.
        if let Some(a) = self.r(n, RULE_anyExpression) {
            return self.deeper(frames_to_nested_visit(RULE_anyExpression), |b| {
                b.any_expression(a)
            });
        }
        if q && let Some(w) = self.r(n, RULE_qualifyWindowExpression) {
            return self.visit(w);
        }
        if let Some(l) = self.r(n, RULE_literal) {
            return self.literal(l);
        }
        let expr_rule = if q {
            RULE_qualifyExpression
        } else {
            RULE_expression
        };
        if self.t(n, CAST).is_some() {
            let span = self.span(n);
            let value = self.deeper(1, |b| b.visit(b.required(n, expr_rule)?))?;
            let target = self.type_expression(self.required(n, RULE_typeExpression)?)?;
            return Ok(obj(
                "CastExpr",
                vec![("span", span), ("value", value), ("target", target)],
            ));
        }
        if let Some(e) = self.r(n, expr_rule) {
            return self.visit(e);
        }
        if self.t(n, EXISTS).is_some() {
            return Ok(obj(
                "RelationExistsExpr",
                vec![
                    ("span", self.span(n)),
                    (
                        "relation_name",
                        J::s(self.text(self.required(n, RULE_identifier)?)),
                    ),
                ],
            ));
        }
        if self.t(n, SCALAR).is_some() {
            return Ok(obj(
                "RelationScalarExpr",
                vec![
                    ("span", self.span(n)),
                    (
                        "relation_name",
                        J::s(self.text(self.required(n, RULE_identifier)?)),
                    ),
                    (
                        "column_name",
                        J::s(self.text(self.required(n, RULE_fieldName)?)),
                    ),
                ],
            ));
        }
        let dotted = self.required(n, RULE_dottedName)?;
        let callee = self.dotted_name_expr(dotted)?;
        if q {
            return match self.r(n, RULE_qualifyCallSuffix) {
                None => self.value_name(dotted, callee),
                Some(cs) => {
                    let span = self.span_between(dotted, cs)?;
                    let mut args = Vec::new();
                    for e in self.rs(cs, RULE_qualifyExpression) {
                        args.push(self.deeper(2, |b| b.visit(e))?);
                    }
                    Ok(obj(
                        "CallExpr",
                        vec![
                            ("span", span),
                            ("callee", callee),
                            ("arguments", J::Arr(args)),
                            ("aggregate_order_by", J::Arr(vec![])),
                        ],
                    ))
                }
            };
        }
        let arguments = match self.r(n, RULE_callArguments) {
            None => return self.value_name(dotted, callee),
            Some(a) => a,
        };
        let window = self.r(n, RULE_expressionWindow);
        if self.r(arguments, RULE_generatorTail).is_some() {
            if let Some(window) = window {
                return Err(self.err(GENERATOR_WINDOW, self.c.n(window).start));
            }
            let span = self.span_between(dotted, arguments)?;
            let generator = self.deeper(1, |b| b.generator(arguments))?;
            return Ok(obj(
                "CallExpr",
                vec![
                    ("span", span),
                    ("callee", callee),
                    ("arguments", J::Arr(vec![generator])),
                    ("aggregate_order_by", J::Arr(vec![])),
                ],
            ));
        }
        if window.is_some() {
            return self.window_expression(n);
        }
        self.call_expr(dotted, arguments, 3)
    }
    /// `deeper`: the oracle's frames to the arguments' visits past the caller's
    /// weight (a window call's are its weight); order items take one more.
    fn call_expr(&mut self, dotted: u32, suffix: u32, deeper: usize) -> BR<J> {
        let span = self.span_between(dotted, suffix)?;
        let callee = self.dotted_name_expr(dotted)?;
        let mut args = Vec::new();
        let mut by: Option<(u32, u32, Vec<J>)> = None;
        let mut after = None;
        for ch in self.c.n(suffix).kids.clone() {
            match ch {
                Ch::T(k) => after = Some(k),
                Ch::N(e) if self.c.rule_of(e) == RULE_expression => {
                    // ORDER BY holds order items, so the token BY before an expression is
                    // the one that starts the keys.
                    let key = after.filter(|&k| self.c.tk(k).ty == BY);
                    let value = self.deeper(deeper, |b| b.visit(e))?;
                    match (&mut by, key) {
                        (Some(_), Some(again)) => return Err(self.err(REPEATED_BY, again)),
                        (Some((_, last, keys)), None) => {
                            *last = e;
                            keys.push(value);
                        }
                        (None, Some(start)) => by = Some((start, e, vec![value])),
                        (None, None) => args.push(value),
                    }
                }
                Ch::N(_) => {}
            }
        }
        let mut order = Vec::new();
        for o in self.rs(suffix, RULE_orderItem) {
            order.push(self.deeper(deeper + 1, |b| b.order_item(o, true))?);
        }
        let mut fields = vec![
            ("span", span),
            ("callee", callee),
            ("arguments", J::Arr(args)),
            ("aggregate_order_by", J::Arr(order)),
        ];
        if let Some((start, last, keys)) = by {
            let span = self.span_from_token(start, last)?;
            let keys = vec![("span", span), ("keys", J::Arr(keys))];
            fields.push(("by", obj("CallKeys", keys)));
        }
        Ok(obj("CallExpr", fields))
    }
    fn hide(&mut self, name: &str) -> (Vec<(String, Param)>, Vec<(String, usize)>) {
        let header = std::mem::take(&mut self.header);
        let captures = std::mem::take(&mut self.captures);
        self.header = header.iter().filter(|(k, _)| k != name).cloned().collect();
        self.captures = captures
            .iter()
            .filter(|(k, _)| k != name)
            .cloned()
            .collect();
        (header, captures)
    }
    fn generator(&mut self, args: u32) -> BR<J> {
        let tail = self.required(args, RULE_generatorTail)?;
        let body = self.required(args, RULE_expression)?;
        let binding = self.required(tail, RULE_fieldName)?;
        let source = self.required(tail, RULE_dottedName)?;
        let test = self.r(tail, RULE_orExpression);
        let name = self.text(binding);
        let saved = self.hide(&name);
        let built = self.visit(body);
        let condition = match (&built, test) {
            (Ok(_), Some(t)) => Some(self.visit(t)),
            _ => None,
        };
        self.header = saved.0;
        self.captures = saved.1;
        let built = built?;
        let condition = match condition {
            Some(c) => c?,
            None => J::Null,
        };
        let parts: Vec<J> = self
            .rs(source, RULE_namePart)
            .into_iter()
            .map(|p| J::s(self.text(p)))
            .collect();
        let read = self.dotted_name_expr(source)?;
        let source_read = if type_of(&read) == "DottedNameExpr" {
            read
        } else {
            J::Null
        };
        Ok(obj(
            "GeneratorExpr",
            vec![
                ("span", self.span_between(body, tail)?),
                ("body", built),
                ("binding_name", J::s(name)),
                ("binding_span", self.span(binding)),
                ("source", J::Arr(parts)),
                ("source_span", self.span(source)),
                ("condition", condition),
                ("source_read", source_read),
            ],
        ))
    }
    fn any_expression(&mut self, n: u32) -> BR<J> {
        let binding = self.required(n, RULE_fieldName)?;
        let relation = self.required(n, RULE_identifier)?;
        let name = self.text(binding);
        let expression = self.required(n, RULE_expression)?;
        let saved = self.hide(&name);
        let predicate = self.visit(expression);
        self.header = saved.0;
        self.captures = saved.1;
        let predicate = predicate?;
        Ok(obj(
            "AnyExpr",
            vec![
                ("span", self.span(n)),
                ("predicate", predicate),
                ("binding_name", J::s(name)),
                ("binding_span", self.span(binding)),
                ("relation_name", J::s(self.text(relation))),
                ("relation_span", self.span(relation)),
            ],
        ))
    }
    fn value_name(&self, dotted: u32, name: J) -> BR<J> {
        if type_of(&name) == "DottedNameExpr"
            && let Some(J::Arr(parts)) = get(&name, "parts")
            && let [J::Str(a), J::Str(b)] = parts.as_slice()
            && let Some((_, ordinal)) = self.captures.iter().find(|(k, _)| k == a)
        {
            return Ok(obj(
                "CapturedFieldExpr",
                vec![
                    ("span", self.field(dotted, &name, "span")?.clone()),
                    ("capture", J::s(a.clone())),
                    ("field", J::s(b.clone())),
                    ("ordinal", J::int(*ordinal)),
                ],
            ));
        }
        if type_of(&name) != "NameExpr" {
            return Ok(name);
        }
        let n = self.field_text(dotted, &name, "name")?;
        Ok(match self.header.iter().find(|(k, _)| *k == n) {
            None => name,
            Some((_, p)) => {
                let mut fields = vec![
                    ("span", self.field(dotted, &name, "span")?.clone()),
                    ("name", J::s(n.clone())),
                    ("ordinal", J::int(p.ordinal)),
                    ("type_name", J::s(p.type_name.clone())),
                    ("nullability", p.nullability.clone()),
                ];
                if !matches!(p.decimal, J::Null) {
                    fields.push(("decimal", p.decimal.clone()));
                }
                obj("ParameterRefExpr", fields)
            }
        })
    }
    fn dotted_name_expr(&self, n: u32) -> BR<J> {
        let parts = self.rs(n, RULE_namePart);
        match parts.as_slice() {
            [] => Err(self.incomplete(n)),
            [part] => Ok(obj(
                "NameExpr",
                vec![("span", self.span(n)), ("name", J::s(self.text(*part)))],
            )),
            _ => Ok(obj(
                "DottedNameExpr",
                vec![
                    ("span", self.span(n)),
                    (
                        "parts",
                        J::Arr(parts.iter().map(|&part| J::s(self.text(part))).collect()),
                    ),
                ],
            )),
        }
    }
    fn literal(&mut self, n: u32) -> BR<J> {
        let value = if let Some(k) = self.t(n, STRING) {
            J::s(self.decode_string(k)?)
        } else if let Some(k) = self.t(n, NUMBER) {
            self.decode_number(k)?
        } else if self.t(n, TRUE).is_some() {
            J::Bool(true)
        } else if self.t(n, FALSE).is_some() {
            J::Bool(false)
        } else if self.t(n, NONE).is_some() || self.t(n, NULL).is_some() {
            J::Null
        } else {
            return Err(self.incomplete(n));
        };
        Ok(obj(
            "LiteralExpr",
            vec![("span", self.span(n)), ("value", value)],
        ))
    }
    fn decode_string(&self, k: u32) -> BR<String> {
        let t = self.c.tk(k);
        let text = self.c.tk_text(k);
        let chars: Vec<char> = text.chars().collect();
        let [_, body @ .., _] = chars.as_slice() else {
            return Err(self.err("Incomplete string literal.", k));
        };
        let mut out = String::with_capacity(body.len());
        let mut i = 0;
        while i < body.len() {
            let c = body[i];
            if c != '\\' {
                out.push(c);
                i += 1;
                continue;
            }
            if i + 1 >= body.len() {
                return Err(BuildError {
                    message: "String literal ends with an incomplete escape sequence.".into(),
                    line: t.line,
                    column: t.col + i as u32 + 2,
                });
            }
            let e = body[i + 1];
            let r = match e {
                '\\' => '\\',
                '"' => '"',
                '\'' => '\'',
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'b' => '\u{8}',
                'f' => '\u{c}',
                _ => {
                    return Err(BuildError {
                        message: pietto_diag::errors::unsupported_string_escape(e),
                        line: t.line,
                        column: t.col + i as u32 + 2,
                    });
                }
            };
            out.push(r);
            i += 2;
        }
        Ok(out)
    }
    fn decode_number(&self, k: u32) -> BR<J> {
        let t = self.c.tk(k);
        let text = self.c.tk_text(k);
        let e = |m: &str| BuildError {
            message: m.to_string(),
            line: t.line,
            column: t.col + 1,
        };
        if text.chars().count() > 4096 {
            return Err(e(
                "Numeric literal exceeds the maximum supported length of 4096 characters.",
            ));
        }
        let clean: String = text.chars().filter(|c| *c != '_').collect();
        if clean.contains('.') {
            let v = PyDecimal::from_literal(&clean)
                .ok_or_else(|| e("Numeric literal cannot be represented safely."))?;
            if !v.to_f64().is_finite() {
                return Err(e("Numeric literal must be finite."));
            }
            return Ok(J::Decimal(v));
        }
        PyInt::from_decimal(false, &clean)
            .map(J::Int)
            .ok_or_else(|| e("Numeric literal cannot be represented safely."))
    }
}

#[cfg(test)]
#[test]
fn missing_required_children_stop_the_build_at_their_owner() {
    use crate::parser_api::{_parse_migration_source, ParseTree};

    let source = "cutoff: Int = 1
query q:
    let walk:
        recursive union all limit 1:
            anchor 1
            step 1, 2
    from walk
    select n = vertex + 2
";
    for rule in [
        RULE_constantDefinition,
        RULE_recursiveBody,
        RULE_fromClause,
        RULE_additiveExpression,
        RULE_selectItem,
    ] {
        let (_, tree) = _parse_migration_source(source, None, true);
        let mut tree = tree.expect("valid source");
        let node = tree
            .nodes
            .iter_mut()
            .find(|node| {
                node.rule == rule && (rule != RULE_additiveExpression || node.kids.len() == 3)
            })
            .expect("required rule");
        let start = &tree.tokens[node.start as usize];
        match rule {
            RULE_constantDefinition => node.kids.retain(|kid| !matches!(kid, Ch::T(_))),
            RULE_additiveExpression => node.kids.truncate(2),
            _ => node.kids.clear(),
        }
        let cst = tree.cst();
        let Err(error) = B::new(&cst, None, false, &mut 0).script(ParseTree::ROOT) else {
            panic!("incomplete rule {rule} built an AST");
        };
        assert_eq!(error.message, "Incomplete syntax tree.");
        assert_eq!((error.line, error.column), (start.line, start.col + 1));
    }
}

fn omitted_frame() -> J {
    obj_plain(vec![
        ("kind", J::s("omitted")),
        ("unit", J::Null),
        ("start", J::Null),
        ("end", J::Null),
        ("exclusion", J::s("omitted")),
    ])
}
fn obj_plain(mut fields: Vec<(&'static str, J)>) -> J {
    fields.insert(0, ("$type", J::s("AuthoredWindowFrame")));
    J::Obj(fields)
}
fn is_pass_through(r: u16) -> bool {
    matches!(
        r,
        RULE_expression
            | RULE_conditionalExpression
            | RULE_orExpression
            | RULE_andExpression
            | RULE_notExpression
            | RULE_comparisonExpression
            | RULE_additiveExpression
            | RULE_multiplicativeExpression
            | RULE_unaryExpression
            | RULE_qualifyExpression
            | RULE_qualifyConditionalExpression
            | RULE_qualifyOrExpression
            | RULE_qualifyAndExpression
            | RULE_qualifyNotExpression
            | RULE_qualifyComparisonExpression
            | RULE_qualifyAdditiveExpression
            | RULE_qualifyMultiplicativeExpression
            | RULE_qualifyUnaryExpression
    )
}
