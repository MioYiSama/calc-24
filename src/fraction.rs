//! Checked exact arithmetic over reduced fractions.

use std::error::Error;
use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Fraction {
    numerator: i128,
    denominator: i128,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FractionError {
    DivisionByZero,
    Overflow,
}

impl Fraction {
    pub(crate) const ZERO: Self = Self {
        numerator: 0,
        denominator: 1,
    };

    pub(crate) fn new(mut numerator: i128, mut denominator: i128) -> Result<Self, FractionError> {
        if denominator == 0 {
            return Err(FractionError::DivisionByZero);
        }

        if numerator == 0 {
            return Ok(Self::ZERO);
        }

        if denominator < 0 {
            denominator = denominator.checked_neg().ok_or(FractionError::Overflow)?;
            numerator = numerator.checked_neg().ok_or(FractionError::Overflow)?;
        }

        let divisor = gcd(numerator.unsigned_abs(), denominator as u128) as i128;
        Ok(Self {
            numerator: numerator / divisor,
            denominator: denominator / divisor,
        })
    }

    pub(crate) fn from_integer(value: i64) -> Self {
        Self {
            numerator: i128::from(value),
            denominator: 1,
        }
    }

    pub(crate) fn is_zero(self) -> bool {
        self.numerator == 0
    }

    pub(crate) fn add(self, other: Self) -> Result<Self, FractionError> {
        let left = self
            .numerator
            .checked_mul(other.denominator)
            .ok_or(FractionError::Overflow)?;
        let right = other
            .numerator
            .checked_mul(self.denominator)
            .ok_or(FractionError::Overflow)?;
        let numerator = left.checked_add(right).ok_or(FractionError::Overflow)?;
        let denominator = self
            .denominator
            .checked_mul(other.denominator)
            .ok_or(FractionError::Overflow)?;
        Self::new(numerator, denominator)
    }

    pub(crate) fn subtract(self, other: Self) -> Result<Self, FractionError> {
        let left = self
            .numerator
            .checked_mul(other.denominator)
            .ok_or(FractionError::Overflow)?;
        let right = other
            .numerator
            .checked_mul(self.denominator)
            .ok_or(FractionError::Overflow)?;
        let numerator = left.checked_sub(right).ok_or(FractionError::Overflow)?;
        let denominator = self
            .denominator
            .checked_mul(other.denominator)
            .ok_or(FractionError::Overflow)?;
        Self::new(numerator, denominator)
    }

    pub(crate) fn multiply(self, other: Self) -> Result<Self, FractionError> {
        let numerator = self
            .numerator
            .checked_mul(other.numerator)
            .ok_or(FractionError::Overflow)?;
        let denominator = self
            .denominator
            .checked_mul(other.denominator)
            .ok_or(FractionError::Overflow)?;
        Self::new(numerator, denominator)
    }

    pub(crate) fn divide(self, other: Self) -> Result<Self, FractionError> {
        if other.is_zero() {
            return Err(FractionError::DivisionByZero);
        }

        let numerator = self
            .numerator
            .checked_mul(other.denominator)
            .ok_or(FractionError::Overflow)?;
        let denominator = self
            .denominator
            .checked_mul(other.numerator)
            .ok_or(FractionError::Overflow)?;
        Self::new(numerator, denominator)
    }
}

impl fmt::Display for FractionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DivisionByZero => formatter.write_str("division by zero"),
            Self::Overflow => formatter.write_str("fraction arithmetic overflowed i128"),
        }
    }
}

impl Error for FractionError {}

fn gcd(mut left: u128, mut right: u128) -> u128 {
    while right != 0 {
        let remainder = left % right;
        left = right;
        right = remainder;
    }
    left
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_sign_and_reduces() {
        assert_eq!(Fraction::new(2, -4), Fraction::new(-1, 2));
        assert_eq!(Fraction::new(0, -99), Ok(Fraction::ZERO));
        assert_eq!(Fraction::new(0, i128::MIN), Ok(Fraction::ZERO));
    }

    #[test]
    fn performs_exact_arithmetic() {
        let half = Fraction::new(1, 2).unwrap();
        let third = Fraction::new(1, 3).unwrap();

        assert_eq!(half.add(third), Fraction::new(5, 6));
        assert_eq!(half.subtract(third), Fraction::new(1, 6));
        assert_eq!(half.multiply(third), Fraction::new(1, 6));
        assert_eq!(half.divide(third), Fraction::new(3, 2));
    }

    #[test]
    fn reports_invalid_and_overflowing_operations() {
        assert_eq!(Fraction::new(1, 0), Err(FractionError::DivisionByZero));
        assert_eq!(
            Fraction::from_integer(1).divide(Fraction::ZERO),
            Err(FractionError::DivisionByZero)
        );
        assert_eq!(
            Fraction::new(i128::MAX, 1)
                .unwrap()
                .add(Fraction::from_integer(1)),
            Err(FractionError::Overflow)
        );
    }
}
