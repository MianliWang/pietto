grammar Pietto;

tokens {
    INDENT,
    DEDENT,
    CONSTANT_NAME,
    CHANGE, CREATE, ALTER, ADD, COLUMN, RENAME, TO, DROP, INSERT, INTO,
    UPDATE, SET, DELETE, RECURSIVE, ANCHOR, STEP,
    CONSTANT, MODEL,
    ROLLUP, CUBE, GROUPING, SETS
}

// A run of blank lines belongs to exactly one NEWLINE loop, so no decision
// reads ahead over the whole run again for each of its lines.
script
    : NEWLINE* ((definition | relationshipDefinition | relationshipTemplate | moduleStatement | constantDefinition | changeDefinition | modelDefinition) NEWLINE*)* EOF
    ;

definition
    : typeDefinition
    | enumDefinition
    | constraintDefinition
    | deriveDefinition
    | shapeDefinition
    | sourceDefinition
    | tableDefinition
    | queryDefinition
    | functionDefinition
    | checkRuleDefinition
    ;

// A top-level constant, `cutoff: Date = "2024-01-31"`; semantic
// analysis checks that the value is one literal of the declared type.  The
// parser API gives its name the type CONSTANT_NAME only on a line that starts
// with `name:` and holds an `=`, so no other line's parse or recovery sees it.
constantDefinition
    : CONSTANT_NAME COLON typeExpression ASSIGN expression NEWLINE
    ;

// Relationship declarations remain metadata outside semantic definitions.  The
// one-line form names its two endpoints by their relations; the builder checks
// its shape.
relationshipDefinition
    : RELATIONSHIP identifier COLON NEWLINE NEWLINE* INDENT relationshipBody DEDENT
    | RELATIONSHIP identifier COLON expression NEWLINE
    ;

// A predicate body is one expression, on the header line or as the only line
// of its block, as a `def` body is.
relationshipTemplate
    : RELATIONSHIP identifier LPAREN relationshipParameter (COMMA relationshipParameter)* COMMA? RPAREN COLON (NEWLINE NEWLINE* INDENT expression NEWLINE NEWLINE* DEDENT | expression NEWLINE)
    ;

relationshipParameter
    : fieldName (COMMA fieldName)* COLON identifier
    ;

relationshipBody
    : NEWLINE* relationshipEndpoint NEWLINE* relationshipEndpoint NEWLINE* (relationshipMatchClause NEWLINE*)?
    ;

relationshipEndpoint
    : ENDPOINT identifier COLON identifier NEWLINE
    ;

relationshipMatchClause
    : ON expression NEWLINE
    ;

// Module syntax is parser-only metadata outside semantic definitions.
moduleStatement
    : importStatement
    | exportStatement
    ;

importStatement
    : IMPORT importTarget COLON NEWLINE NEWLINE* INDENT importBody DEDENT
    | FROM importTarget IMPORT importItem (COMMA importItem)* NEWLINE
    | FROM importTarget IMPORT LPAREN importItem (COMMA importItem)* COMMA? RPAREN NEWLINE
    ;

importTarget
    : STRING
    ;

importBody
    : NEWLINE* importItem (importItem | NEWLINE)*
    ;

importItem
    : moduleDeclarationKind identifier (AS identifier)? NEWLINE?
    ;

exportStatement
    : EXPORT COLON NEWLINE NEWLINE* INDENT exportBody DEDENT
    | EXPORT exportItem (COMMA exportItem)* NEWLINE
    | EXPORT LPAREN exportItem (COMMA exportItem)* COMMA? RPAREN NEWLINE
    ;

exportBody
    : NEWLINE* exportItem (exportItem | NEWLINE)*
    ;

exportItem
    : moduleDeclarationKind identifier NEWLINE?
    ;

// `constant` and `model` are words of these items (`model` also starts a
// model block): the parser API gives them the types CONSTANT and MODEL where an
// item's kind stands, so they stay names everywhere else.
moduleDeclarationKind
    : TYPE
    | ENUM
    | SHAPE
    | SOURCE
    | TABLE
    | QUERY
    | DEF
    | RELATIONSHIP
    | CONSTANT
    | MODEL
    ;

// Pietto blocks use ':' plus NEWLINE/INDENT/DEDENT, never brace delimiters.
typeDefinition
    : TYPE identifier ASSIGN typeExpression NEWLINE
    | TYPE identifier ASSIGN typeExpression ENSURE expression NEWLINE
    | TYPE identifier ASSIGN typeExpression COLON NEWLINE NEWLINE* INDENT typeBody DEDENT
    ;

typeBody
    : (ensureClause | NEWLINE)+
    ;

