//! Canonical arithmetic expression trees, evaluation, ordering, and display.

use crate::fraction::{Fraction, FractionError};
use std::cmp::Ordering;
use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Op {
    Add,
    Subtract,
    Multiply,
    Divide,
}

#[derive(Clone, Debug)]
pub(crate) struct Expr {
    kind: ExprKind,
}

#[derive(Clone, Debug)]
enum ExprKind {
    Number(i64),
    Binary {
        op: Op,
        left: Box<Expr>,
        right: Box<Expr>,
    },
}

#[derive(Clone, Copy)]
enum Side {
    Left,
    Right,
}

impl Expr {
    pub(crate) fn number(value: i64) -> Self {
        Self {
            kind: ExprKind::Number(value),
        }
    }

    pub(crate) fn binary(op: Op, left: Self, right: Self) -> Self {
        if matches!(op, Op::Add | Op::Multiply) {
            let mut operands = Vec::new();
            Self::collect_associative_operands(op, left, &mut operands);
            Self::collect_associative_operands(op, right, &mut operands);
            operands.sort();

            let mut operands = operands.into_iter();
            let first = operands
                .next()
                .expect("a binary expression always has at least two operands");
            return operands.fold(first, |accumulator, operand| Self {
                kind: ExprKind::Binary {
                    op,
                    left: Box::new(accumulator),
                    right: Box::new(operand),
                },
            });
        }

        Self {
            kind: ExprKind::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            },
        }
    }

    pub(crate) fn calc(&self) -> Result<Fraction, FractionError> {
        match &self.kind {
            ExprKind::Number(value) => Ok(Fraction::from_integer(*value)),
            ExprKind::Binary { op, left, right } => {
                let left = left.calc()?;
                let right = right.calc()?;
                match op {
                    Op::Add => left.add(right),
                    Op::Subtract => left.subtract(right),
                    Op::Multiply => left.multiply(right),
                    Op::Divide => left.divide(right),
                }
            }
        }
    }

    /// Returns a canonical key for solution de-duplication.
    ///
    /// The key recursively normalizes additive terms and multiplicative factors
    /// while the original expression remains unchanged for display.
    pub(crate) fn solution_key(&self) -> Self {
        match &self.kind {
            ExprKind::Number(value) => Self::number(*value),
            ExprKind::Binary { op, left, right } => {
                let left = left.solution_key();
                let right = right.solution_key();

                match op {
                    Op::Add | Op::Subtract => Self::canonical_sum(*op, left, right),
                    Op::Multiply | Op::Divide => Self::canonical_product(*op, left, right),
                }
            }
        }
    }

    fn canonical_sum(op: Op, left: Self, right: Self) -> Self {
        let mut positive = Vec::new();
        let mut negative = Vec::new();
        Self::collect_additive_terms(left, false, &mut positive, &mut negative);
        Self::collect_additive_terms(right, op == Op::Subtract, &mut positive, &mut negative);
        positive.retain(|term| !term.is_zero());
        negative.retain(|term| !term.is_zero());
        positive.sort();
        negative.sort();

        let mut positive = positive.into_iter();
        let first = positive.next().unwrap_or_else(|| Self::number(0));
        let sum = positive.fold(first, |left, right| Self::binary(Op::Add, left, right));
        negative
            .into_iter()
            .fold(sum, |left, right| Self::binary(Op::Subtract, left, right))
    }

    fn collect_additive_terms(
        expression: Self,
        negate: bool,
        positive: &mut Vec<Self>,
        negative: &mut Vec<Self>,
    ) {
        match expression.kind {
            ExprKind::Binary {
                op: Op::Add,
                left,
                right,
            } => {
                Self::collect_additive_terms(*left, negate, positive, negative);
                Self::collect_additive_terms(*right, negate, positive, negative);
            }
            ExprKind::Binary {
                op: Op::Subtract,
                left,
                right,
            } => {
                Self::collect_additive_terms(*left, negate, positive, negative);
                Self::collect_additive_terms(*right, !negate, positive, negative);
            }
            kind if negate => negative.push(Self { kind }),
            kind => positive.push(Self { kind }),
        }
    }

    fn canonical_product(op: Op, left: Self, right: Self) -> Self {
        let mut numerator = Vec::new();
        let mut denominator = Vec::new();
        Self::collect_multiplicative_factors(left, false, &mut numerator, &mut denominator);
        Self::collect_multiplicative_factors(
            right,
            op == Op::Divide,
            &mut numerator,
            &mut denominator,
        );
        numerator.retain(|factor| !factor.is_one());
        denominator.retain(|factor| !factor.is_one());
        numerator.sort();
        denominator.sort();

        let numerator = Self::multiply_factors(numerator);
        if denominator.is_empty() {
            numerator
        } else {
            Self::binary(Op::Divide, numerator, Self::multiply_factors(denominator))
        }
    }

    fn collect_multiplicative_factors(
        expression: Self,
        invert: bool,
        numerator: &mut Vec<Self>,
        denominator: &mut Vec<Self>,
    ) {
        match expression.kind {
            ExprKind::Binary {
                op: Op::Multiply,
                left,
                right,
            } => {
                Self::collect_multiplicative_factors(*left, invert, numerator, denominator);
                Self::collect_multiplicative_factors(*right, invert, numerator, denominator);
            }
            ExprKind::Binary {
                op: Op::Divide,
                left,
                right,
            } => {
                Self::collect_multiplicative_factors(*left, invert, numerator, denominator);
                Self::collect_multiplicative_factors(*right, !invert, numerator, denominator);
            }
            kind if invert => denominator.push(Self { kind }),
            kind => numerator.push(Self { kind }),
        }
    }

    fn multiply_factors(factors: Vec<Self>) -> Self {
        let mut factors = factors.into_iter();
        let first = factors.next().unwrap_or_else(|| Self::number(1));
        factors.fold(first, |left, right| Self::binary(Op::Multiply, left, right))
    }

    fn is_one(&self) -> bool {
        matches!(self.kind, ExprKind::Number(1))
    }

    fn is_zero(&self) -> bool {
        matches!(self.kind, ExprKind::Number(0))
    }

    fn collect_associative_operands(op: Op, expression: Self, output: &mut Vec<Self>) {
        match expression.kind {
            ExprKind::Binary {
                op: child_op,
                left,
                right,
            } if child_op == op => {
                Self::collect_associative_operands(op, *left, output);
                Self::collect_associative_operands(op, *right, output);
            }
            kind => output.push(Self { kind }),
        }
    }

    fn precedence(&self) -> u8 {
        match &self.kind {
            ExprKind::Number(_) => 3,
            ExprKind::Binary {
                op: Op::Multiply | Op::Divide,
                ..
            } => 2,
            ExprKind::Binary { .. } => 1,
        }
    }

    fn operation(&self) -> Option<Op> {
        match &self.kind {
            ExprKind::Number(_) => None,
            ExprKind::Binary { op, .. } => Some(*op),
        }
    }

    fn needs_parentheses(&self, parent: Op, side: Side) -> bool {
        if matches!(&self.kind, ExprKind::Number(value) if *value < 0) {
            return true;
        }

        let parent_precedence = op_precedence(parent);
        let child_precedence = self.precedence();
        if child_precedence != parent_precedence {
            return child_precedence < parent_precedence;
        }

        let Some(child) = self.operation() else {
            return false;
        };
        matches!(
            (parent, side, child),
            (Op::Add, Side::Right, Op::Subtract)
                | (Op::Subtract, Side::Right, Op::Add | Op::Subtract)
                | (Op::Multiply, Side::Right, Op::Divide)
                | (Op::Divide, Side::Right, Op::Multiply | Op::Divide)
        )
    }

    fn fmt_child(
        child: &Self,
        parent: Op,
        side: Side,
        formatter: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        let parenthesize = child.needs_parentheses(parent, side);
        if parenthesize {
            formatter.write_str("(")?;
        }
        child.fmt_expression(formatter)?;
        if parenthesize {
            formatter.write_str(")")?;
        }
        Ok(())
    }

    fn fmt_expression(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            ExprKind::Number(value) => write!(formatter, "{value}"),
            ExprKind::Binary { op, left, right } => {
                Self::fmt_child(left, *op, Side::Left, formatter)?;
                write!(formatter, " {} ", op.symbol())?;
                Self::fmt_child(right, *op, Side::Right, formatter)
            }
        }
    }
}

