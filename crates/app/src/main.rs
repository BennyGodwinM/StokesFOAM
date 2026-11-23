use app::cli::{self, Cli, Command, EXIT_SUCCESS};
use app::{gui, logging};

fn main() {
    let cli: Cli = cli::parse();

    // `stokesfoam --headless <script>` (CLAUDE.md "Local Environment") is the same run as
    // `stokesfoam run-script <script> --headless`.
    if let Some(script) = &cli.headless {
        logging::init();
        let options = cli::HeadlessOptions {
            openfoam: cli.openfoam.clone(),
            ..cli::HeadlessOptions::default()
        };
        std::process::exit(cli::run_script(script, &options));
    }

    match cli.command {
        Some(Command::SelfCheckLogging) => {
            logging::init();
            tracing::debug!("self-check: debug level");
            tracing::info!("self-check: info level");
            tracing::warn!("self-check: warn level");
            tracing::error!("self-check: error level");
            std::process::exit(EXIT_SUCCESS);
        }
        Some(command @ Command::RunScript { .. }) => {
            logging::init();
            let options = command.headless_options().unwrap_or_default();
            let Command::RunScript { file, .. } = command else {
                unreachable!("matched RunScript above");
            };
            std::process::exit(cli::run_script(&file, &options));
        }
        None => {
            logging::init();
            gui::run(cli.app_data);
        }
    }
}