ensureClause
    : ENSURE expression NEWLINE
    ;

typeExpression
    : typeReference nullabilityModifier?
    ;

typeReference
    : identifier typeArguments?
    ;

// Nullability syntax is explicit; absence of a modifier remains implicit.
nullabilityModifier
    : NULLABLE
    | PIPE NONE
    | NOT NULL
    ;

typeArguments
    : LPAREN (typeArgument (COMMA typeArgument)* COMMA?)? RPAREN
    ;

// Assignment is limited to declarations and named arguments, not expressions.
typeArgument
    : typeArgumentName ASSIGN expression
    | expression
    ;

typeArgumentName
    : identifier
    ;

// A list clause puts its items on the header line after ':' or in an indented
// block whose every line may itself be a comma list.  The optional block after
// a header line and a trailing comma are parsed only so the builder can reject
// them with a targeted message, and a header line without ':' only so the
// modern spelling admission can.
enumDefinition
    : ENUM identifier COLON NEWLINE NEWLINE* INDENT enumBody DEDENT
    | ENUM identifier COLON? enumLine (INDENT enumBody DEDENT)?
    ;

enumBody
    : (enumLine | NEWLINE)+
    ;

enumLine
    : identifier (COMMA identifier)* COMMA? NEWLINE
    ;

// Phase 1 parses any return TypeExpr; semantic analysis later requires Bool.
// Its body returns one expression, on the header line or in its block.
constraintDefinition
    : CONSTRAINT identifier LPAREN parameterList? RPAREN ARROW typeExpression COLON (NEWLINE NEWLINE* INDENT constraintBody DEDENT | RETURN expression NEWLINE)
    ;

parameterList
    : parameter (COMMA parameter)* COMMA?
    ;

parameter
    : fieldName COLON typeExpression
    ;

constraintBody
    : NEWLINE* RETURN? expression NEWLINE NEWLINE*
    ;

// A pure inline function returns one expression, on its header line or as the
// only statement of its block.
functionDefinition
    : DEF identifier LPAREN parameterList? RPAREN ARROW typeExpression COLON NEWLINE NEWLINE* INDENT functionBody DEDENT
    | DEF identifier LPAREN parameterList? RPAREN ARROW typeExpression COLON RETURN expression NEWLINE
    ;

functionBody
    : NEWLINE* RETURN expression NEWLINE NEWLINE*
    ;

// Derive signatures and bodies are parsed only; Phase 2 checks their semantics.
// The body returns one expression, on the header line or in its block.
deriveDefinition
    : DERIVE identifier LPAREN parameterList? RPAREN ARROW typeExpression COLON (NEWLINE NEWLINE* INDENT deriveBody DEDENT | RETURN expression NEWLINE)
    ;

deriveBody
    : NEWLINE* RETURN? expression NEWLINE NEWLINE*
    ;

// Phase 1 shapes preserve ordered items; their semantics come later.
shapeDefinition
    : SHAPE identifier COLON NEWLINE NEWLINE* INDENT shapeBody DEDENT
    ;

shapeBody
    : NEWLINE* shapeItem (shapeItem | NEWLINE)*
    ;

shapeItem
    : fieldDefinition
    | checkDefinition
    | uniqueDefinition
    | indexDefinition
    ;

fieldDefinition
    : fieldName COLON typeExpression fieldDeriveClause? fieldModifier* NEWLINE
    ;

// Field derive is parse-only and must precede annotations and ensure clauses.
fieldDeriveClause
    : DERIVE expression
    ;

// Field annotations and ensures are syntax-only until Phase 2 semantic checks.
fieldModifier
    : annotation
    | fieldEnsureClause
    ;

annotation
    : AT identifier
    ;

fieldEnsureClause
    : ENSURE expression
    ;

// Shape checks are named predicate clauses parsed only in Phase 1.
checkDefinition
    : CHECK identifier COLON predicateSuite
    | identifier ASSIGN CHECK LPAREN expression RPAREN NEWLINE
    ;

// Shape unique clauses record names and target fields only in Phase 1.
uniqueDefinition
    : UNIQUE identifier ON fieldName (COMMA fieldName)* NEWLINE
    | identifier ASSIGN UNIQUE LPAREN fieldName (COMMA fieldName)* RPAREN NEWLINE
    ;

// Shape index clauses are parse-only physical-design hints in Phase 1.
indexDefinition
    : INDEX identifier ON fieldName (COMMA fieldName)* (WHEN expression)? NEWLINE
    | identifier ASSIGN INDEX LPAREN fieldName (COMMA fieldName)* RPAREN (WHEN expression)? NEWLINE
    ;

