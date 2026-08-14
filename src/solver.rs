//! Lazy source-number enumeration and exhaustive expression search.

use crate::expression::{Expr, Op};
use crate::fraction::{Fraction, FractionError};
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) struct SourceCombinations {
    current: Option<Vec<i64>>,
    maximum: i64,
    repeat: bool,
    total_count: Option<u64>,
}

pub(crate) fn source_combinations(
    minimum: i64,
    maximum: i64,
    count: usize,
    repeat: bool,
) -> Result<SourceCombinations, String> {
    if count == 0 {
        return Err("--count must be at least 1".to_owned());
    }
    if minimum > maximum {
        return Err("--min must be less than or equal to --max".to_owned());
    }

    let range_size = i128::from(maximum) - i128::from(minimum) + 1;
    let range_size = usize::try_from(range_size)
        .map_err(|_| "the selected range is too large for this platform".to_owned())?;
    if !repeat && count > range_size {
        return Err(format!(
            "--count ({count}) exceeds the range size ({range_size}) without --repeat"
        ));
    }

    let mut initial = Vec::new();
    initial
        .try_reserve_exact(count)
        .map_err(|_| "--count is too large for this platform".to_owned())?;
    if repeat {
        initial.resize(count, minimum);
    } else {
        for offset in 0..count {
            let offset = i128::try_from(offset).expect("usize fits in i128");
            let value = i128::from(minimum) + offset;
            initial.push(
                i64::try_from(value)
                    .expect("validated source combination values always fit in i64"),
            );
        }
    }

    Ok(SourceCombinations {
        current: Some(initial),
        maximum,
        repeat,
        total_count: combination_count(range_size, count, repeat),
    })
}

impl SourceCombinations {
    pub(crate) fn total_count(&self) -> Option<u64> {
        self.total_count
    }

    fn advance(&mut self) {
        let current = self
            .current
            .as_mut()
            .expect("advance is only called while a combination exists");
        for index in (0..current.len()).rev() {
            let remaining = current.len() - index - 1;
            let upper_bound = if self.repeat {
                i128::from(self.maximum)
            } else {
                i128::from(self.maximum) - i128::try_from(remaining).expect("usize fits in i128")
            };
            if i128::from(current[index]) >= upper_bound {
                continue;
            }

            current[index] += 1;
            let next_value = current[index];
            for (suffix_offset, value) in current[index + 1..].iter_mut().enumerate() {
                *value = if self.repeat {
                    next_value
                } else {
                    let offset = i128::try_from(suffix_offset + 1).expect("usize fits in i128");
                    i64::try_from(i128::from(next_value) + offset)
                        .expect("combination values never exceed the validated maximum")
                };
            }
            return;
        }
        self.current = None;
    }
}

fn combination_count(range_size: usize, count: usize, repeat: bool) -> Option<u64> {
    let source_count = u128::try_from(range_size).ok()?;
    let selection_count = u128::try_from(count).ok()?;
    let population = if repeat {
        source_count.checked_add(selection_count)?.checked_sub(1)?
    } else {
        source_count
    };
    let selections = selection_count.min(population.checked_sub(selection_count)?);
    let mut result = 1_u128;
    let mut index = 1_u128;

    while index <= selections {
        result = result.checked_mul(population - selections + index)? / index;
        if result > u128::from(u64::MAX) {
            return None;
        }
        index += 1;
    }
    u64::try_from(result).ok()
}

impl Iterator for SourceCombinations {
    type Item = Vec<i64>;

    fn next(&mut self) -> Option<Self::Item> {
        let output = self.current.clone()?;
        self.advance();
        Some(output)
    }
}

pub(crate) fn solve(numbers: &[i64], target: Fraction) -> Result<BTreeSet<Expr>, FractionError> {
    let expressions = generate_expressions(numbers)?;
    let mut unique = BTreeMap::new();

    for expression in expressions {
        if expression.calc()? == target {
            let key = expression.solution_key();
            match unique.entry(key) {
                Entry::Vacant(entry) => {
                    entry.insert(expression);
                }
                Entry::Occupied(mut entry)
                    if representative_rank(&expression) < representative_rank(entry.get()) =>
                {
                    entry.insert(expression);
                }
                Entry::Occupied(_) => {}
            }
        }
    }

    Ok(unique.into_values().collect())
}

