use tracing_subscriber::fmt::time::FormatTime;
use tracing_subscriber::EnvFilter;

/// Writes the first startup line in the declared plain-text format, then installs the
/// `tracing` subscriber used for every later log record.
///
/// Satisfies TOR-01-L7NStxy (version-stamped startup line) and TOR-01-p7EFKC0 (DEBUG/INFO/WARN/ERROR
/// as human-readable plain text to stderr).
pub fn init() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_target(false)
        .with_timer(PlainTimer)
        .init();

    tracing::info!("StokesFOAM v{} starting", env!("CARGO_PKG_VERSION"));
}

struct PlainTimer;

impl FormatTime for PlainTimer {
    fn format_time(&self, w: &mut tracing_subscriber::fmt::format::Writer<'_>) -> std::fmt::Result {
        write!(w, "{}", chrono_lite_now())
    }
}

/// A tiny dependency-free timestamp (HH:MM:SS) — avoids pulling in `chrono` for a log prefix.
fn chrono_lite_now() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let (h, m, s) = ((secs / 3600) % 24, (secs / 60) % 60, secs % 60);
    format!("{h:02}:{m:02}:{s:02}")
}
