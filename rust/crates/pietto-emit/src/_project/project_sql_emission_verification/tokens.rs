//! The token reader's methods and the value spaces.

use super::*;
use pietto_sql::sql::mysql_render::{MysqlNeeds, mysql_needs};

/// `event.subject is subject` of two rendering subjects.
pub(crate) fn same_subject(a: &RenderSubject, b: &RenderSubject) -> bool {
    match (a, b) {
        (RenderSubject::Scope(a), RenderSubject::Scope(b)) => Arc::ptr_eq(a, b),
        (
            RenderSubject::Ref(rows::PlanRef::Project(a)),
            RenderSubject::Ref(rows::PlanRef::Project(b)),
        ) => Arc::ptr_eq(a, b),
        (
            RenderSubject::Ref(rows::PlanRef::Compiled(a)),
            RenderSubject::Ref(rows::PlanRef::Compiled(b)),
        ) => Arc::ptr_eq(a, b),
        // One compiled plan scope per statement.
        (RenderSubject::CompiledScope, RenderSubject::CompiledScope) => true,
        _ => false,
    }
}

impl<'a> Tokens<'a> {
    pub(crate) fn new(request: &'a PreparedEmission, rendered: &'a RenderedSQL) -> Self {
        Self::of(
            &request.family,
            crate::_project::project_sql_emission_contract::emission_origin_subjects(request),
            rendered,
        )
    }

    /// A compiled request's reader: every one of its origin subjects maps to None.
    pub(crate) fn compiled(family: &str, rendered: &'a RenderedSQL) -> Self {
        static NONE: std::sync::LazyLock<
            IndexMap<
                pietto_plan::py::ProjectSQLPlanScopeOrProjectSQLPlanRef,
                Arc<pietto_plan::_project::project_sql_plan_source_maps::ProjectSQLMappedSubject>,
            >,
        > = std::sync::LazyLock::new(IndexMap::new);
        Self::of(family, &NONE, rendered)
    }

    fn of(
        family: &str,
        subjects: &'a IndexMap<
            pietto_plan::py::ProjectSQLPlanScopeOrProjectSQLPlanRef,
            Arc<pietto_plan::_project::project_sql_plan_source_maps::ProjectSQLMappedSubject>,
        >,
        rendered: &'a RenderedSQL,
    ) -> Self {
        Self {
            data: &rendered.sql,
            events: rendered.events.iter(),
            offset: 0,
            subjects,
            quote: if family == "postgres" { '"' } else { '`' },
            spaces: Vec::new(),
            semantic_ranges: Vec::new(),
        }
    }

    /// `getattr(subjects.get(subject), "origins", ())`.
    pub(crate) fn origins(
        &self,
        subject: &RenderSubject,
    ) -> Vec<Arc<pietto_plan::_project::project_sql_plan_source_maps::ProjectSQLSourceMapEntry>>
    {
        use pietto_plan::py::ProjectSQLPlanScopeOrProjectSQLPlanRef as M;
        let key = match subject {
            RenderSubject::Scope(scope) => M::ProjectSQLPlanScope(scope.clone()),
            RenderSubject::Ref(rows::PlanRef::Project(reference)) => {
                M::ProjectSQLPlanRef(reference.clone())
            }
            RenderSubject::Ref(rows::PlanRef::Compiled(_)) | RenderSubject::CompiledScope => {
                return Vec::new();
            }
        };
        self.subjects
            .get(&key)
            .map(|mapped| mapped.origins.clone())
            .unwrap_or_default()
    }

