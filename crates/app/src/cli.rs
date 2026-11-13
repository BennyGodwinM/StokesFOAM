use clap::Parser;

/// StokesFOAM — a Windows-native OpenFOAM GUI with a headless automation mode.
///
/// Running with no subcommand launches the GUI.
#[derive(Parser, Debug)]
#[command(
    name = "stokesfoam",
    version = concat!("v", env!("CARGO_PKG_VERSION")),
    disable_help_subcommand = true
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(clap::Subcommand, Debug)]
pub enum Command {
    /// Run one or more cases with no GUI (automation mode).
    ///
    /// Full sweep execution (TOR-01-wCJb3Tc, TOR-01-3Vko3rn) is built by Epic YptOlU9
    /// (Run Control & Monitoring) — this skeleton only wires the CLI entry point.
    RunScript {
        /// Path to a sweep/script file describing the cases to run.
        file: String,
        /// Run with no GUI, writing results to stdout and diagnostics to stderr.
        #[arg(long)]
        headless: bool,
    },
    /// Initialize logging and exit — used by this epic's own tests to observe the startup
    /// log line and level formatting without launching the GUI or depending on run-script.
    #[command(hide = true)]
    SelfCheckLogging,
}

/// Exit codes per TOR-01-WdZJz4m: 0 success, 1 operational failure, 2 invalid invocation.
pub const EXIT_SUCCESS: i32 = 0;
pub const EXIT_OPERATIONAL_FAILURE: i32 = 1;
pub const EXIT_INVALID_INVOCATION: i32 = 2;

/// Parses argv, handling `--version`/`--help` via clap's own exit (stdout, code 0), and
/// printing a StokesFOAM-specific usage hint on any other parse failure before exiting 2.
///
/// Satisfies TOR-01-SXtfmvw (--version) and TOR-01-WdZJz4m (exit 2 on invalid invocation).
pub fn parse() -> Cli {
    match Cli::try_parse() {
        Ok(cli) => cli,
        Err(err) => {
            use clap::error::ErrorKind;
            match err.kind() {
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => {
                    // clap already wrote the requested text to stdout; mirror its exit code.
                    print!("{err}");
                    std::process::exit(EXIT_SUCCESS);
                }
                _ => {
                    eprintln!("Try 'stokesfoam --help' for usage.");
                    std::process::exit(EXIT_INVALID_INVOCATION);
                }
            }
        }
    }
}
