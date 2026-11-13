use app::cli::{self, Cli, Command, EXIT_OPERATIONAL_FAILURE, EXIT_SUCCESS};
use app::{gui, logging};

fn main() {
    let cli: Cli = cli::parse();

    match cli.command {
        Some(Command::SelfCheckLogging) => {
            logging::init();
            tracing::debug!("self-check: debug level");
            tracing::info!("self-check: info level");
            tracing::warn!("self-check: warn level");
            tracing::error!("self-check: error level");
            std::process::exit(EXIT_SUCCESS);
        }
        Some(Command::RunScript { file, headless: _ }) => {
            logging::init();
            eprintln!(
                "run-script is not yet implemented beyond CLI wiring (see Epic YptOlU9); sweep file '{file}' was not read."
            );
            std::process::exit(EXIT_OPERATIONAL_FAILURE);
        }
        None => {
            logging::init();
            gui::run();
        }
    }
}
