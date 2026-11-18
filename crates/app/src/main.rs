use app::cli::{self, Cli, Command, EXIT_SUCCESS};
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
        Some(Command::RunScript {
            file,
            headless: _,
            stub_backend,
        }) => {
            logging::init();
            std::process::exit(cli::run_script(&file, stub_backend));
        }
        None => {
            logging::init();
            gui::run();
        }
    }
}
