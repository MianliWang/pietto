# Generated from grammar/Pietto.g4 by ANTLR 4.13.2
from antlr4 import *
if "." in __name__:
    from .PiettoParser import PiettoParser
else:
    from PiettoParser import PiettoParser

# This class defines a complete generic visitor for a parse tree produced by PiettoParser.

class PiettoVisitor(ParseTreeVisitor):

    # Visit a parse tree produced by PiettoParser#script.
    def visitScript(self, ctx:PiettoParser.ScriptContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#definition.
    def visitDefinition(self, ctx:PiettoParser.DefinitionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#constantDefinition.
    def visitConstantDefinition(self, ctx:PiettoParser.ConstantDefinitionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#relationshipDefinition.
    def visitRelationshipDefinition(self, ctx:PiettoParser.RelationshipDefinitionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#relationshipTemplate.
    def visitRelationshipTemplate(self, ctx:PiettoParser.RelationshipTemplateContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#relationshipParameter.
    def visitRelationshipParameter(self, ctx:PiettoParser.RelationshipParameterContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#relationshipBody.
    def visitRelationshipBody(self, ctx:PiettoParser.RelationshipBodyContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#relationshipEndpoint.
    def visitRelationshipEndpoint(self, ctx:PiettoParser.RelationshipEndpointContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#relationshipMatchClause.
    def visitRelationshipMatchClause(self, ctx:PiettoParser.RelationshipMatchClauseContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#moduleStatement.
    def visitModuleStatement(self, ctx:PiettoParser.ModuleStatementContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#importStatement.
    def visitImportStatement(self, ctx:PiettoParser.ImportStatementContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#importTarget.
    def visitImportTarget(self, ctx:PiettoParser.ImportTargetContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#importBody.
    def visitImportBody(self, ctx:PiettoParser.ImportBodyContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#importItem.
    def visitImportItem(self, ctx:PiettoParser.ImportItemContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#exportStatement.
    def visitExportStatement(self, ctx:PiettoParser.ExportStatementContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#exportBody.
    def visitExportBody(self, ctx:PiettoParser.ExportBodyContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#exportItem.
    def visitExportItem(self, ctx:PiettoParser.ExportItemContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#moduleDeclarationKind.
    def visitModuleDeclarationKind(self, ctx:PiettoParser.ModuleDeclarationKindContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#typeDefinition.
    def visitTypeDefinition(self, ctx:PiettoParser.TypeDefinitionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#typeBody.
    def visitTypeBody(self, ctx:PiettoParser.TypeBodyContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#ensureClause.
    def visitEnsureClause(self, ctx:PiettoParser.EnsureClauseContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#typeExpression.
    def visitTypeExpression(self, ctx:PiettoParser.TypeExpressionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#typeReference.
    def visitTypeReference(self, ctx:PiettoParser.TypeReferenceContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#nullabilityModifier.
    def visitNullabilityModifier(self, ctx:PiettoParser.NullabilityModifierContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#typeArguments.
    def visitTypeArguments(self, ctx:PiettoParser.TypeArgumentsContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#typeArgument.
    def visitTypeArgument(self, ctx:PiettoParser.TypeArgumentContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#typeArgumentName.
    def visitTypeArgumentName(self, ctx:PiettoParser.TypeArgumentNameContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#enumDefinition.
    def visitEnumDefinition(self, ctx:PiettoParser.EnumDefinitionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#enumBody.
    def visitEnumBody(self, ctx:PiettoParser.EnumBodyContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#enumLine.
    def visitEnumLine(self, ctx:PiettoParser.EnumLineContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#constraintDefinition.
    def visitConstraintDefinition(self, ctx:PiettoParser.ConstraintDefinitionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#parameterList.
    def visitParameterList(self, ctx:PiettoParser.ParameterListContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#parameter.
    def visitParameter(self, ctx:PiettoParser.ParameterContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#constraintBody.
    def visitConstraintBody(self, ctx:PiettoParser.ConstraintBodyContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#functionDefinition.
    def visitFunctionDefinition(self, ctx:PiettoParser.FunctionDefinitionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#functionBody.
    def visitFunctionBody(self, ctx:PiettoParser.FunctionBodyContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#deriveDefinition.
    def visitDeriveDefinition(self, ctx:PiettoParser.DeriveDefinitionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#deriveBody.
    def visitDeriveBody(self, ctx:PiettoParser.DeriveBodyContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#shapeDefinition.
    def visitShapeDefinition(self, ctx:PiettoParser.ShapeDefinitionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#shapeBody.
    def visitShapeBody(self, ctx:PiettoParser.ShapeBodyContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#shapeItem.
    def visitShapeItem(self, ctx:PiettoParser.ShapeItemContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#fieldDefinition.
    def visitFieldDefinition(self, ctx:PiettoParser.FieldDefinitionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#fieldDeriveClause.
    def visitFieldDeriveClause(self, ctx:PiettoParser.FieldDeriveClauseContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#fieldModifier.
    def visitFieldModifier(self, ctx:PiettoParser.FieldModifierContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#annotation.
    def visitAnnotation(self, ctx:PiettoParser.AnnotationContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#fieldEnsureClause.
    def visitFieldEnsureClause(self, ctx:PiettoParser.FieldEnsureClauseContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#checkDefinition.
    def visitCheckDefinition(self, ctx:PiettoParser.CheckDefinitionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#uniqueDefinition.
    def visitUniqueDefinition(self, ctx:PiettoParser.UniqueDefinitionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#indexDefinition.
    def visitIndexDefinition(self, ctx:PiettoParser.IndexDefinitionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#sourceDefinition.
    def visitSourceDefinition(self, ctx:PiettoParser.SourceDefinitionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#tableDefinition.
    def visitTableDefinition(self, ctx:PiettoParser.TableDefinitionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#queryDefinition.
    def visitQueryDefinition(self, ctx:PiettoParser.QueryDefinitionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#queryHeader.
    def visitQueryHeader(self, ctx:PiettoParser.QueryHeaderContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#letRelationDefinition.
    def visitLetRelationDefinition(self, ctx:PiettoParser.LetRelationDefinitionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#captureClause.
    def visitCaptureClause(self, ctx:PiettoParser.CaptureClauseContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#valuesBody.
    def visitValuesBody(self, ctx:PiettoParser.ValuesBodyContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#valuesRow.
    def visitValuesRow(self, ctx:PiettoParser.ValuesRowContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#tableBody.
    def visitTableBody(self, ctx:PiettoParser.TableBodyContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#relationStep.
    def visitRelationStep(self, ctx:PiettoParser.RelationStepContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#queryLetDeclaration.
    def visitQueryLetDeclaration(self, ctx:PiettoParser.QueryLetDeclarationContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#fromClause.
    def visitFromClause(self, ctx:PiettoParser.FromClauseContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#joinClause.
    def visitJoinClause(self, ctx:PiettoParser.JoinClauseContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#joinKind.
    def visitJoinKind(self, ctx:PiettoParser.JoinKindContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#joinInlineStep.
    def visitJoinInlineStep(self, ctx:PiettoParser.JoinInlineStepContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#joinBody.
    def visitJoinBody(self, ctx:PiettoParser.JoinBodyContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#joinTraversalStep.
    def visitJoinTraversalStep(self, ctx:PiettoParser.JoinTraversalStepContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#joinOnClause.
    def visitJoinOnClause(self, ctx:PiettoParser.JoinOnClauseContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#setOperationBody.
    def visitSetOperationBody(self, ctx:PiettoParser.SetOperationBodyContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#setOperationKind.
    def visitSetOperationKind(self, ctx:PiettoParser.SetOperationKindContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#setQuantifier.
    def visitSetQuantifier(self, ctx:PiettoParser.SetQuantifierContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#setOperand.
    def visitSetOperand(self, ctx:PiettoParser.SetOperandContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#letClause.
    def visitLetClause(self, ctx:PiettoParser.LetClauseContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#letBody.
    def visitLetBody(self, ctx:PiettoParser.LetBodyContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#letLine.
    def visitLetLine(self, ctx:PiettoParser.LetLineContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#letBinding.
    def visitLetBinding(self, ctx:PiettoParser.LetBindingContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#whereClause.
    def visitWhereClause(self, ctx:PiettoParser.WhereClauseContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#predicateSuite.
    def visitPredicateSuite(self, ctx:PiettoParser.PredicateSuiteContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#predicateBody.
    def visitPredicateBody(self, ctx:PiettoParser.PredicateBodyContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#predicateLine.
    def visitPredicateLine(self, ctx:PiettoParser.PredicateLineContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#groupByClause.
    def visitGroupByClause(self, ctx:PiettoParser.GroupByClauseContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#groupByBody.
    def visitGroupByBody(self, ctx:PiettoParser.GroupByBodyContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#groupByLine.
    def visitGroupByLine(self, ctx:PiettoParser.GroupByLineContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#groupByItem.
    def visitGroupByItem(self, ctx:PiettoParser.GroupByItemContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#selectClause.
    def visitSelectClause(self, ctx:PiettoParser.SelectClauseContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#selectBody.
    def visitSelectBody(self, ctx:PiettoParser.SelectBodyContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#selectLine.
    def visitSelectLine(self, ctx:PiettoParser.SelectLineContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#selectWindowItem.
    def visitSelectWindowItem(self, ctx:PiettoParser.SelectWindowItemContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#selectItem.
    def visitSelectItem(self, ctx:PiettoParser.SelectItemContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#windowExpression.
    def visitWindowExpression(self, ctx:PiettoParser.WindowExpressionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#nthValueDirection.
    def visitNthValueDirection(self, ctx:PiettoParser.NthValueDirectionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#nullTreatment.
    def visitNullTreatment(self, ctx:PiettoParser.NullTreatmentContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#windowSpec.
    def visitWindowSpec(self, ctx:PiettoParser.WindowSpecContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#qualifyInlineWindowSpec.
    def visitQualifyInlineWindowSpec(self, ctx:PiettoParser.QualifyInlineWindowSpecContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#namedWindowDeclaration.
    def visitNamedWindowDeclaration(self, ctx:PiettoParser.NamedWindowDeclarationContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#compactWindowSpec.
    def visitCompactWindowSpec(self, ctx:PiettoParser.CompactWindowSpecContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#compactWindowFrame.
    def visitCompactWindowFrame(self, ctx:PiettoParser.CompactWindowFrameContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#windowInlineClause.
    def visitWindowInlineClause(self, ctx:PiettoParser.WindowInlineClauseContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#windowSpecBody.
    def visitWindowSpecBody(self, ctx:PiettoParser.WindowSpecBodyContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#partitionByClause.
    def visitPartitionByClause(self, ctx:PiettoParser.PartitionByClauseContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#windowPartitionBody.
    def visitWindowPartitionBody(self, ctx:PiettoParser.WindowPartitionBodyContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#windowPartitionLine.
    def visitWindowPartitionLine(self, ctx:PiettoParser.WindowPartitionLineContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#windowPartitionItem.
    def visitWindowPartitionItem(self, ctx:PiettoParser.WindowPartitionItemContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#windowFrameClause.
    def visitWindowFrameClause(self, ctx:PiettoParser.WindowFrameClauseContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#frameBound.
    def visitFrameBound(self, ctx:PiettoParser.FrameBoundContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#satisfyingClause.
    def visitSatisfyingClause(self, ctx:PiettoParser.SatisfyingClauseContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#qualifyClause.
    def visitQualifyClause(self, ctx:PiettoParser.QualifyClauseContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#qualifyBody.
    def visitQualifyBody(self, ctx:PiettoParser.QualifyBodyContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#qualifyLine.
    def visitQualifyLine(self, ctx:PiettoParser.QualifyLineContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#qualifyExpression.
    def visitQualifyExpression(self, ctx:PiettoParser.QualifyExpressionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#qualifyConditionalExpression.
    def visitQualifyConditionalExpression(self, ctx:PiettoParser.QualifyConditionalExpressionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#qualifyOrExpression.
    def visitQualifyOrExpression(self, ctx:PiettoParser.QualifyOrExpressionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#qualifyAndExpression.
    def visitQualifyAndExpression(self, ctx:PiettoParser.QualifyAndExpressionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#qualifyNotExpression.
    def visitQualifyNotExpression(self, ctx:PiettoParser.QualifyNotExpressionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#qualifyComparisonExpression.
    def visitQualifyComparisonExpression(self, ctx:PiettoParser.QualifyComparisonExpressionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#qualifyAdditiveExpression.
    def visitQualifyAdditiveExpression(self, ctx:PiettoParser.QualifyAdditiveExpressionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#qualifyMultiplicativeExpression.
    def visitQualifyMultiplicativeExpression(self, ctx:PiettoParser.QualifyMultiplicativeExpressionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#qualifyUnaryExpression.
    def visitQualifyUnaryExpression(self, ctx:PiettoParser.QualifyUnaryExpressionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#qualifyPrimaryExpression.
    def visitQualifyPrimaryExpression(self, ctx:PiettoParser.QualifyPrimaryExpressionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#qualifyWindowExpression.
    def visitQualifyWindowExpression(self, ctx:PiettoParser.QualifyWindowExpressionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#qualifyCallSuffix.
    def visitQualifyCallSuffix(self, ctx:PiettoParser.QualifyCallSuffixContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#orderByClause.
    def visitOrderByClause(self, ctx:PiettoParser.OrderByClauseContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#orderByBody.
    def visitOrderByBody(self, ctx:PiettoParser.OrderByBodyContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#orderByLine.
    def visitOrderByLine(self, ctx:PiettoParser.OrderByLineContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#orderItem.
    def visitOrderItem(self, ctx:PiettoParser.OrderItemContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#limitClause.
    def visitLimitClause(self, ctx:PiettoParser.LimitClauseContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#expression.
    def visitExpression(self, ctx:PiettoParser.ExpressionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#conditionalExpression.
    def visitConditionalExpression(self, ctx:PiettoParser.ConditionalExpressionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#orExpression.
    def visitOrExpression(self, ctx:PiettoParser.OrExpressionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#andExpression.
    def visitAndExpression(self, ctx:PiettoParser.AndExpressionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#notExpression.
    def visitNotExpression(self, ctx:PiettoParser.NotExpressionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#comparisonExpression.
    def visitComparisonExpression(self, ctx:PiettoParser.ComparisonExpressionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#comparisonOperator.
    def visitComparisonOperator(self, ctx:PiettoParser.ComparisonOperatorContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#additiveExpression.
    def visitAdditiveExpression(self, ctx:PiettoParser.AdditiveExpressionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#multiplicativeExpression.
    def visitMultiplicativeExpression(self, ctx:PiettoParser.MultiplicativeExpressionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#unaryExpression.
    def visitUnaryExpression(self, ctx:PiettoParser.UnaryExpressionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#primaryExpression.
    def visitPrimaryExpression(self, ctx:PiettoParser.PrimaryExpressionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#expressionWindow.
    def visitExpressionWindow(self, ctx:PiettoParser.ExpressionWindowContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#anyExpression.
    def visitAnyExpression(self, ctx:PiettoParser.AnyExpressionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#callArguments.
    def visitCallArguments(self, ctx:PiettoParser.CallArgumentsContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#generatorTail.
    def visitGeneratorTail(self, ctx:PiettoParser.GeneratorTailContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#dottedName.
    def visitDottedName(self, ctx:PiettoParser.DottedNameContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#namePart.
    def visitNamePart(self, ctx:PiettoParser.NamePartContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#fieldName.
    def visitFieldName(self, ctx:PiettoParser.FieldNameContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#softKeyword.
    def visitSoftKeyword(self, ctx:PiettoParser.SoftKeywordContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#identifier.
    def visitIdentifier(self, ctx:PiettoParser.IdentifierContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#callSuffix.
    def visitCallSuffix(self, ctx:PiettoParser.CallSuffixContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#literal.
    def visitLiteral(self, ctx:PiettoParser.LiteralContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#changeDefinition.
    def visitChangeDefinition(self, ctx:PiettoParser.ChangeDefinitionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#changeStatement.
    def visitChangeStatement(self, ctx:PiettoParser.ChangeStatementContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#changeRelation.
    def visitChangeRelation(self, ctx:PiettoParser.ChangeRelationContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#changeColumn.
    def visitChangeColumn(self, ctx:PiettoParser.ChangeColumnContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#changeAssignment.
    def visitChangeAssignment(self, ctx:PiettoParser.ChangeAssignmentContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#changePredicate.
    def visitChangePredicate(self, ctx:PiettoParser.ChangePredicateContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#changeLiteral.
    def visitChangeLiteral(self, ctx:PiettoParser.ChangeLiteralContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#recursiveBody.
    def visitRecursiveBody(self, ctx:PiettoParser.RecursiveBodyContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#recursiveAnchor.
    def visitRecursiveAnchor(self, ctx:PiettoParser.RecursiveAnchorContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#recursiveStep.
    def visitRecursiveStep(self, ctx:PiettoParser.RecursiveStepContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#recursiveValue.
    def visitRecursiveValue(self, ctx:PiettoParser.RecursiveValueContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#checkRuleDefinition.
    def visitCheckRuleDefinition(self, ctx:PiettoParser.CheckRuleDefinitionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#checkBody.
    def visitCheckBody(self, ctx:PiettoParser.CheckBodyContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#modelDefinition.
    def visitModelDefinition(self, ctx:PiettoParser.ModelDefinitionContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#modelBody.
    def visitModelBody(self, ctx:PiettoParser.ModelBodyContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#modelItem.
    def visitModelItem(self, ctx:PiettoParser.ModelItemContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#groupingSets.
    def visitGroupingSets(self, ctx:PiettoParser.GroupingSetsContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#groupingSet.
    def visitGroupingSet(self, ctx:PiettoParser.GroupingSetContext):
        return self.visitChildren(ctx)


    # Visit a parse tree produced by PiettoParser#recursiveVertex.
    def visitRecursiveVertex(self, ctx:PiettoParser.RecursiveVertexContext):
        return self.visitChildren(ctx)



del PiettoParser