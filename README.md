# calc-24

`calc-24` is an exhaustive command-line solver for the 24-point game and other
integer target-number puzzles. It enumerates every source-number combination in
an inclusive range, finds all distinct expressions that reach the target, and
writes the results to a CSV file.

## Features

- Configurable integer target, inclusive number range, and number count
- Optional repeated source-number selection
- Addition, subtraction, multiplication, and division
- Every selected number is used exactly once in each expression
- Exact rational arithmetic throughout the search; no floating-point rounding
- Hand-written binary expression tree with exact evaluation and structural
  equality
- Deterministic duplicate removal using commutativity and associativity for
  addition and multiplication
- Minimal parentheses that preserve the expression tree under standard
  precedence and left-associativity rules
- Parallel solving across all available logical CPUs using Tokio
- Stable, machine-readable CSV output, including combinations with no solution

## Requirements

- Rust 1.85 or later

## Build

```bash
cargo build --release
```

The compiled executable is written to `target/release/calc-24`.

## Usage

Run with the default settings:

```bash
cargo run --release --
```

This searches for target `24` using four distinct numbers selected from the
inclusive range `1..=10`, then writes `solutions.csv` in the current directory.

Custom example:

```bash
cargo run --release -- \
  --target 24 \
  --min 1 \
  --max 13 \
  --count 4 \
  --repeat \
  --output results.csv
```

After building, the binary can be invoked directly:

```bash
./target/release/calc-24 --target 24 --min 1 --max 10 --count 4
```

### Options

| Option | Default | Description |
| --- | ---: | --- |
| `--target <TARGET>` | `24` | Integer target value |
| `--min <MINIMUM>` | `1` | Inclusive minimum source number |
| `--max <MAXIMUM>` | `10` | Inclusive maximum source number |
| `--count <COUNT>` | `4` | Number of source numbers in each puzzle |
| `--repeat` | disabled | Allow the same source number to be selected more than once |
| `--output <OUTPUT>` | `solutions.csv` | Destination CSV file; an existing file is overwritten |
| `-h`, `--help` | | Show command-line help |
| `-V`, `--version` | | Show the program version |

`--count` must be at least one. Without `--repeat`, it must not exceed the size
of the selected range.

## CSV Output

The output contains one row for every nondecreasing source-number combination,
including combinations with no solution.

| Column | Description |
| --- | --- |
| `source_numbers` | Selected numbers, for example `[1, 2, 3, 4]` |
| `has_solution` | `true` when at least one solution exists; otherwise `false` |
| `solution_count` | Number of distinct solutions |
| `solutions` | Expressions separated by a vertical bar; empty when there is no solution |

Example:

```csv
source_numbers,has_solution,solution_count,solutions
"[1, 2]",true,1,1 + 2
"[1, 3]",true,2,1 * 3 | 3 / 1
"[2, 3]",false,0,
```

This example corresponds to `--min 1 --max 3 --count 2 --target 3`
without `--repeat`.

Rows and expressions are emitted in deterministic order.

## What Counts as the Same Solution?

Addition and multiplication are normalized using both commutativity and
associativity. For example, these forms normalize to the same solution and are
counted once:

```text
1 + (2 + 3)
(3 + 1) + 2
```

Subtraction and division preserve operand direction and tree structure. The
solver does not apply distributivity or broader algebraic simplification, so
expressions that are mathematically equivalent only through other identities
may be counted separately.

Parentheses are removed only when doing so preserves the normalized binary tree.
For example:

```text
1 + 2 * 3
(1 + 2) * 3
1 + (2 - 3)
1 / (2 * 3)
```

## Solver Design

Each source number starts as a leaf in a binary expression tree. The solver
repeatedly selects two trees and joins them with every valid operation:

- `a + b` and `a * b` are generated once because they are commutative.
- `a - b`, `b - a`, `a / b`, and `b / a` preserve direction.
- Division candidates with a zero denominator are discarded.
- Intermediate states and final solutions are stored in ordered sets to remove
  structurally equivalent trees.

All tree calculations use a reduced `Fraction { numerator: i128, denominator:
i128 }`. The denominator is always positive, and checked arithmetic reports an
error on overflow instead of silently dropping a search branch.

Source-number combinations and CSV rows are processed incrementally rather
than accumulated in memory. Tokio runs CPU-bound solver jobs concurrently using
all logical CPUs reported by the operating system, while a bounded reorder
window keeps the CSV rows deterministic. The search still grows combinatorially
as the range or number count increases, so the defaults are intended for the
traditional four-number puzzle.

## Development

Run the test suite:

```bash
cargo test
```

Run formatting and static checks:

```bash
cargo fmt -- --check
cargo clippy --all-targets -- -D warnings
```

The tests cover fraction normalization and errors, tree equality, minimal
expression formatting, known solvable and unsolvable inputs, repeated-number
combinations, CSV structure, and a completeness comparison against an
independent small-tree enumeration oracle.