    /// py: `take(kind, role, subject, expected, identifier=...)`: the token, start and end.
    pub(crate) fn take(
        &mut self,
        kind: &str,
        role: &str,
        subject: &RenderSubject,
        expected: Option<&str>,
        identifier: bool,
    ) -> Check<(String, i64, i64)> {
        if role != "value_space"
            && (self.events.as_slice().first()).is_some_and(|event| event.role == "value_space")
        {
            let (_, start, end) = self.take("syntax", "value_space", subject, None, false)?;
            self.spaces.push((start, end));
        }
        let _frame = crate::frames::enter("take");
        let event = self.events.next().ok_or("StopIteration")?;
        let length = i64::try_from(self.data.len()).map_err(|_| "ValueError")?;
        if event.kind != kind
            || event.role != role
            || !same_subject(&event.subject, subject)
            || event.start != self.offset
            || !(event.start < event.end && event.end <= length)
        {
            return Err("ValueError: token range or ownership");
        }
        if !_same(&event.origins, &self.origins(subject)) {
            return Err("ValueError: source map correspondence");
        }
        let token = std::str::from_utf8(
            &self.data[usize::try_from(event.start).map_err(|_| "ValueError")?
                ..usize::try_from(event.end).map_err(|_| "ValueError")?],
        )
        .map_err(|_| "UnicodeError")?
        .to_owned();
        if identifier {
            let quote = self.quote;
            if token.len() < 2 || !token.starts_with(quote) || !token.ends_with(quote) {
                return Err("ValueError: quoting");
            }
            let inner: Vec<char> = token[1..token.len() - 1].chars().collect();
            let (mut i, mut decoded) = (0, String::new());
            while i < inner.len() {
                let char = inner[i];
                if char == quote {
                    if i + 1 >= inner.len() || inner[i + 1] != quote {
                        return Err("ValueError: undoubled identifier quote");
                    }
                    i += 1;
                }
                decoded.push(char);
                i += 1;
            }
            if Some(decoded.as_str()) != expected {
                return Err("ValueError: identifier binding");
            }
        } else if expected.is_some_and(|expected| token != expected) {
            return Err("ValueError: SQL token");
        }
        self.offset = event.end;
        Ok((token, event.start, event.end))
    }

    /// The settings that a MySQL statement pins, once, right after its own SELECT: what they say
    /// that the statement holds.
    pub(crate) fn statement_hint(&mut self, subject: &RenderSubject) -> Check<MysqlNeeds> {
        let (hint, _, _) = self.take("syntax", "statement_hint", subject, None, false)?;
        hint.strip_suffix(' ')
            .and_then(mysql_needs)
            .ok_or("ValueError: SQL token")
    }

    /// Opens a value that `decimal_close` ends: a `numeric` without digits (`ReadCast::Digits`).
    pub(crate) fn decimal_open(&mut self, subject: &RenderSubject) -> Check<OpenDecimal<'a>> {
        self.take(
            "syntax",
            "open_decimal_text",
            subject,
            Some("CASE WHEN "),
            false,
        )?;
        Ok(OpenDecimal(self.events.clone()))
    }

    /// The test of the value since `opened`, and the value again wherever it stands: one that `digits`
    /// do not hold, a NaN among them, fails and names the column `of`.
    pub(crate) fn decimal_close(
        &mut self,
        opened: &OpenDecimal<'a>,
        (precision, scale): (i64, i64),
        (source, field): (i64, i64),
        subject: &RenderSubject,
    ) -> Check<()> {
        let since = opened.0.as_slice();
        let count = since
            .len()
            .checked_sub(self.events.len())
            .ok_or("IndexError")?;
        let value = since.get(..count).ok_or("IndexError")?;
        let whole = precision - scale;
        let texts = [
            " <> round(".to_owned(),
            format!(", {scale}) OR abs("),
            format!(
                ") >= 1e{whole} THEN CAST((SELECT 'Pietto Decimal misfit: {source}/{field}!') || '' AS pg_catalog.numeric({precision}, {scale})) ELSE CAST("
            ),
            format!(" AS pg_catalog.numeric({precision}, {scale})) END"),
        ];
        for (at, text) in texts.iter().enumerate() {
            self.take("syntax", "open_decimal_text", subject, Some(text), false)?;
            for event in value.iter().filter(|_| at + 1 < texts.len()) {
                let range = usize::try_from(event.start).map_err(|_| "ValueError")?
                    ..usize::try_from(event.end).map_err(|_| "ValueError")?;
                let text = std::str::from_utf8(self.data.get(range).ok_or("ValueError")?)
                    .map_err(|_| "UnicodeError")?;
                self.take(&event.kind, &event.role, &event.subject, Some(text), false)?;
            }
        }
        Ok(())
    }

    /// The role of the next token, if any.
    pub(crate) fn peek(&self) -> Option<&str> {
        self.events.clone().next().map(|event| event.role.as_str())
    }

    /// `next(events, None) is None and offset == len(data)`, and the `value_space` tokens are those
    /// that MySQL needs.
    pub(crate) fn finished(&mut self) -> bool {
        let spaces = match self.quote {
            '`' => std::str::from_utf8(self.data).ok().and_then(value_spaces),
            _ => Some(Vec::new()),
        };
        self.events.next().is_none()
            && usize::try_from(self.offset).is_ok_and(|offset| offset == self.data.len())
            && spaces.is_some_and(|spaces| {
                (spaces
                    .iter()
                    .map(|range| (range.start as i64, range.end as i64)))
                .eq(self.spaces.iter().copied())
            })
    }

    /// The expression ranges must be exactly `semantic_ranges`, with their origins.
    pub(crate) fn ranges_match(&self, rendered: &RenderedSQL) -> bool {
        rendered.expression_ranges.len() == self.semantic_ranges.len()
            && rendered
                .expression_ranges
                .iter()
                .zip(&self.semantic_ranges)
                .all(|(event, (role, subject, start, end))| {
                    event.kind == "expression_range"
                        && event.role == *role
                        && same_subject(&event.subject, subject)
                        && (event.start, event.end) == (*start, *end)
                        && _same(&event.origins, &self.origins(subject))
                })
    }
}

