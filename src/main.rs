use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(version, about)]
struct Args {
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    /// Create a standalone Rust API library and CLI in a new directory.
    Init {
        /// Lowercase kebab-case stem, e.g. acme (creates acme-api and acme-cli).
        name: String,
        /// Destination; defaults to ./NAME-cli. Must not already exist.
        #[arg(long)]
        path: Option<PathBuf>,
        /// Resolve Cargo.lock from cached dependencies without network access.
        #[arg(long)]
        offline: bool,
    },
}
fn main() -> std::process::ExitCode {
    let Args {
        command: Command::Init {
            name,
            path,
            offline,
        },
    } = Args::parse();
    let path = path.unwrap_or_else(|| PathBuf::from(format!("{name}-cli")));
    match cli_anything::init(&name, &path, offline) {
        Ok(()) => {
            println!("Created {name}-cli. See its README.md for verification and next steps.");
            std::process::ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("cli-anything: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