// Source bindings retain connector expressions without validating or executing them.
sourceDefinition
    : SOURCE identifier (COLON identifier)? (IS | ASSIGN) expression NEWLINE
    ;

// Relations support from, optional where/group by, ordered select, optional
// satisfying/qualify, ordered order items, and limit.  Relation lets may precede
// a body; a body may also be a set operation or typed VALUES.
tableDefinition
    : TABLE identifier COLON NEWLINE NEWLINE* INDENT letRelationDefinition* (tableBody | setOperationBody | valuesBody) DEDENT
    ;

// Phase 1 queries reuse the minimal table body without execution semantics.
queryDefinition
    : QUERY queryHeader COLON NEWLINE NEWLINE* INDENT letRelationDefinition* (tableBody | setOperationBody | valuesBody) DEDENT
    ;

// Only an entry query header declares parameters.  The optional list ends this
// rule so a missing ':' keeps single-token recovery.
queryHeader
    : identifier (LPAREN parameterList RPAREN)?
    ;

// A relation let is one level deep; only its body may start with captures.
letRelationDefinition
    : LET identifier COLON NEWLINE NEWLINE* INDENT ((captureClause NEWLINE*)* (tableBody | setOperationBody | valuesBody) | recursiveBody) DEDENT
    ;

captureClause
    : CAPTURE identifier NEWLINE
    ;

// Typed VALUES rows are one per line; a header without ':' has zero rows.
valuesBody
    : VALUES LPAREN parameterList RPAREN (COLON NEWLINE NEWLINE* INDENT valuesRow (valuesRow | NEWLINE)* DEDENT | NEWLINE NEWLINE*)
    ;

valuesRow
    : expression (COMMA expression)* NEWLINE
    ;

// After FROM, the lets, WHEREs and JOINs come as one list of steps in source
// order, so one token decides each step (and `let name = window` a named
// window) and a WHERE is parsed as itself wherever it stands.  The parser API holds the steps to their order: before a
// JOIN any lets and WHEREs, after the last JOIN lets and then at most one
// WHERE, the relation's own; after a `let:` block only that WHERE.  A named
// window is one of the lets after the last JOIN; its old place after select is
// parsed only so that modern admission and migration can name it.  The builder
// admits only conjunctions of any/not-any in a WHERE before a JOIN.
tableBody
    : (queryLetDeclaration NEWLINE*)* fromClause NEWLINE* (relationStep NEWLINE*)* (letClause NEWLINE* (whereClause NEWLINE*)?)? (groupByClause NEWLINE*)? selectClause NEWLINE* (namedWindowDeclaration NEWLINE*)* (satisfyingClause NEWLINE*)? (qualifyClause NEWLINE*)? (orderByClause NEWLINE*)? (limitClause NEWLINE*)?
    ;

relationStep
    : queryLetDeclaration
    | namedWindowDeclaration
    | whereClause
    | joinClause
    ;

queryLetDeclaration
    : LET fieldName ASSIGN expression NEWLINE
    ;

// A FROM input is a relation name or a table function.
fromClause
    : FROM identifier (NEWLINE | callSuffix AS identifier NEWLINE)
    ;

// A JOIN may omit its block, or put one step on its header line; an omitted
// `from` binding or omitted VIA roles stay absent in the AST for inference.
joinClause
    : joinKind JOIN identifier AS identifier COLON NEWLINE NEWLINE* INDENT joinBody DEDENT
    | joinKind JOIN identifier AS identifier NEWLINE
    | joinKind JOIN identifier AS identifier COLON joinInlineStep
    | joinKind JOIN identifier (ON expression)? NEWLINE
    | ASOF joinKind JOIN identifier (ON expression)? NEWLINE
    ;

joinKind
    : INNER | LEFT | CROSS | RIGHT | FULL | SEMI | ANTI
    ;

joinInlineStep
    : FROM identifier NEWLINE
    | joinTraversalStep
    | joinOnClause
    ;

joinBody
    : NEWLINE* (FROM identifier NEWLINE NEWLINE*)? (joinTraversalStep NEWLINE*)* (joinOnClause NEWLINE*)?
    ;

joinTraversalStep
    : VIA identifier (COLON identifier ARROW identifier)? NEWLINE
    ;

joinOnClause
    : ON expression NEWLINE
    ;

setOperationBody
    : setOperationKind setQuantifier? COLON NEWLINE NEWLINE* INDENT setOperand (setOperand | NEWLINE)* DEDENT
    | setOperationKind setQuantifier? identifier (COMMA identifier)+ NEWLINE NEWLINE*
    ;

setOperationKind
    : UNION | INTERSECT | EXCEPT
    ;

