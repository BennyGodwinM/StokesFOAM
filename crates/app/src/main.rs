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
            #[cfg(debug_assertions)]
            if let Some(dir) = &cli.capture_screens {
                logging::init();
                std::process::exit(gui::capture_screens(
                    dir,
                    &cli.capture_theme,
                    cli.capture_scale,
                    &cli.capture_only,
                    cli.capture_window.as_deref(),
                ));
            }
            logging::init();
            if let Some(dir) = &cli.app_data {
                if let Err(message) = cli::prepare_app_data(dir) {
                    eprintln!("{message}");
                    std::process::exit(cli::EXIT_INVALID_INVOCATION);
                }
            }
            gui::run(cli.app_data);
        }
    }
}