fn representative_rank(expression: &Expr) -> (usize, String) {
    let text = expression.to_string();
    (text.len(), text)
}

fn generate_expressions(numbers: &[i64]) -> Result<BTreeSet<Expr>, FractionError> {
    let mut initial: Vec<Expr> = numbers.iter().copied().map(Expr::number).collect();
    initial.sort();

    let mut visited = BTreeSet::new();
    let mut completed = BTreeSet::new();
    search(initial, &mut visited, &mut completed)?;
    Ok(completed)
}

fn search(
    state: Vec<Expr>,
    visited: &mut BTreeSet<Vec<Expr>>,
    completed: &mut BTreeSet<Expr>,
) -> Result<(), FractionError> {
    if !visited.insert(state.clone()) {
        return Ok(());
    }
    if state.len() == 1 {
        completed.insert(
            state
                .into_iter()
                .next()
                .expect("state contains one expression"),
        );
        return Ok(());
    }

    for left_index in 0..state.len() - 1 {
        for right_index in left_index + 1..state.len() {
            let left = state[left_index].clone();
            let right = state[right_index].clone();
            let left_value = left.calc()?;
            let right_value = right.calc()?;

            let mut candidates = BTreeSet::new();
            candidates.insert(Expr::binary(Op::Add, left.clone(), right.clone()));
            candidates.insert(Expr::binary(Op::Multiply, left.clone(), right.clone()));
            candidates.insert(Expr::binary(Op::Subtract, left.clone(), right.clone()));
            candidates.insert(Expr::binary(Op::Subtract, right.clone(), left.clone()));
            if !right_value.is_zero() {
                candidates.insert(Expr::binary(Op::Divide, left.clone(), right.clone()));
            }
            if !left_value.is_zero() {
                candidates.insert(Expr::binary(Op::Divide, right, left));
            }

            for candidate in candidates {
                candidate.calc()?;
                let mut next = Vec::with_capacity(state.len() - 1);
                for (index, expression) in state.iter().enumerate() {
                    if index != left_index && index != right_index {
                        next.push(expression.clone());
                    }
                }
                next.push(candidate);
                next.sort();
                search(next, visited, completed)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use itertools::Itertools;

    #[test]
    fn enumerates_source_numbers_in_lexicographic_order() {
        let without_repeat: Vec<_> = source_combinations(1, 4, 2, false).unwrap().collect();
        assert_eq!(without_repeat.len(), 6);
        assert_eq!(without_repeat.first(), Some(&vec![1, 2]));
        assert_eq!(without_repeat.last(), Some(&vec![3, 4]));

        let with_repeat: Vec<_> = source_combinations(1, 4, 2, true).unwrap().collect();
        assert_eq!(with_repeat.len(), 10);
        assert_eq!(with_repeat.first(), Some(&vec![1, 1]));
        assert_eq!(with_repeat.last(), Some(&vec![4, 4]));
    }

    #[test]
    fn does_not_materialize_a_large_source_range() {
        let mut combinations = source_combinations(0, 1_000_000_000, 2, false).unwrap();
        assert_eq!(combinations.next(), Some(vec![0, 1]));
        assert_eq!(combinations.next(), Some(vec![0, 2]));
    }

    #[test]
    fn validates_source_number_options() {
        assert!(source_combinations(1, 3, 0, false).is_err());
        assert!(source_combinations(3, 1, 2, false).is_err());
        assert!(source_combinations(1, 3, 4, false).is_err());
        assert_eq!(source_combinations(1, 3, 4, true).unwrap().count(), 15);
    }

    #[test]
    fn reports_total_combination_count_when_it_fits() {
        assert_eq!(
            source_combinations(1, 10, 4, false).unwrap().total_count(),
            Some(210)
        );
        assert_eq!(
            source_combinations(1, 3, 4, true).unwrap().total_count(),
            Some(15)
        );
        assert_eq!(
            source_combinations(0, 1_000_000_000, 4, false)
                .unwrap()
                .total_count(),
            None
        );
    }

    #[test]
    fn finds_known_solutions_and_no_solution_cases() {
        let target = Fraction::from_integer(24);
        let simple = solve(&[1, 2, 3, 4], target).unwrap();
        assert!(simple.iter().any(|expression| {
            expression.to_string() == "1 * 2 * 3 * 4" && expression.calc() == Ok(target)
        }));

        let fractional = solve(&[3, 3, 8, 8], target).unwrap();
        assert!(
            fractional
                .iter()
                .any(|expression| expression.to_string() == "8 / (3 - 8 / 3)")
        );

        assert!(solve(&[1, 1, 1, 1], target).unwrap().is_empty());
    }

    #[test]
    fn every_solution_is_exact_and_has_unique_text() {
        let target = Fraction::from_integer(24);
        let solutions = solve(&[2, 3, 4, 5], target).unwrap();
        let text: BTreeSet<String> = solutions.iter().map(ToString::to_string).collect();
        let keys: BTreeSet<Expr> = solutions.iter().map(Expr::solution_key).collect();

        assert_eq!(text.len(), solutions.len());
        assert_eq!(keys.len(), solutions.len());
        assert!(
            solutions
                .iter()
                .all(|expression| expression.calc() == Ok(target))
        );
    }

    #[test]
    fn treats_multiply_and_divide_by_one_as_one_solution_at_any_position() {
        let target = Fraction::from_integer(24);
        let identity_free_product = Expr::binary(Op::Multiply, Expr::number(4), Expr::number(6));
        let raw_matching_count = generate_expressions(&[1, 4, 6])
            .unwrap()
            .into_iter()
            .filter(|expression| expression.calc() == Ok(target))
            .filter(|expression| expression.solution_key() == identity_free_product)
            .count();
        assert!(raw_matching_count > 1);

        let solutions = solve(&[1, 4, 6], target).unwrap();
        let matching_class: Vec<_> = solutions
            .iter()
            .filter(|expression| expression.solution_key() == identity_free_product)
            .collect();

        assert_eq!(matching_class.len(), 1);
        assert_eq!(matching_class[0].calc(), Ok(target));
    }

    #[test]
    fn deduplicates_permuted_divisors_in_left_associated_chains() {
        let target = Fraction::from_integer(24);
        let first = Expr::binary(
            Op::Divide,
            Expr::number(1),
            Expr::binary(
                Op::Divide,
                Expr::binary(Op::Divide, Expr::number(3), Expr::number(8)),
                Expr::number(9),
            ),
        );
        let key = first.solution_key();
        let raw_matching_count = generate_expressions(&[1, 3, 8, 9])
            .unwrap()
            .into_iter()
            .filter(|expression| expression.calc() == Ok(target))
            .filter(|expression| expression.solution_key() == key)
            .count();
        assert!(raw_matching_count > 1);

        let matching_count = solve(&[1, 3, 8, 9], target)
            .unwrap()
            .into_iter()
            .filter(|expression| expression.solution_key() == key)
            .count();
        assert_eq!(matching_count, 1);
    }

    #[test]
    fn pair_reduction_matches_independent_tree_shape_oracle() {
        let numbers = [1, 2, 3, 4];
        let actual = generate_expressions(&numbers).unwrap();
        assert!(
            actual
                .iter()
                .all(|expression| expression.calc() == expression.solution_key().calc())
        );
        let mut expected = BTreeSet::new();
        for permutation in numbers.into_iter().permutations(numbers.len()).unique() {
            expected.extend(ordered_tree_oracle(&permutation).unwrap());
        }
        assert_eq!(actual, expected);
    }

    fn ordered_tree_oracle(numbers: &[i64]) -> Result<BTreeSet<Expr>, FractionError> {
        if let [number] = numbers {
            return Ok(BTreeSet::from([Expr::number(*number)]));
        }

        let mut output = BTreeSet::new();
        for split in 1..numbers.len() {
            let left_expressions = ordered_tree_oracle(&numbers[..split])?;
            let right_expressions = ordered_tree_oracle(&numbers[split..])?;
            for left in &left_expressions {
                for right in &right_expressions {
                    for op in [Op::Add, Op::Subtract, Op::Multiply, Op::Divide] {
                        let candidate = Expr::binary(op, left.clone(), right.clone());
                        match candidate.calc() {
                            Ok(_) => {
                                output.insert(candidate);
                            }
                            Err(FractionError::DivisionByZero) => {}
                            Err(error) => return Err(error),
                        }
                    }
                }
            }
        }
        Ok(output)
    }
}
