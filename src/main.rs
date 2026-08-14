//! Tokio-powered parallel solving and incremental CSV output.

mod expression;
mod fraction;
mod solver;

use clap::Parser;
use fraction::{Fraction, FractionError};
use indicatif::{ProgressBar, ProgressDrawTarget, ProgressStyle};
use itertools::Itertools;
use solver::{SourceCombinations, solve, source_combinations};
use std::collections::BTreeMap;
use std::error::Error;
use std::fs::File;
use std::io;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;
use tempfile::NamedTempFile;
use tokio::sync::Semaphore;
use tokio::task::{JoinError, JoinSet};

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

#[tokio::main(flavor = "multi_thread")]
async fn main() -> ExitCode {
    match run(Args::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run(args: Args) -> Result<(), Box<dyn Error>> {
    let combinations = source_combinations(args.minimum, args.maximum, args.count, args.repeat)
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
    let target = Fraction::from_integer(args.target);
    let solver_threads = std::thread::available_parallelism()?;
    solve_to_csv(&args.output, combinations, target, solver_threads).await?;
    eprintln!(
        "wrote results to {} using up to {} solver threads",
        args.output.display(),
        solver_threads
    );
    Ok(())
}

fn solve_row(numbers: Vec<i64>, target: Fraction) -> Result<OutputRow, FractionError> {
    let solutions = solve(&numbers, target)?;
    let solution_count = solutions.len();
    let solutions = solutions
        .iter()
        .map(ToString::to_string)
        .sorted()
        .join(" | ");
    Ok(OutputRow {
        source_numbers: format!("[{}]", numbers.iter().format(", ")),
        has_solution: solution_count != 0,
        solution_count,
        solutions,
    })
}

type SolverTaskResult = Result<(usize, Result<OutputRow, FractionError>), JoinError>;

fn spawn_solver_task(
    tasks: &mut JoinSet<SolverTaskResult>,
    semaphore: Arc<Semaphore>,
    index: usize,
    numbers: Vec<i64>,
    target: Fraction,
) {
    tasks.spawn(async move {
        let _permit = semaphore
            .acquire_owned()
            .await
            .expect("the solver semaphore remains open until all tasks finish");
        tokio::task::spawn_blocking(move || (index, solve_row(numbers, target))).await
    });
}

async fn solve_to_csv(
    path: &Path,
    combinations: SourceCombinations,
    target: Fraction,
    solver_threads: NonZeroUsize,
) -> Result<(), Box<dyn Error>> {
    let progress = solver_progress(combinations.total_count());
    let result = solve_to_csv_inner(path, combinations, target, solver_threads, &progress).await;
    if result.is_ok() {
        progress.finish_with_message("complete");
    } else {
        progress.abandon_with_message("failed");
    }
    result
}

fn solver_progress(total_count: Option<u64>) -> ProgressBar {
    let progress = match total_count {
        Some(total) => {
            let progress = ProgressBar::new(total);
            progress.set_style(
                ProgressStyle::with_template(
                    "{spinner:.green} [{elapsed_precise}] [{wide_bar:.cyan/blue}] \
                     {pos}/{len} ({percent}%, ETA {eta}) {msg}",
                )
                .expect("the progress bar template is valid")
                .progress_chars("=>-"),
            );
            progress
        }
        None => {
            let progress = ProgressBar::new_spinner();
            progress.set_style(
                ProgressStyle::with_template(
                    "{spinner:.green} [{elapsed_precise}] solved {pos} combinations {msg}",
                )
                .expect("the progress spinner template is valid"),
            );
            progress
        }
    };
    if cfg!(test) {
        progress.set_draw_target(ProgressDrawTarget::hidden());
    }
    progress.enable_steady_tick(Duration::from_millis(100));
    progress
}

async fn solve_to_csv_inner(
    path: &Path,
    mut combinations: SourceCombinations,
    target: Fraction,
    solver_threads: NonZeroUsize,
    progress: &ProgressBar,
) -> Result<(), Box<dyn Error>> {
    let mut output = CsvOutput::new(path)?;
    let semaphore = Arc::new(Semaphore::new(solver_threads.get()));
    let reorder_window = solver_threads.get().saturating_mul(4);
    let mut tasks = JoinSet::new();
    let mut completed = BTreeMap::new();
    let mut next_task_index = 0_usize;
    let mut next_output_index = 0_usize;

    loop {
        while next_task_index - next_output_index < reorder_window {
            let Some(numbers) = combinations.next() else {
                break;
            };
            spawn_solver_task(
                &mut tasks,
                Arc::clone(&semaphore),
                next_task_index,
                numbers,
                target,
            );
            next_task_index = next_task_index
                .checked_add(1)
                .ok_or_else(|| io::Error::other("too many source combinations"))?;
        }

        let Some(task) = tasks.join_next().await else {
            break;
        };
        let (index, row) = task??;
        completed.insert(index, row?);
        progress.inc(1);

        while let Some(row) = completed.remove(&next_output_index) {
            output.write_row(row)?;
            next_output_index += 1;
        }
    }

    debug_assert!(completed.is_empty());
    debug_assert_eq!(next_output_index, next_task_index);
    output.commit(path)?;
    Ok(())
}

struct CsvOutput {
    writer: csv::Writer<File>,
    temporary: NamedTempFile,
}

impl CsvOutput {
    fn new(path: &Path) -> Result<Self, Box<dyn Error>> {
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let temporary = NamedTempFile::new_in(parent)?;
        let mut writer = csv::Writer::from_writer(temporary.reopen()?);
        writer.write_record([
            "source_numbers",
            "has_solution",
            "solution_count",
            "solutions",
        ])?;
        Ok(Self { writer, temporary })
    }

    fn write_row(&mut self, row: OutputRow) -> Result<(), csv::Error> {
        self.writer.write_record([
            row.source_numbers,
            row.has_solution.to_string(),
            row.solution_count.to_string(),
            row.solutions,
        ])
    }

    fn commit(self, path: &Path) -> Result<(), Box<dyn Error>> {
        let Self {
            mut writer,
            temporary,
        } = self;
        writer.flush()?;
        writer.get_ref().sync_all()?;
        drop(writer);
        temporary.persist(path)?;
        Ok(())
    }
}

#[cfg(test)]
fn write_csv<I, E>(path: &Path, rows: I) -> Result<(), Box<dyn Error>>
where
    I: IntoIterator<Item = Result<OutputRow, E>>,
    E: Error + 'static,
{
    let mut output = CsvOutput::new(path)?;
    for row in rows {
        output.write_row(row?)?;
    }
    output.commit(path)?;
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

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn parallel_solver_preserves_combination_order() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("parallel.csv");
        let combinations = source_combinations(1, 4, 2, false).unwrap();

        solve_to_csv(
            &path,
            combinations,
            Fraction::from_integer(24),
            NonZeroUsize::new(2).unwrap(),
        )
        .await
        .unwrap();

        let mut reader = csv::Reader::from_path(path).unwrap();
        let source_numbers: Vec<_> = reader
            .records()
            .map(|record| record.unwrap()[0].to_owned())
            .collect();
        assert_eq!(
            source_numbers,
            ["[1, 2]", "[1, 3]", "[1, 4]", "[2, 3]", "[2, 4]", "[3, 4]"]
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn parallel_solver_failure_preserves_existing_output() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("existing.csv");
        fs::write(&path, "existing data").unwrap();
        let combinations = source_combinations(i64::MAX, i64::MAX, 3, true).unwrap();

        assert!(
            solve_to_csv(
                &path,
                combinations,
                Fraction::from_integer(24),
                NonZeroUsize::new(2).unwrap(),
            )
            .await
            .is_err()
        );
        assert_eq!(fs::read_to_string(path).unwrap(), "existing data");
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
    fn sorts_solution_text_lexicographically() {
        let row = solve_row(vec![1, 2, 3, 4], Fraction::from_integer(24)).unwrap();
        let solutions: Vec<_> = row.solutions.split(" | ").collect();

        assert!(solutions.len() > 1);
        assert!(solutions.windows(2).all(|pair| pair[0] <= pair[1]));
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
