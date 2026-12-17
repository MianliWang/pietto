//! Grammar for change blocks and recursive relation lets. Contextual token
//! marking takes place after indentation, before grammar prediction.
use super::*;

impl P<'_> {
    pub(super) fn change_definition(&mut self) -> R {
        self.rule(|p| {
            p.enter(RULE_changeDefinition);
            p.expect(CHANGE)?;
            p.identifier()?;
            p.expect(COLON)?;
            p.block_open()?;
            loop {
                p.change_statement()?;
                p.newlines();
                if !p.is_in(TS::of(&[CREATE, ALTER, DROP, INSERT, UPDATE, DELETE])) {
                    break;
                }
            }
            p.expect(DEDENT)?;
            p.exit()?;
            Ok(())
        })
    }

    fn change_statement(&mut self) -> R {
        self.rule(|p| {
            p.enter(RULE_changeStatement);
            let verb = p.la(1);
            match verb {
                CREATE | ALTER | DROP => {
                    p.tok();
                    p.expect(TABLE)?;
                }
                INSERT => {
                    p.tok();
                    p.expect(INTO)?;
                }
                UPDATE => p.tok(),
                DELETE => {
                    p.tok();
                    p.expect(FROM)?;
                }
                _ => {
                    return p
                        .no_viable_here(TS::of(&[CREATE, ALTER, DROP, INSERT, UPDATE, DELETE]));
                }
            }
            p.enter(RULE_changeRelation);
            p.field_name()?;
            if p.is(DOT) {
                p.tok();
                p.field_name()?;
            }
            p.exit()?;
            match verb {
                DROP => p.expect(NEWLINE)?,
                ALTER => {
                    if p.is(ADD) {
                        p.tok();
                        p.expect(COLUMN)?;
                        p.change_column()?;
                    } else {
                        p.expect(RENAME)?;
                        p.expect(COLUMN)?;
                        p.field_name()?;
                        p.expect(TO)?;
                        p.field_name()?;
                        p.expect(NEWLINE)?;
                    }
                }
                _ => {
                    p.expect(COLON)?;
                    if verb == CREATE && p.is_in(IDENT) {
                        p.identifier()?;
                        p.expect(NEWLINE)?;
                    } else {
                        p.block_open()?;
                        if verb == CREATE {
                            loop {
                                p.change_column()?;
                                p.newlines();
                                if !p.is_in(NAME) {
                                    break;
                                }
                            }
                        }
                        if matches!(verb, INSERT | UPDATE) {
                            loop {
                                if verb == UPDATE {
                                    p.expect(SET)?;
                                }
                                p.enter(RULE_changeAssignment);
                                p.field_name()?;
                                p.expect(ASSIGN)?;
                                p.change_literal()?;
                                p.expect(NEWLINE)?;
                                p.exit()?;
                                p.newlines();
                                if !p.is_in(if verb == UPDATE { TS::of(&[SET]) } else { NAME }) {
                                    break;
                                }
                            }
                        }
                        if matches!(verb, UPDATE | DELETE) {
                            p.enter(RULE_changePredicate);
                            p.expect(WHERE)?;
                            p.field_name()?;
                            if p.is(EQ) {
                                p.tok();
                                p.change_literal()?;
                            } else {
                                p.expect(IS)?;
                                if p.is(NOT) {
                                    p.tok();
                                }
                                p.expect(NONE)?;
                            }
                            p.expect(NEWLINE)?;
                            p.exit()?;
                            p.newlines();
                        }
                        p.expect(DEDENT)?;
                    }
                }
            }
            p.exit()?;
            Ok(())
        })
    }

    fn change_column(&mut self) -> R {
        self.enter(RULE_changeColumn);
        self.field_name()?;
        self.expect(COLON)?;
        self.type_expression()?;
        self.expect(NEWLINE)?;
        self.exit()?;
        Ok(())
    }

    fn change_literal(&mut self) -> R {
        self.enter(RULE_changeLiteral);
        if self.is(MINUS) {
            self.tok();
            self.expect(NUMBER)?;
        } else {
            self.expect_in(TS::of(&[NUMBER, STRING, TRUE, FALSE, NONE]))?;
        }
        self.exit()?;
        Ok(())
    }

    pub(super) fn recursive_body(&mut self) -> R {
        self.rule(|p| {
            p.enter(RULE_recursiveBody);
            p.expect(RECURSIVE)?;
            p.expect(UNION)?;
            p.enter(RULE_setQuantifier);
            p.expect_in(TS::of(&[ALL, DISTINCT]))?;
            p.exit()?;
            if p.is(LIMIT) {
                p.tok();
                p.expect(NUMBER)?;
            }
            p.expect(COLON)?;
            p.block_open()?;
            for (word, rule) in [(ANCHOR, RULE_recursiveAnchor), (STEP, RULE_recursiveStep)] {
                loop {
                    p.enter(rule);
                    p.expect(word)?;
                    if !p.is(NEWLINE) {
                        p.recursive_value()?;
                        if word == STEP {
                            p.expect(COMMA)?;
                            p.recursive_value()?;
                        }
                    }
                    p.expect(NEWLINE)?;
                    p.exit()?;
                    p.newlines();
                    if !p.is(word) {
                        break;
                    }
                }
            }
            p.expect(DEDENT)?;
            p.exit()?;
            Ok(())
        })
    }

    fn recursive_value(&mut self) -> R {
        self.enter(RULE_recursiveValue);
        if self.is_in(IDENT) {
            self.identifier()?;
            self.expect(DOT)?;
            self.field_name()?;
        } else if self.is(NONE) {
            self.tok();
        } else {
            if self.is(MINUS) {
                self.tok();
            }
            self.expect(NUMBER)?;
        }
        self.exit()?;
        Ok(())
    }
}