setQuantifier
    : ALL | DISTINCT
    ;

setOperand
    : FROM identifier NEWLINE
    ;

letClause
    : LET COLON NEWLINE NEWLINE* INDENT letBody DEDENT
    | LET COLON letLine (INDENT letBody DEDENT)?
    ;

letBody
    : NEWLINE* letLine (letLine | NEWLINE)*
    ;

letLine
    : letBinding (COMMA letBinding)* COMMA? NEWLINE
    ;

letBinding
    : fieldName ASSIGN expression
    ;

whereClause
    : WHERE expression NEWLINE (INDENT predicateBody DEDENT)?
    | WHERE COLON predicateSuite
    ;

// A predicate clause holds one condition on its header line, or one condition
// per line of an indented block; the builder joins block lines with `and`,
// each line as one operand.  A line may not start with `and` or `or`.
predicateSuite
    : NEWLINE NEWLINE* INDENT predicateBody DEDENT
    | predicateLine (INDENT predicateBody DEDENT)?
    ;

predicateBody
    : NEWLINE* predicateLine (predicateLine | NEWLINE)*
    ;

predicateLine
    : expression NEWLINE
    | (AND | OR) expression NEWLINE
    ;

groupByClause
    : GROUP BY COLON NEWLINE NEWLINE* INDENT groupByBody DEDENT
    | GROUP BY COLON? groupByLine (INDENT groupByBody DEDENT)?
    ;

groupByBody
    : NEWLINE* groupByLine (groupByLine | NEWLINE)*
    ;

groupByLine
    : groupByItem (COMMA groupByItem)* COMMA? NEWLINE
    ;

groupByItem
    : dottedName
    | NUMBER
    | groupingSets
    ;

selectClause
    : SELECT DISTINCT? COLON NEWLINE NEWLINE* INDENT selectBody DEDENT
    | SELECT DISTINCT? COLON? selectLine (INDENT selectBody DEDENT)?
    ;

selectBody
    : NEWLINE* selectLine (selectLine | NEWLINE)*
    ;

// A window call whose window is a block ends its line, so it is an item alone on
// its line; the builder also rejects its block on a header line.  Any item may
// hold window calls written on one line (expressionWindow).
selectLine
    : selectWindowItem
    | selectItem (COMMA selectItem)* COMMA? NEWLINE
    ;

// Alias assignment is local to select items, never a general expression.
selectWindowItem
    : fieldName ASSIGN windowExpression
    ;

selectItem
    : fieldName ASSIGN COLLECT identifier
    | fieldName ASSIGN expression
    | expression
    ;

windowExpression
    : dottedName callSuffix nthValueDirection? nullTreatment? windowSpec
    ;

nthValueDirection
    : FROM (FIRST | LAST)
    ;

nullTreatment
    : (RESPECT | IGNORE) NULLS
    ;

// A window block holds compound clauses, so like a Python compound statement
// it never starts on its header line; that form is parsed only to be rejected.
windowSpec
    : WINDOW COLON NEWLINE NEWLINE* INDENT windowSpecBody DEDENT
    | WINDOW identifier COLON NEWLINE NEWLINE* INDENT windowSpecBody DEDENT
    | WINDOW identifier? COLON windowInlineClause
    ;

qualifyInlineWindowSpec
    : WINDOW COLON NEWLINE NEWLINE* INDENT windowSpecBody DEDENT
    | WINDOW LPAREN compactWindowSpec? RPAREN
    ;

namedWindowDeclaration
    : WINDOW identifier (ASSIGN identifier)? NEWLINE
    | WINDOW identifier (ASSIGN identifier)? COLON NEWLINE NEWLINE* INDENT windowSpecBody DEDENT
    | WINDOW identifier (ASSIGN identifier)? COLON windowInlineClause
    | LET identifier ASSIGN WINDOW identifier? LPAREN compactWindowSpec? RPAREN NEWLINE
    | LET identifier ASSIGN WINDOW identifier NEWLINE
    ;

compactWindowSpec
    : PARTITION BY expression (COMMA expression)* (ORDER BY orderItem (COMMA orderItem)*)? compactWindowFrame?
    | ORDER BY orderItem (COMMA orderItem)* compactWindowFrame?
    | compactWindowFrame
    ;

compactWindowFrame
    : (ROWS | RANGE | GROUPS) (BETWEEN frameBound AND frameBound | frameBound)
      (EXCLUDE (NO OTHERS | CURRENT ROW | GROUP | TIES))?
    ;

windowInlineClause
    : partitionByClause
    | orderByClause
    | windowFrameClause
    ;

