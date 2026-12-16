; Project rewrite laws. See docs/phases/phase-93/route.md for the premises.
; Each rule has a satisfiable example, a negated theorem and two controls.
; Expected output per rule from z3 -smt2 tools/proofs/rewrite.smt2:
; sat unsat sat sat
(set-logic UF)

; R3. Pick two distinct occurrences of the input bag, including two
; copies of one row. Each field has a null flag and a non-null comparison
; class. A representative may be any equal field in the determinant class.
(declare-sort Field 0)
(declare-sort Determinant 0)
(declare-sort Value 0)
(declare-fun null-a (Field) Bool)
(declare-fun null-b (Field) Bool)
(declare-fun value-a (Field) Value)
(declare-fun value-b (Field) Value)
(declare-fun compared (Field) Bool)
(declare-fun in-key (Determinant) Bool)
(declare-fun representative (Determinant) Field)
(define-fun same ((f Field)) Bool
  (and (= (null-a f) (null-b f))
       (or (null-a f) (= (value-a f) (value-b f)))))
(define-fun strict () Bool
  (exists ((d Determinant)) (and (in-key d) (not (same (representative d))))))
(define-fun covered () Bool
  (forall ((d Determinant)) (=> (in-key d) (compared (representative d)))))
(define-fun collision () Bool
  (forall ((f Field)) (=> (compared f) (same f))))
(declare-const visible Field)
(push)
(assert (compared visible))
(push)
(assert strict)
(assert covered)
(check-sat) ; a covered key can distinguish the pair
(assert collision)
(check-sat) ; no collision
(pop)
(assert collision)
(push)
(assert strict)
(assert (not covered))
(check-sat) ; a key field was dropped
(pop)
(push)
(assert covered)
(assert (forall ((f Field)) (and (null-a f) (null-b f))))
(assert (exists ((d Determinant)) (in-key d)))
(check-sat) ; nullable UNIQUE allowing multiple NULLs
(pop)
(pop)

; R1. Ordinary equality is FALSE only between unequal non-null operands.
; NOT IN keeps the outer row exactly when every comparison is FALSE.
; The three guarded reads must denote the same stable right-hand bag.
(declare-sort Row 0)
(declare-fun present (Row) Bool)
(declare-fun is-null (Row) Bool)
(declare-fun val (Row) Value)
(declare-const x-null Bool)
(declare-const x Value)
(define-fun both-present ((r Row)) Bool (and (not x-null) (not (is-null r))))
(define-fun kept () Bool
  (forall ((r Row))
    (=> (present r) (and (both-present r) (distinct x (val r))))))
(define-fun nonempty () Bool (exists ((r Row)) (present r)))
(define-fun has-null () Bool (exists ((r Row)) (and (present r) (is-null r))))
(define-fun matches () Bool
  (exists ((r Row)) (and (present r) (both-present r) (= x (val r)))))
(define-fun outer-guard () Bool (or (not x-null) (not nonempty)))
(define-fun guarded () Bool (and outer-guard (not has-null) (not matches)))
(push)
(assert (and x-null (not nonempty) kept guarded))
(check-sat) ; an empty bag keeps even a NULL outer operand
(pop)
(push)
(assert (distinct kept guarded))
(check-sat) ; WHERE keeps the same occurrences
(pop)
(push)
(assert (distinct kept (and (not has-null) (not matches))))
(check-sat) ; missing outer guard
(pop)
(push)
(assert (distinct kept (and outer-guard (not matches))))
(check-sat) ; missing right-hand NULL guard
(pop)
