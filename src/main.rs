//! Command-line entry point and incremental CSV output.

mod expression;
mod fraction;
mod solver;

use clap::Parser;
use fraction::Fraction;
use itertools::Itertools;
use solver::{solve, source_combinations};
use std::error::Error;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tempfile::NamedTempFile;

#[derive(Debug, Parser)]
#[command(
    version,
    about = "Exhaustively solve arithmetic target-number puzzles and write the results to CSV"
)]
struct Args {
    /// Integer target value.
    #[arg(long, default_value_t = 24, allow_hyphen_values = true)]
    target: i64,

    /// Inclusive minimum source number.
    #[arg(long = "min", default_value_t = 1, allow_hyphen_values = true)]
    minimum: i64,

    /// Inclusive maximum source number.
    #[arg(long = "max", default_value_t = 10, allow_hyphen_values = true)]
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
    solution_count: usize,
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
    write_csv(
        &args.output,
        combinations.map(|numbers| {
            let solutions = solve(&numbers, target)?;
            let solution_count = solutions.len();
            Ok::<_, fraction::FractionError>(OutputRow {
                source_numbers: format!("[{}]", numbers.iter().format(", ")),
                has_solution: solution_count != 0,
                solution_count,
                solutions: solutions.iter().format(" | ").to_string(),
            })
        }),
    )?;
    eprintln!("wrote results to {}", args.output.display());
    Ok(())
}

fn write_csv<I, E>(path: &Path, rows: I) -> Result<(), Box<dyn Error>>
where
    I: IntoIterator<Item = Result<OutputRow, E>>,
    E: Error + 'static,
{
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temporary = NamedTempFile::new_in(parent)?;
    {
        let mut writer = csv::Writer::from_writer(temporary.as_file_mut());
        writer.write_record([
            "source_numbers",
            "has_solution",
            "solution_count",
            "solutions",
        ])?;
        for row in rows {
            let row = row?;
            writer.write_record([
                row.source_numbers,
                row.has_solution.to_string(),
                row.solution_count.to_string(),
                row.solutions,
            ])?;
        }
        writer.flush()?;
    }
    temporary.as_file().sync_all()?;
    temporary.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn default_source_configuration_has_210_rows() {
        assert_eq!(source_combinations(1, 10, 4, false).unwrap().count(), 210);
    }

    #[test]
    fn accepts_negative_values_as_separate_cli_arguments() {
        let args =
            Args::try_parse_from(["calc-24", "--target", "-1", "--min", "-3", "--max", "-1"])
                .unwrap();

        assert_eq!(args.target, -1);
        assert_eq!(args.minimum, -3);
        assert_eq!(args.maximum, -1);
    }

    #[test]
    fn writes_the_fixed_csv_schema_and_empty_solution_cell() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("output.csv");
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

        write_csv(&path, rows.into_iter().map(Ok::<_, io::Error>)).unwrap();
        let mut reader = csv::Reader::from_path(&path).unwrap();
        assert_eq!(
            reader.headers().unwrap(),
            &csv::StringRecord::from(vec![
                "source_numbers",
                "has_solution",
                "solution_count",
                "solutions",
            ])
        );
        let records: Vec<_> = reader.records().collect::<Result<_, _>>().unwrap();
        assert_eq!(
            records[0],
            csv::StringRecord::from(vec!["[1, 2, 3, 4]", "true", "1", "1 * 2 * 3 * 4"])
        );
        assert_eq!(
            records[1],
            csv::StringRecord::from(vec!["[1, 1, 1, 1]", "false", "0", ""])
        );
    }

    #[test]
    fn preserves_existing_output_when_row_generation_fails() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("output.csv");
        fs::write(&path, "existing data").unwrap();
        let rows = [Err::<OutputRow, _>(io::Error::other("generation failed"))];

        assert!(write_csv(&path, rows).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "existing data");
    }
}
