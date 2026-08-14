mod expression;
mod fraction;
mod solver;

use clap::Parser;
use fraction::Fraction;
use itertools::Itertools;
use polars::prelude::*;
use solver::{solve, source_combinations};
use std::error::Error;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Debug, Parser)]
#[command(
    version,
    about = "Exhaustively solve arithmetic target-number puzzles and write the results to CSV"
)]
struct Args {
    /// Integer target value.
    #[arg(long, default_value_t = 24)]
    target: i64,

    /// Inclusive minimum source number.
    #[arg(long = "min", default_value_t = 1)]
    minimum: i64,

    /// Inclusive maximum source number.
    #[arg(long = "max", default_value_t = 10)]
    maximum: i64,

    /// Allow the same source number to be selected more than once.
    #[arg(long, default_value_t = false)]
    repeat: bool,

    /// Number of source numbers in each puzzle.
    #[arg(long, default_value_t = 4)]
    count: usize,

    /// Destination CSV file (overwritten if it exists).
    #[arg(long, default_value = "solutions.csv")]
    output: PathBuf,
}

#[derive(Debug)]
struct OutputRow {
    source_numbers: String,
    has_solution: bool,
    solution_count: u64,
    solutions: String,
}

fn main() -> ExitCode {
    match run(Args::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Args) -> Result<(), Box<dyn Error>> {
    let combinations = source_combinations(args.minimum, args.maximum, args.count, args.repeat)
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
    let target = Fraction::from_integer(args.target);
    let mut rows = Vec::with_capacity(combinations.len());

    for numbers in combinations {
        let solutions = solve(&numbers, target)?;
        let solution_count = u64::try_from(solutions.len())
            .map_err(|_| io::Error::other("solution count does not fit in u64"))?;
        rows.push(OutputRow {
            source_numbers: format!("[{}]", numbers.iter().format(", ")),
            has_solution: !solutions.is_empty(),
            solution_count,
            solutions: solutions.iter().format(" | ").to_string(),
        });
    }

    write_csv(&args.output, rows)?;
    eprintln!("wrote results to {}", args.output.display());
    Ok(())
}

fn write_csv(path: &Path, rows: Vec<OutputRow>) -> Result<(), Box<dyn Error>> {
    let mut source_numbers = Vec::with_capacity(rows.len());
    let mut has_solution = Vec::with_capacity(rows.len());
    let mut solution_count = Vec::with_capacity(rows.len());
    let mut solutions = Vec::with_capacity(rows.len());
    for row in rows {
        source_numbers.push(row.source_numbers);
        has_solution.push(row.has_solution);
        solution_count.push(row.solution_count);
        solutions.push(row.solutions);
    }

    let mut frame = df!(
        "source_numbers" => source_numbers,
        "has_solution" => has_solution,
        "solution_count" => solution_count,
        "solutions" => solutions,
    )?;
    let mut file = File::create(path)?;
    CsvWriter::new(&mut file)
        .include_header(true)
        .with_separator(b',')
        .finish(&mut frame)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn default_source_configuration_has_210_rows() {
        assert_eq!(source_combinations(1, 10, 4, false).unwrap().len(), 210);
    }

    #[test]
    fn writes_the_fixed_csv_schema_and_empty_solution_cell() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("calc-24-test-{}-{unique}.csv", std::process::id()));
        let rows = vec![
            OutputRow {
                source_numbers: "[1, 2, 3, 4]".to_owned(),
                has_solution: true,
                solution_count: 1,
                solutions: "1 * 2 * 3 * 4".to_owned(),
            },
            OutputRow {
                source_numbers: "[1, 1, 1, 1]".to_owned(),
                has_solution: false,
                solution_count: 0,
                solutions: String::new(),
            },
        ];

        write_csv(&path, rows).unwrap();
        let csv = fs::read_to_string(&path).unwrap();
        fs::remove_file(&path).unwrap();

        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(
            lines[0],
            "source_numbers,has_solution,solution_count,solutions"
        );
        assert!(lines[1].contains("true,1,1 * 2 * 3 * 4"));
        assert!(lines[2].ends_with("false,0,\"\""));
    }
}