/// The extra spaces before each `?` of MySQL text (the plain text has none after `(` and one after
/// anything else), or None when MySQL would bind one value for another, or a space is needless.
///
/// For each read of a CTE but the first, MySQL parses the CTE's text once more, where an offset counts
/// from the `(` of the body. In a condition that it pushes into a derived table, it knows a `?` by its
/// offset: it takes the first value that has this offset in the statement or in such a copy.
pub fn value_spaces(sql: &str) -> Option<Vec<std::ops::Range<usize>>> {
    let mut spaces = Vec::new();
    let opening = ["WITH RECURSIVE ", "WITH "]
        .into_iter()
        .find(|word| sql.starts_with(word));
    let Some(opening) = opening.filter(|_| sql.contains('?')) else {
        return Some(spaces);
    };
    // The text with a quote in place of each byte of a quoted one.
    let mut quote = None;
    let bare = sql.bytes().map(|byte| match quote {
        Some(open) => {
            quote = quote.filter(|_| byte != open);
            b'"'
        }
        None if matches!(byte, b'`' | b'\'') => {
            quote = Some(byte);
            b'"'
        }
        None => byte,
    });
    let bare: Vec<u8> = bare.collect();
    let find = |from: usize, text: &[u8]| {
        let found = bare
            .get(from..)?
            .windows(text.len())
            .position(|w| w == text)?;
        Some(from + found)
    };
    // The CTEs by name, and the range of each body from its `(`.
    let (mut names, mut bodies) = (HashMap::new(), Vec::new());
    let mut at = opening.len();
    loop {
        // A list of names after the CTE's own stands before its ` AS (` alone.
        let name = sql.get(at..find(at, b" ")?)?;
        let open = find(at, b" AS (")? + 4;
        let mut depth = 0;
        let length = bare.get(open..)?.iter().position(|byte| {
            depth += i32::from(*byte == b'(') - i32::from(*byte == b')');
            depth == 0
        })?;
        names.insert(name, bodies.len());
        bodies.push(open..open + length);
        if bare.get(open + length..)?.starts_with(b"), ") {
            at = open + length + 3;
        } else {
            break;
        }
    }
    let body = |at: usize| bodies.iter().position(|body| body.contains(&at));
    // How often MySQL parses each body, up to twice. The reads of a CTE come after it.
    let mut parsed = vec![0; bodies.len()];
    let mut end = bare.len();
    while let Some(last) = bare.get(..end)?.iter().rposition(|byte| *byte == b'"') {
        let start = (bare.get(..last)?.iter()).rposition(|byte| *byte != b'"')? + 1;
        let (before, after) = (sql.get(..start)?, sql.get(last + 1..)?);
        let read = !after.starts_with('.')
            && (["FROM ", "JOIN "].iter().any(|word| before.ends_with(word))
                || before.ends_with('(') && after.starts_with(" AS "));
        if let Some(cte) = names.get(sql.get(start..=last)?).filter(|_| read) {
            let reader = body(start);
            if reader != Some(*cte) {
                parsed[*cte] = 2.min(parsed[*cte] + reader.map_or(1, |reader| parsed[reader]));
            }
        }
        end = start;
    }
    let mut taken = HashSet::new();
    for (at, _) in bare.iter().enumerate().filter(|(_, byte)| **byte == b'?') {
        let words = bare.get(..at)?.iter().rposition(|byte| *byte != b' ')? + 1;
        let from = at.min(words + usize::from(bare.get(words - 1) != Some(&b'(')));
        let copy = (body(at).filter(|cte| parsed[*cte] > 1)).map(|cte| at - bodies[cte].start);
        let right = copy.map_or(from == at, |place| {
            !taken.contains(&place) && (1..=at - from).all(|less| taken.contains(&(place - less)))
        });
        if !right {
            return None;
        }
        taken.extend([at]);
        taken.extend(copy);
        if from < at {
            spaces.push(from..at);
        }
    }
    Some(spaces)
}
