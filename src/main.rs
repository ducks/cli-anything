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
    /// Review authentication evidence offline without replaying requests.
    #[command(subcommand)]
    Auth(Auth),
    /// Analyze local sitemap files without crawling any URLs.
    #[command(subcommand)]
    Sitemap(Sitemap),
    /// Print OpenAPI 3.1 for reviewed GET plans and matching synthetic fixtures.
    Openapi {
        #[arg(long, required = true)]
        plan: Vec<PathBuf>,
        #[arg(long, required = true)]
        fixture: Vec<PathBuf>,
    },
    /// Generate read-only commands for one reviewed GET route and a synthetic JSON fixture.
    Endpoint {
        name: String,
        #[arg(long)]
        plan: PathBuf,
        #[arg(long)]
        fixture: PathBuf,
        #[arg(long)]
        path: PathBuf,
        /// Resolve dependencies from the Cargo cache.
        #[arg(long)]
        offline: bool,
    },
    /// Emit a standalone Serde record from a reviewed local JSON sample.
    JsonModel {
        file: PathBuf,
        /// JSON pointer selecting an object or object array.
        #[arg(long, default_value = "")]
        pointer: String,
        /// Reviewed fields or nested paths, e.g. id,/item/name,/item/tags.
        #[arg(long, required = true, value_delimiter = ',')]
        fields: Vec<String>,
    },
    /// Inspect local HAR metadata or generate an offline typed reader.
    #[command(subcommand)]
    Har(Har),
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
#[derive(clap::Args)]
struct Scope {
    /// Exact canonical HTTPS origin to inspect.
    #[arg(long, required_unless_present = "plan", conflicts_with = "plan")]
    origin: Option<String>,
    /// Restrict to one reviewed GET contract or endpoint plan.
    #[arg(long)]
    plan: Option<PathBuf>,
}

#[derive(Subcommand)]
enum Auth {
    /// Show redacted authentication signals per HAR entry.
    Inspect {
        file: PathBuf,
        #[command(flatten)]
        scope: Scope,
    },
    /// Group a sanitized HAR by method and path, using entry indexes for reference.
    Report {
        file: PathBuf,
        #[command(flatten)]
        scope: Scope,
    },
    /// Compare anonymous and signed-in observations for matching routes.
    Diff {
        anonymous: PathBuf,
        authenticated: PathBuf,
        #[command(flatten)]
        scope: Scope,
    },
    /// Check a reviewed GET auth contract or endpoint plan without using credentials.
    Validate { plan: PathBuf },
}

#[derive(Subcommand)]
enum Sitemap {
    /// Summarize URLs, origins, repeated paths and locale prefixes.
    Inspect { file: PathBuf },
    /// Infer path families or extract rows matching a reviewed pattern.
    Routes {
        file: PathBuf,
        /// Example: /{locale}/items/{group}/{name+} (final + captures a path).
        #[arg(long)]
        pattern: Option<String>,
    },
    /// Compare two inventories and list sorted URL additions and removals.
    Diff { before: PathBuf, after: PathBuf },
}

#[derive(Subcommand)]
enum Har {
    /// Print a redacted, indexed inventory, without captured names or values.
    Inspect {
        file: PathBuf,
        #[arg(long)]
        origin: String,
        /// Annotate matching GETs with reviewed operation names and access.
        #[arg(long)]
        plan: Option<PathBuf>,
    },
    /// Infer a standalone offline CLI for explicitly reviewed public fields.
    Generate {
        name: String,
        file: PathBuf,
        #[arg(long)]
        plan: PathBuf,
        #[arg(long)]
        path: PathBuf,
        #[arg(long)]
        offline: bool,
    },
}
fn run(command: Command) -> Result<(), String> {
    match command {
        Command::Auth(command) => {
            use cli_anything::auth::Review;
            let review = |s: Scope| Review::new(s.origin, s.plan.as_deref());
            let result = match command {
                Auth::Inspect { file, scope } => review(scope)?.inspect(&file)?,
                Auth::Report { file, scope } => review(scope)?.report(&file, None)?,
                Auth::Diff {
                    anonymous,
                    authenticated,
                    scope,
                } => review(scope)?.report(&anonymous, Some(&authenticated))?,
                Auth::Validate { plan } => Review::new(None, Some(&plan))?.validation(),
            };
            println!("{result}");
        }
        Command::Sitemap(command) => {
            use cli_anything::sitemap::Inventory;
            let report = match command {
                Sitemap::Inspect { file } => Inventory::read(&file)?.inspect(),
                Sitemap::Routes { file, pattern } => {
                    Inventory::read(&file)?.routes(pattern.as_deref())?
                }
                Sitemap::Diff { before, after } => {
                    Inventory::read(&before)?.diff(&Inventory::read(&after)?)?
                }
            };
            println!("{report}");
        }
        Command::Openapi { plan, fixture } => {
            println!("{}", cli_anything::endpoint::openapi(&plan, &fixture)?)
        }
        Command::Endpoint {
            name,
            plan,
            fixture,
            path,
            offline,
        } => {
            cli_anything::endpoint::generate(&name, &plan, &fixture, &path, offline)?;
            println!("Created {name}-cli. Review docs/api.md before live use.");
        }
        Command::JsonModel {
            file,
            pointer,
            fields,
        } => {
            let source =
                cli_anything::har::json_model(&file, &pointer, &fields.into_iter().collect())?;
            print!("{source}");
        }
        Command::Init {
            name,
            path,
            offline,
        } => {
            let path = path.unwrap_or_else(|| PathBuf::from(format!("{name}-cli")));
            cli_anything::init(&name, &path, offline).map_err(|e| e.to_string())?;
            println!("Created {name}-cli. See its README.md for verification and next steps.");
        }
        Command::Har(Har::Inspect { file, origin, plan }) => {
            let report = cli_anything::har::inspect(&file, &origin, plan.as_deref())?;
            println!("{report}");
        }
        Command::Har(Har::Generate {
            name,
            file,
            plan,
            path,
            offline,
        }) => {
            let adapter = cli_anything::har::infer(&file, &plan)?;
            cli_anything::generate(&name, &path, offline, Some(&adapter))
                .map_err(|e| e.to_string())?;
            println!("Created {name}-cli. Offline projections only. See docs/har.json.");
        }
    }
    Ok(())
}
fn main() -> std::process::ExitCode {
    match run(Args::parse().command) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("cli-anything: {message}");
            std::process::ExitCode::FAILURE
        }
    }
}