windowSpecBody
    : NEWLINE* partitionByClause NEWLINE* (orderByClause NEWLINE*)? (windowFrameClause NEWLINE*)?
    | NEWLINE* orderByClause NEWLINE* (windowFrameClause NEWLINE*)?
    | NEWLINE* windowFrameClause NEWLINE*
    ;

partitionByClause
    : PARTITION BY COLON NEWLINE NEWLINE* INDENT windowPartitionBody DEDENT
    | PARTITION BY COLON? windowPartitionLine (INDENT windowPartitionBody DEDENT)?
    ;

windowPartitionBody
    : NEWLINE* windowPartitionLine (windowPartitionLine | NEWLINE)*
    ;

windowPartitionLine
    : windowPartitionItem (COMMA windowPartitionItem)* COMMA? NEWLINE
    ;

windowPartitionItem
    : expression
    ;

windowFrameClause
    : (ROWS | RANGE | GROUPS) (BETWEEN frameBound AND frameBound | frameBound)
      (EXCLUDE (NO OTHERS | CURRENT ROW | GROUP | TIES))? NEWLINE
    ;

frameBound
    : UNBOUNDED (PRECEDING | FOLLOWING)
    | CURRENT ROW
    | expression (PRECEDING | FOLLOWING)
    ;

satisfyingClause
    : (SATISFYING | HAVING) COLON predicateSuite
    | HAVING expression NEWLINE
    ;

// Like a `where:` block, a `qualify:` block holds one condition per line, which
// the builder joins with `and`; a line may not start with `and` or `or`.
qualifyClause
    : QUALIFY COLON NEWLINE NEWLINE* INDENT qualifyBody DEDENT
    | QUALIFY qualifyExpression NEWLINE
    ;

qualifyBody
    : NEWLINE* qualifyLine (qualifyLine | NEWLINE)*
    ;

qualifyLine
    : qualifyExpression NEWLINE
    | (AND | OR) qualifyExpression NEWLINE
    ;

qualifyExpression
    : qualifyConditionalExpression
    ;

qualifyConditionalExpression
    : qualifyOrExpression (IF qualifyOrExpression ELSE qualifyConditionalExpression)?
    ;

qualifyOrExpression
    : qualifyAndExpression (OR qualifyAndExpression)*
    ;

qualifyAndExpression
    : qualifyNotExpression (AND qualifyNotExpression)*
    ;

qualifyNotExpression
    : NOT qualifyNotExpression
    | qualifyComparisonExpression
    ;

qualifyComparisonExpression
    : qualifyAdditiveExpression (
        (comparisonOperator qualifyAdditiveExpression)+
        | BETWEEN qualifyAdditiveExpression AND qualifyAdditiveExpression
        | IS NOT? (NULL | NONE)
        | NOT? IN (LPAREN (qualifyExpression (COMMA qualifyExpression)* COMMA?)? RPAREN | identifier)
    )?
    ;

qualifyAdditiveExpression
    : qualifyMultiplicativeExpression ((PLUS | MINUS) qualifyMultiplicativeExpression)*
    ;

qualifyMultiplicativeExpression
    : qualifyUnaryExpression ((STAR | SLASH | PERCENT) qualifyUnaryExpression)*
    ;

qualifyUnaryExpression
    : (PLUS | MINUS) qualifyUnaryExpression
    | qualifyPrimaryExpression
    ;

qualifyPrimaryExpression
    : anyExpression
    | qualifyWindowExpression
    | literal
    | CAST LPAREN qualifyExpression AS typeExpression RPAREN
    | dottedName qualifyCallSuffix?
    | LPAREN qualifyExpression RPAREN
    | EXISTS identifier
    | SCALAR identifier DOT fieldName
    ;

qualifyWindowExpression
    : dottedName callSuffix nthValueDirection? nullTreatment? qualifyInlineWindowSpec
    ;

qualifyCallSuffix
    : LPAREN (qualifyExpression (COMMA qualifyExpression)* COMMA?)? RPAREN
    ;

orderByClause
    : ORDER BY COLON NEWLINE NEWLINE* INDENT orderByBody DEDENT
    | ORDER BY COLON? orderByLine (INDENT orderByBody DEDENT)?
    ;

orderByBody
    : NEWLINE* orderByLine (orderByLine | NEWLINE)*
    ;

orderByLine
    : orderItem (COMMA orderItem)* COMMA? NEWLINE
    ;

orderItem
    : expression (ASC | DESC)? (NULLS (FIRST | LAST))?
    ;

// Semantic analysis restricts the captured operand to a bounded static integer.
limitClause
    : LIMIT expression NEWLINE
    ;