impl Op {
    fn rank(self) -> u8 {
        match self {
            Self::Add => 0,
            Self::Subtract => 1,
            Self::Multiply => 2,
            Self::Divide => 3,
        }
    }

    fn symbol(self) -> char {
        match self {
            Self::Add => '+',
            Self::Subtract => '-',
            Self::Multiply => '*',
            Self::Divide => '/',
        }
    }
}

impl PartialEq for Expr {
    fn eq(&self, other: &Self) -> bool {
        match (&self.kind, &other.kind) {
            (ExprKind::Number(left), ExprKind::Number(right)) => left == right,
            (
                ExprKind::Binary {
                    op: left_op,
                    left: left_left,
                    right: left_right,
                },
                ExprKind::Binary {
                    op: right_op,
                    left: right_left,
                    right: right_right,
                },
            ) => left_op == right_op && left_left == right_left && left_right == right_right,
            _ => false,
        }
    }
}

impl Eq for Expr {}

impl PartialOrd for Expr {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Expr {
    fn cmp(&self, other: &Self) -> Ordering {
        match (&self.kind, &other.kind) {
            (ExprKind::Number(left), ExprKind::Number(right)) => left.cmp(right),
            (ExprKind::Number(_), ExprKind::Binary { .. }) => Ordering::Less,
            (ExprKind::Binary { .. }, ExprKind::Number(_)) => Ordering::Greater,
            (
                ExprKind::Binary {
                    op: left_op,
                    left: left_left,
                    right: left_right,
                },
                ExprKind::Binary {
                    op: right_op,
                    left: right_left,
                    right: right_right,
                },
            ) => left_op
                .rank()
                .cmp(&right_op.rank())
                .then_with(|| left_left.cmp(right_left))
                .then_with(|| left_right.cmp(right_right)),
        }
    }
}

impl fmt::Display for Expr {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fmt_expression(formatter)
    }
}

