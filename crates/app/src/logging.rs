use tracing_subscriber::fmt::format::{FormatEvent, FormatFields, Writer};
use tracing_subscriber::fmt::FmtContext;
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::EnvFilter;

/// Writes the first startup line in the declared plain-text format, then installs the
/// `tracing` subscriber used for every later log record.
///
/// Satisfies TOR-01-L7NStxy (version-stamped startup line) and TOR-01-p7EFKC0 (DEBUG/INFO/WARN/ERROR
/// as human-readable plain text to stderr, each line beginning with its level name — no ANSI
/// color codes and no leading timestamp, so the line is parseable by a simple prefix match).
pub fn init() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .event_format(LevelFirstFormat)
        .init();

    tracing::info!("StokesFOAM v{} starting", env!("CARGO_PKG_VERSION"));
}

/// TOR-01-p7EFKC0: each stderr line begins with its level name (`DEBUG`/`INFO `/`WARN `/`ERROR`)
/// followed by the plain-text message — no timestamp prefix, no ANSI escape codes.
struct LevelFirstFormat;

impl<S, N> FormatEvent<S, N> for LevelFirstFormat
where
    S: tracing::Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &tracing::Event<'_>,
    ) -> std::fmt::Result {
        write!(writer, "{} ", event.metadata().level())?;
        ctx.field_format().format_fields(writer.by_ref(), event)?;
        writeln!(writer)
    }
}