// Conditional expressions are lowest precedence and right associative.  Precedence
// then rises through or, and, not, comparisons, arithmetic, unary, and primary.
expression
    : conditionalExpression
    ;

conditionalExpression
    : orExpression (IF orExpression ELSE conditionalExpression)?
    ;

orExpression
    : andExpression (OR andExpression)*
    ;

andExpression
    : notExpression (AND notExpression)*
    ;

notExpression
    : NOT notExpression
    | comparisonExpression
    ;

comparisonExpression
    : additiveExpression (
        (comparisonOperator additiveExpression)+
        | BETWEEN additiveExpression AND additiveExpression
        | IS NOT? (NULL | NONE)
        | NOT? IN (LPAREN (expression (COMMA expression)* COMMA?)? RPAREN | identifier)
    )?
    ;

comparisonOperator
    : EQ
    | NE
    | LT
    | LE
    | GT
    | GE
    | LIKE
    | NOT LIKE
    ;

additiveExpression
    : multiplicativeExpression ((PLUS | MINUS) multiplicativeExpression)*
    ;

multiplicativeExpression
    : unaryExpression ((STAR | SLASH | PERCENT) unaryExpression)*
    ;

unaryExpression
    : (PLUS | MINUS) unaryExpression
    | primaryExpression
    ;

primaryExpression
    : anyExpression
    | literal
    | CAST LPAREN expression AS typeExpression RPAREN
    | dottedName (callArguments expressionWindow?)?
    | LPAREN expression RPAREN
    | EXISTS identifier
    | SCALAR identifier DOT fieldName
    ;

// The window of a call in a select item, such as `amount / sum(amount) window()`.
// The builder admits it only there: every other expression, and the arguments
// of a call that has a window, refuse it.
expressionWindow
    : nthValueDirection? nullTreatment? WINDOW (identifier (LPAREN compactWindowSpec? RPAREN)? | LPAREN compactWindowSpec? RPAREN)
    ;

// ANY/FOR remain contextual identifiers outside this exact bounded form.
anyExpression
    : ANY LPAREN expression FOR fieldName IN identifier RPAREN
    ;

// The arguments of a call that a primary expression reads, as callSuffix
// writes them, or a generator as its only argument: one `for` and at most one
// `if`, whose test is an or-level expression, as in Python. A window call and
// a table function keep callSuffix, which takes no generator. ANTLR predicts
// a select line by reading a call's arguments to their end, one recursion per
// state it passes there, so what follows the first argument is one choice,
// not a choice that holds a loop: an argument nested in a call is as deep as
// callSuffix lets it be.  `by KEY` starts the keys of `total(m, by a, b)`; an
// argument that is an expression as written, such as `by - 1`, stays one.
callArguments
    : LPAREN (expression ((COMMA (ORDER BY orderItem (COMMA orderItem)* | expression | BY expression))+ COMMA? | COMMA | generatorTail)?)? RPAREN
    ;

generatorTail
    : FOR fieldName IN dottedName (IF orExpression)?
    ;

dottedName
    : namePart (DOT namePart)*
    ;

// A name read in an expression, or a declared field, output, let binding or
// parameter name, may also be a soft keyword: a declaration or clause word
// that cannot start or continue an expression where a name is read.  Operator,
// literal and modifier words (`and`, `or`, `not`, `null`, `true`, `false`,
// `between`, `like`, `nullable`) and `window` stay reserved.
namePart
    : identifier
    | softKeyword
    ;

fieldName
    : namePart
    ;

softKeyword
    : TYPE | ENUM | CONSTRAINT | DERIVE | SHAPE | CHECK | UNIQUE | ON | INDEX
    | WHEN | SOURCE | TABLE | FROM | WHERE | SELECT | QUERY | LIMIT | ENSURE
    | IS
    ;

// New language keywords remain valid in identifier positions for compatibility.
identifier
    : IDENTIFIER
    | IMPORT
    | EXPORT
    | AS
    | ORDER
    | BY
    | ASC
    | DESC
    | PARTITION
    | ROWS
    | RANGE
    | GROUPS
    | CURRENT
    | ROW
    | UNBOUNDED
    | COLLECT
    | PRECEDING
    | FOLLOWING
    | EXCLUDE
    | NO
    | OTHERS
    | TIES
    | FIRST
    | LAST
    | RESPECT
    | IGNORE
    | NULLS
    | GROUP
    | LET
    | SATISFYING
    | HAVING
    | QUALIFY
    | RELATIONSHIP
    | ENDPOINT
    | INNER
    | LEFT
    | JOIN
    | VIA
    | CROSS | RIGHT | FULL | SEMI | ANTI | ASOF
    | UNION | INTERSECT | EXCEPT | ALL | DISTINCT
    | IF | ELSE | IN | CAST
    | VALUES | EXISTS | CAPTURE | SCALAR
    | DEF | RETURN | ANY | FOR
    ;

