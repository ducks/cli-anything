mod output;
use clap::Parser;
use std::{path::PathBuf, process::ExitCode};
#[derive(Parser)]
#[command(
    version,
    about = "Project reviewed public fields from local HAR files without network access"
)]
struct Args {
    #[arg(value_parser=clap::builder::PossibleValuesParser::new(__NAMES__))]
    operation: String,
    #[arg(long)]
    har: PathBuf,
    /// Validate the selected operation without printing captured values.
    #[arg(long)]
    check: bool,
    #[arg(long)]
    json: bool,
}
fn main() -> ExitCode {
    let args = Args::parse();
    let data = match __CRATE___api::collect(&args.operation, &args.har) {
        Ok(values) => values,
        Err(message) => {
            eprintln!("{}: {message}", args.operation);
            return ExitCode::from(4);
        }
    };
    if args.check {
        if args.json {
            if output::json(
                "check",
                &serde_json::json!({"operation":args.operation,"rows":data.len()}),
            )
            .is_err()
            {
                return ExitCode::from(6);
            }
        } else {
            println!("{} rows validated", data.len())
        }
    } else if args.json {
        if output::json(&args.operation, &data).is_err() {
            return ExitCode::from(6);
        }
    } else {
        for row in data {
            if let Some(fields) = row.as_object() {
                println!(
                    "{}",
                    fields
                        .iter()
                        .map(|(k, v)| format!("{k}={}", output::terminal(&v.to_string())))
                        .collect::<Vec<_>>()
                        .join("  ")
                );
            }
        }
    }
    ExitCode::SUCCESS
}