fn op_precedence(op: Op) -> u8 {
    match op {
        Op::Add | Op::Subtract => 1,
        Op::Multiply | Op::Divide => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(value: i64) -> Expr {
        Expr::number(value)
    }

    fn binary(op: Op, left: Expr, right: Expr) -> Expr {
        Expr::binary(op, left, right)
    }

    #[test]
    fn equality_applies_commutativity_and_associativity() {
        let left = binary(Op::Add, binary(Op::Add, number(1), number(2)), number(3));
        let right = binary(Op::Add, number(3), binary(Op::Add, number(2), number(1)));
        assert_eq!(left, right);

        let left = binary(
            Op::Multiply,
            number(3),
            binary(Op::Multiply, number(2), number(1)),
        );
        let right = binary(
            Op::Multiply,
            binary(Op::Multiply, number(1), number(3)),
            number(2),
        );
        assert_eq!(left, right);
    }

    #[test]
    fn equality_preserves_subtraction_and_division_direction() {
        assert_ne!(
            binary(Op::Subtract, number(1), number(2)),
            binary(Op::Subtract, number(2), number(1))
        );
        assert_ne!(
            binary(
                Op::Subtract,
                number(1),
                binary(Op::Subtract, number(2), number(3))
            ),
            binary(
                Op::Subtract,
                binary(Op::Subtract, number(1), number(2)),
                number(3)
            )
        );
        assert_ne!(
            binary(Op::Divide, number(1), number(2)),
            binary(Op::Divide, number(2), number(1))
        );
    }

    #[test]
    fn renders_only_parentheses_required_to_preserve_the_tree() {
        assert_eq!(
            binary(
                Op::Multiply,
                binary(Op::Add, number(1), number(2)),
                number(8)
            )
            .to_string(),
            "8 * (1 + 2)"
        );
        assert_eq!(
            binary(
                Op::Add,
                number(1),
                binary(Op::Multiply, number(2), number(3))
            )
            .to_string(),
            "1 + 2 * 3"
        );
        assert_eq!(
            binary(
                Op::Add,
                number(1),
                binary(Op::Subtract, number(2), number(3))
            )
            .to_string(),
            "1 + (2 - 3)"
        );
        assert_eq!(
            binary(
                Op::Divide,
                number(1),
                binary(Op::Multiply, number(2), number(3))
            )
            .to_string(),
            "1 / (2 * 3)"
        );
        assert_eq!(
            binary(
                Op::Multiply,
                number(1),
                binary(Op::Divide, number(2), number(3))
            )
            .to_string(),
            "1 * (2 / 3)"
        );
    }

    #[test]
    fn calculates_with_fractions_throughout() {
        let expression = binary(
            Op::Divide,
            number(8),
            binary(
                Op::Subtract,
                number(3),
                binary(Op::Divide, number(8), number(3)),
            ),
        );
        assert_eq!(expression.calc(), Ok(Fraction::from_integer(24)));
    }

    #[test]
    fn removes_multiplicative_identity_at_any_depth_for_deduplication() {
        let multiplied = binary(
            Op::Add,
            binary(Op::Multiply, number(1), number(2)),
            number(3),
        );
        let divided = binary(Op::Add, number(2), binary(Op::Divide, number(3), number(1)));
        let expected = binary(Op::Add, number(2), number(3));

        assert_eq!(multiplied.solution_key(), expected);
        assert_eq!(divided.solution_key(), expected);
        assert_ne!(multiplied, divided);

        let one_over_two = binary(Op::Divide, number(1), number(2));
        assert_eq!(one_over_two.solution_key(), one_over_two);
    }

    #[test]
    fn sorts_divisors_in_left_associated_chains_for_deduplication() {
        let divide_by_eight_then_nine = binary(
            Op::Divide,
            number(1),
            binary(
                Op::Divide,
                binary(Op::Divide, number(3), number(8)),
                number(9),
            ),
        );
        let divide_by_nine_then_eight = binary(
            Op::Divide,
            number(1),
            binary(
                Op::Divide,
                binary(Op::Divide, number(3), number(9)),
                number(8),
            ),
        );

        assert_ne!(divide_by_eight_then_nine, divide_by_nine_then_eight);
        assert_eq!(
            divide_by_eight_then_nine.solution_key(),
            divide_by_nine_then_eight.solution_key()
        );

        let right_associated = binary(
            Op::Divide,
            number(1),
            binary(
                Op::Divide,
                number(3),
                binary(Op::Divide, number(8), number(9)),
            ),
        );
        assert_ne!(
            divide_by_eight_then_nine.solution_key(),
            right_associated.solution_key()
        );
    }

    #[test]
    fn normalizes_mixed_addition_and_subtraction_chains() {
        let subtract_then_add = binary(
            Op::Add,
            binary(Op::Subtract, number(1), number(2)),
            number(3),
        );
        let add_then_subtract = binary(
            Op::Subtract,
            binary(Op::Add, number(1), number(3)),
            number(2),
        );
        assert_eq!(subtract_then_add.calc(), add_then_subtract.calc());
        assert_eq!(
            subtract_then_add.solution_key(),
            add_then_subtract.solution_key()
        );

        let different_sign = binary(
            Op::Subtract,
            number(1),
            binary(Op::Add, number(2), number(3)),
        );
        assert_ne!(
            subtract_then_add.solution_key(),
            different_sign.solution_key()
        );
    }

    #[test]
    fn normalizes_mixed_multiplication_and_division_chains() {
        let divide_then_multiply = binary(
            Op::Multiply,
            binary(Op::Divide, number(2), number(3)),
            number(4),
        );
        let multiply_then_divide = binary(
            Op::Divide,
            binary(Op::Multiply, number(2), number(4)),
            number(3),
        );
        assert_eq!(divide_then_multiply.calc(), multiply_then_divide.calc());
        assert_eq!(
            divide_then_multiply.solution_key(),
            multiply_then_divide.solution_key()
        );

        let reciprocal = binary(
            Op::Divide,
            number(2),
            binary(Op::Divide, number(3), number(4)),
        );
        assert_eq!(
            divide_then_multiply.solution_key(),
            reciprocal.solution_key()
        );
    }

    #[test]
    fn parenthesizes_negative_operands() {
        assert_eq!(number(-1).to_string(), "-1");
        assert_eq!(
            binary(Op::Subtract, number(-1), number(-2)).to_string(),
            "(-1) - (-2)"
        );
        assert_eq!(
            binary(Op::Divide, number(0), number(-3)).to_string(),
            "0 / (-3)"
        );
    }
}