callSuffix
    : LPAREN (expression (COMMA (ORDER BY orderItem (COMMA orderItem)* | expression))* COMMA?)? RPAREN
    ;

literal
    : NUMBER
    | STRING
    | TRUE
    | FALSE
    | NULL
    | NONE
    ;

// Contextual tokens preserve existing query identifiers. The parser API
// marks statement words only inside a top-level change block. A change
// never enters a table, query body, import or export.
changeDefinition
    : CHANGE identifier COLON NEWLINE NEWLINE* INDENT changeStatement (changeStatement | NEWLINE)* DEDENT
    ;

changeStatement
    : CREATE TABLE changeRelation COLON (identifier NEWLINE | NEWLINE NEWLINE* INDENT changeColumn (changeColumn | NEWLINE)* DEDENT)
    | ALTER TABLE changeRelation (ADD COLUMN changeColumn | RENAME COLUMN fieldName TO fieldName NEWLINE)
    | DROP TABLE changeRelation NEWLINE
    | INSERT INTO changeRelation COLON NEWLINE NEWLINE* INDENT changeAssignment (changeAssignment | NEWLINE)* DEDENT
    | UPDATE changeRelation COLON NEWLINE NEWLINE* INDENT SET changeAssignment (SET changeAssignment | NEWLINE)* changePredicate NEWLINE* DEDENT
    | DELETE FROM changeRelation COLON NEWLINE NEWLINE* INDENT changePredicate NEWLINE* DEDENT
    ;

changeRelation
    : fieldName (DOT fieldName)?
    ;

changeColumn
    : fieldName COLON typeExpression NEWLINE
    ;

changeAssignment
    : fieldName ASSIGN changeLiteral NEWLINE
    ;

changePredicate
    : WHERE fieldName (EQ changeLiteral | IS NOT? NONE) NEWLINE
    ;

changeLiteral
    : MINUS? NUMBER | STRING | TRUE | FALSE | NONE
    ;

// Explicit recursive graph steps are local to a relation let. The empty
// anchor or step marker must stand alone. Only ALL accepts a depth limit.
recursiveBody
    : RECURSIVE UNION setQuantifier (LIMIT NUMBER)? (AS identifier)? COLON NEWLINE NEWLINE* INDENT recursiveAnchor (NEWLINE* recursiveAnchor)* NEWLINE* recursiveStep (NEWLINE* recursiveStep)* NEWLINE* DEDENT
    ;

recursiveAnchor
    : ANCHOR recursiveVertex? NEWLINE
    ;

recursiveStep
    : STEP (recursiveVertex COMMA recursiveVertex)? NEWLINE
    ;

recursiveValue
    : MINUS? NUMBER | STRING | NONE | identifier DOT fieldName
    ;

// A data rule: a query body whose every row must make the `ensure` condition
// true; a false or unknown condition is a violation.  The body has no order,
// limit, qualify, set operation, VALUES or relation let; the builder refuses
// `select distinct`.  `check` starts no other top-level declaration.
checkRuleDefinition
    : CHECK identifier COLON NEWLINE NEWLINE* INDENT checkBody DEDENT
    ;

checkBody
    : (queryLetDeclaration NEWLINE*)* fromClause NEWLINE* (relationStep NEWLINE*)* (letClause NEWLINE* (whereClause NEWLINE*)?)? (groupByClause NEWLINE*)? (selectClause NEWLINE*)? (satisfyingClause NEWLINE*)? ENSURE expression NEWLINE NEWLINE*
    ;

// Paths, dimensions and measures of one relation.  The parser API gives
// `model` the type MODEL only on a top-level line `model NAME:`.  An item with
// `on` is a path; the expression of any other decides what it is, and `on`
// never continues an expression.
modelDefinition
    : MODEL identifier COLON NEWLINE NEWLINE* INDENT modelBody DEDENT
    ;

modelBody
    : NEWLINE* modelItem (modelItem | NEWLINE)*
    ;

modelItem
    : fieldName ASSIGN identifier ON expression NEWLINE
    | fieldName ASSIGN expression NEWLINE
    ;

// Several GROUP BYs in one: `rollup(a, b)`, `cube(a, b)` or
// `grouping sets((a, b), (a), ())`.  The parser API gives the four words their
// token types only where an item of a `group by` starts and a `(` follows, so
// each stays a name everywhere else.
groupingSets
    : (ROLLUP | CUBE) LPAREN dottedName (COMMA dottedName)* COMMA? RPAREN
    | GROUPING SETS LPAREN groupingSet (COMMA groupingSet)* COMMA? RPAREN
    ;

