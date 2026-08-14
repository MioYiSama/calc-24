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