groupingSet
    : LPAREN (dottedName (COMMA dottedName)* COMMA?)? RPAREN
    | dottedName
    ;

// A tuple is a single graph key. Components are scalar and never nest.
recursiveVertex
    : recursiveValue
    | LPAREN recursiveValue COMMA recursiveValue (COMMA recursiveValue)* RPAREN
    ;

TYPE: 'type';
ENUM: 'enum';
CONSTRAINT: 'constraint';
DERIVE: 'derive';
SHAPE: 'shape';
CHECK: 'check';
UNIQUE: 'unique';
ON: 'on';
INDEX: 'index';
WHEN: 'when';
SOURCE: 'source';
TABLE: 'table';
FROM: 'from';
LET: 'let';
WHERE: 'where';
GROUP: 'group';
SELECT: 'select';
QUERY: 'query';
ORDER: 'order';
BY: 'by';
ASC: 'asc';
DESC: 'desc';
LIMIT: 'limit';
SATISFYING: 'satisfying';
HAVING: 'having';
QUALIFY: 'qualify';
RELATIONSHIP: 'relationship';
ENDPOINT: 'endpoint';
IMPORT: 'import';
EXPORT: 'export';
AS: 'as';
INNER: 'inner';
LEFT: 'left';
CROSS: 'cross';
RIGHT: 'right';
FULL: 'full';
SEMI: 'semi';
ANTI: 'anti';
ASOF: 'asof';
UNION: 'union';
INTERSECT: 'intersect';
EXCEPT: 'except';
ALL: 'all';
DISTINCT: 'distinct';
JOIN: 'join';
VIA: 'via';
WINDOW: 'window';
PARTITION: 'partition';
ROWS: 'rows';
RANGE: 'range';
GROUPS: 'groups';
CURRENT: 'current';
ROW: 'row';
UNBOUNDED: 'unbounded';
PRECEDING: 'preceding';
FOLLOWING: 'following';
EXCLUDE: 'exclude';
NO: 'no';
OTHERS: 'others';
TIES: 'ties';
FIRST: 'first';
LAST: 'last';
RESPECT: 'respect';
IGNORE: 'ignore';
NULLS: 'nulls';
ENSURE: 'ensure';
NULLABLE: 'nullable';
AND: 'and';
OR: 'or';
IS: 'is';
NOT: 'not';
NULL: 'null';
NONE: 'None';
BETWEEN: 'between';
LIKE: 'like';
IF: 'if';
ELSE: 'else';
IN: 'in';
CAST: 'cast';
VALUES: 'values';
EXISTS: 'exists';
ANY: 'any';
FOR: 'for';
CAPTURE: 'capture';
SCALAR: 'scalar';
COLLECT: 'collect';
DEF: 'def';
RETURN: 'return';
TRUE: 'true' | 'True';
FALSE: 'false' | 'False';

EQ: '==';
NE: '!=';
LE: '<=';
GE: '>=';
LT: '<';
GT: '>';
ASSIGN: '=';
ARROW: '->';
PLUS: '+';
MINUS: '-';
STAR: '*';
SLASH: '/';
PERCENT: '%';
PIPE: '|';
AT: '@';
LPAREN: '(';
RPAREN: ')';
COMMA: ',';
DOT: '.';
COLON: ':';
LBRACE: '{';
RBRACE: '}';

NUMBER
    : DIGIT ('_'? DIGIT)* ('.' DIGIT ('_'? DIGIT)*)?
    ;

STRING
    : '"' (ESCAPE_SEQUENCE | ~["\\\r\n])* '"'
    | '\'' (ESCAPE_SEQUENCE | ~['\\\r\n])* '\''
    ;

// A quote whose string reaches the end of its line; never a valid token, it
// lets the parser API report the literal itself instead of a lone quote.
UNTERMINATED_STRING
    : '"' (ESCAPE_SEQUENCE | ~["\\\r\n])*
    | '\'' (ESCAPE_SEQUENCE | ~['\\\r\n])*
    ;

IDENTIFIER
    : [a-zA-Z_] [a-zA-Z_0-9]*
    ;

NEWLINE
    : ('\r'? '\n' | '\r') [ \t]*
    ;

COMMENT
    : '#' ~[\r\n]* -> skip
    ;

WS
    : [ \t]+ -> skip
    ;

UNKNOWN
    : .
    ;

fragment DIGIT
    : [0-9]
    ;

fragment ESCAPE_SEQUENCE
    : '\\' ~[\r\n]
    ;
