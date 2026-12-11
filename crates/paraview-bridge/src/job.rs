//! Background jobs (foamToVTK exports, pvbatch renders, pvpython CGNS exports): each runs on
//! its own thread, reports progress parsed from its output, can be cancelled at any time, and
//! ends with an outcome that names the problem and the next action. The UI thread only polls
//! a channel, so it never waits on a process (UX Baseline "Progress feedback",
//! "Responsiveness budget").

use crate::launch::LaunchCommand;
use std::io::{BufRead, BufReader};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How far a job is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    pub done: u32,
    /// 0 when the total is not known (an indeterminate spinner).
    pub total: u32,
    pub message: String,
}

impl Progress {
    pub fn fraction(&self) -> Option<f32> {
        (self.total > 0).then(|| (self.done as f32 / self.total as f32).clamp(0.0, 1.0))
    }
}

/// How a job ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JobOutcome {
    Succeeded {
        summary: String,
    },
    Failed {
        problem: String,
        next_action: String,
    },
    Cancelled,
}

impl JobOutcome {
    pub fn text(&self) -> String {
        match self {
            JobOutcome::Succeeded { summary } => summary.clone(),
            JobOutcome::Failed {
                problem,
                next_action,
            } => format!("{problem} {next_action}"),
            JobOutcome::Cancelled => "Cancelled. Nothing else was changed.".to_string(),
        }
    }
}

/// What a running job sends the UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JobEvent {
    Progress(Progress),
    Line(String),
    Finished(JobOutcome),
}

/// Turns a job's output lines into progress.
pub trait ProgressParser: Send {
    fn line(&mut self, line: &str) -> Option<Progress>;
}

/// Counts lines that start with a marker (`STOKESFOAM_PROGRESS <done> <total> <message>`,
/// the protocol every generated ParaView script prints).
pub struct MarkerProgress;

pub const PROGRESS_MARKER: &str = "STOKESFOAM_PROGRESS";

impl ProgressParser for MarkerProgress {
    fn line(&mut self, line: &str) -> Option<Progress> {
        parse_marker(line)
    }
}

/// `STOKESFOAM_PROGRESS 2 5 Rendering slice` → 2 of 5.
pub fn parse_marker(line: &str) -> Option<Progress> {
    let rest = line.trim().strip_prefix(PROGRESS_MARKER)?.trim_start();
    let mut parts = rest.splitn(3, ' ');
    let done = parts.next()?.parse().ok()?;
    let total = parts.next()?.parse().ok()?;
    Some(Progress {
        done,
        total,
        message: parts.next().unwrap_or("").trim().to_string(),
    })
}

/// Decides the outcome once the process ended with `code` (`None`: killed / no code), from the
/// last output lines.
pub type Finisher = Box<dyn FnOnce(Option<i32>, &[String]) -> JobOutcome + Send>;

/// The UI's handle on a job.
pub struct JobHandle {
    pub title: String,
    events: Receiver<JobEvent>,
    cancel: Arc<AtomicBool>,
    pub started: Instant,
    pub progress: Option<Progress>,
    pub outcome: Option<JobOutcome>,
    /// The last lines of output (for "View log"), at most `LOG_LINES`.
    pub log: Vec<String>,
}

pub const LOG_LINES: usize = 400;

impl JobHandle {
    /// Takes every event that arrived; returns whether anything changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(event) = self.events.try_recv() {
            changed = true;
            match event {
                JobEvent::Progress(p) => self.progress = Some(p),
                JobEvent::Line(l) => {
                    self.log.push(l);
                    if self.log.len() > LOG_LINES {
                        self.log.remove(0);
                    }
                }
                JobEvent::Finished(o) => self.outcome = Some(o),
            }
        }
        changed
    }

    pub fn is_running(&self) -> bool {
        self.outcome.is_none()
    }

    /// Asks the job to stop; its outcome becomes `Cancelled` once the process has ended.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    pub fn cancel_requested(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// A handle and the sender its thread uses (for jobs built elsewhere, and tests).
    pub fn channel(title: impl Into<String>) -> (Self, Sender<JobEvent>, Arc<AtomicBool>) {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        (
            Self {
                title: title.into(),
                events: rx,
                cancel: Arc::clone(&cancel),
                started: Instant::now(),
                progress: None,
                outcome: None,
                log: Vec::new(),
            },
            tx,
            cancel,
        )
    }
}

type Wake = Option<Arc<dyn Fn() + Send + Sync>>;

fn send(tx: &Sender<JobEvent>, wake: &Wake, event: JobEvent) {
    let _ = tx.send(event);
    if let Some(wake) = wake {
        wake();
    }
}

/// Runs `command` (a ParaView program) as a job.
pub fn spawn_process(
    title: impl Into<String>,
    command: LaunchCommand,
    mut parser: Box<dyn ProgressParser>,
    finish: Finisher,
    wake: Wake,
) -> JobHandle {
    let (handle, tx, cancel) = JobHandle::channel(title);
    std::thread::Builder::new()
        .name("stokesfoam-paraview-job".into())
        .spawn(move || {
            let mut cmd = command.command();
            cmd.stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            crate::launch::hide_console(&mut cmd);
            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => {
                    send(
                        &tx,
                        &wake,
                        JobEvent::Finished(JobOutcome::Failed {
                            problem: format!("ParaView could not be started ({e})."),
                            next_action: "Open Settings > ParaView, choose Verify, then try again."
                                .to_string(),
                        }),
                    );
                    return;
                }
            };
            let (line_tx, line_rx) = mpsc::channel::<String>();
            for pipe in [
                child
                    .stdout
                    .take()
                    .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
                child
                    .stderr
                    .take()
                    .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
            ]
            .into_iter()
            .flatten()
            {
                let line_tx = line_tx.clone();
                std::thread::spawn(move || {
                    for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                        if line_tx.send(line).is_err() {
                            break;
                        }
                    }
                });
            }
            drop(line_tx);
            let mut tail: Vec<String> = Vec::new();
            let mut killed = false;
            let code = loop {
                while let Ok(line) = line_rx.try_recv() {
                    if let Some(p) = parser.line(&line) {
                        send(&tx, &wake, JobEvent::Progress(p));
                    }
                    tail.push(line.clone());
                    if tail.len() > LOG_LINES {
                        tail.remove(0);
                    }
                    send(&tx, &wake, JobEvent::Line(line));
                }
                if cancel.load(Ordering::SeqCst) && !killed {
                    let _ = child.kill();
                    killed = true;
                }
                match child.try_wait() {
                    Ok(Some(status)) => break status.code(),
                    Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                    Err(_) => break None,
                }
            };
            // Drain what the readers still hold.
            while let Ok(line) = line_rx.recv_timeout(Duration::from_millis(200)) {
                if let Some(p) = parser.line(&line) {
                    send(&tx, &wake, JobEvent::Progress(p));
                }
                tail.push(line.clone());
                send(&tx, &wake, JobEvent::Line(line));
            }
            let outcome = if killed {
                JobOutcome::Cancelled
            } else {
                finish(code, &tail)
            };
            send(&tx, &wake, JobEvent::Finished(outcome));
        })
        .expect("a job thread can always be started");
    handle
}

/// Runs an OpenFOAM utility (foamToVTK) through the OpenFOAM bridge as a job: progress from
/// its output, Cancel through the backend's own stop (SIGTERM to the Linux program, then a
/// forced stop after `STOP_GRACE`).
pub fn spawn_backend(
    title: impl Into<String>,
    mut backend: Box<dyn wsl2_bridge::Backend + Send>,
    command: BackendCommand,
    mut parser: Box<dyn ProgressParser>,
    finish: Finisher,
    wake: Wake,
) -> JobHandle {
    let (handle, tx, cancel) = JobHandle::channel(title);
    std::thread::Builder::new()
        .name("stokesfoam-openfoam-job".into())
        .spawn(move || {
            let BackendCommand {
                distribution,
                program,
                args,
            } = command;
            if let Err(e) = backend.start(&distribution, &program, &args) {
                send(
                    &tx,
                    &wake,
                    JobEvent::Finished(JobOutcome::Failed {
                        problem: format!("{program} could not start: {}.", e.describe()),
                        next_action: "Open Settings > OpenFOAM, check the installation, then try \
                                      again."
                            .to_string(),
                    }),
                );
                return;
            }
            let mut tail: Vec<String> = Vec::new();
            let mut stop_sent: Option<Instant> = None;
            let mut forced = false;
            let code = loop {
                for line in backend.poll_output() {
                    if let Some(p) = parser.line(&line) {
                        send(&tx, &wake, JobEvent::Progress(p));
                    }
                    tail.push(line.clone());
                    if tail.len() > LOG_LINES {
                        tail.remove(0);
                    }
                    send(&tx, &wake, JobEvent::Line(line));
                }
                if cancel.load(Ordering::SeqCst) {
                    match stop_sent {
                        None => {
                            let _ = backend.cancel();
                            stop_sent = Some(Instant::now());
                        }
                        Some(at) if !forced && at.elapsed() > STOP_GRACE => {
                            let _ = backend.force_stop();
                            forced = true;
                        }
                        _ => {}
                    }
                }
                match backend.try_wait() {
                    Some(Ok(code)) => break Some(code),
                    Some(Err(_)) => break None,
                    None => std::thread::sleep(Duration::from_millis(50)),
                }
            };
            for line in backend.poll_output() {
                tail.push(line.clone());
                send(&tx, &wake, JobEvent::Line(line));
            }
            let outcome = if stop_sent.is_some() {
                JobOutcome::Cancelled
            } else {
                finish(code, &tail)
            };
            send(&tx, &wake, JobEvent::Finished(outcome));
        })
        .expect("a job thread can always be started");
    handle
}

/// An OpenFOAM program to run through the bridge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackendCommand {
    pub distribution: String,
    pub program: String,
    pub args: Vec<String>,
}

/// How long a cancelled OpenFOAM utility gets to stop before it is ended.
pub const STOP_GRACE: Duration = Duration::from_secs(10);

/// Waits (in tests and the validation harness) until the job finishes or `limit` passes.
pub fn wait(handle: &mut JobHandle, limit: Duration) -> Option<JobOutcome> {
    let until = Instant::now() + limit;
    while Instant::now() < until {
        handle.poll();
        if let Some(o) = &handle.outcome {
            return Some(o.clone());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_marker_parsing() {
        assert_eq!(
            parse_marker("STOKESFOAM_PROGRESS 2 5 Rendering slice"),
            Some(Progress {
                done: 2,
                total: 5,
                message: "Rendering slice".into()
            })
        );
        assert_eq!(parse_marker("STOKESFOAM_PROGRESS 1 1").unwrap().message, "");
        assert_eq!(parse_marker("Time = 5"), None);
        assert_eq!(parse_marker("STOKESFOAM_PROGRESS x 1"), None);
        let p = parse_marker("STOKESFOAM_PROGRESS 3 4 x").unwrap();
        assert_eq!(p.fraction(), Some(0.75));
    }

    fn ok_finish() -> Finisher {
        Box::new(|code, tail| match code {
            Some(0) => JobOutcome::Succeeded {
                summary: format!("{} lines", tail.len()),
            },
            other => JobOutcome::Failed {
                problem: format!("exit {other:?}"),
                next_action: "retry".into(),
            },
        })
    }

    #[cfg(unix)]
    #[test]
    fn test_process_job_reports_progress_and_finishes() {
        let command = LaunchCommand {
            program: "sh".into(),
            args: vec![
                "-c".into(),
                "echo STOKESFOAM_PROGRESS 1 2 a; echo STOKESFOAM_PROGRESS 2 2 b; echo done >&2"
                    .into(),
            ],
        };
        let mut job = spawn_process("t", command, Box::new(MarkerProgress), ok_finish(), None);
        let outcome = wait(&mut job, Duration::from_secs(10)).unwrap();
        assert_eq!(
            outcome,
            JobOutcome::Succeeded {
                summary: "3 lines".into()
            }
        );
        assert_eq!(job.progress.as_ref().unwrap().done, 2);
        assert!(job.log.iter().any(|l| l == "done"));
    }

    #[cfg(unix)]
    #[test]
    fn test_process_job_cancels_promptly() {
        let command = LaunchCommand {
            program: "sleep".into(),
            args: vec!["30".into()],
        };
        let mut job = spawn_process("t", command, Box::new(MarkerProgress), ok_finish(), None);
        job.cancel();
        let started = Instant::now();
        assert_eq!(
            wait(&mut job, Duration::from_secs(10)),
            Some(JobOutcome::Cancelled)
        );
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn test_missing_program_fails_with_next_action() {
        let command = LaunchCommand {
            program: "/no/such/paraview-program".into(),
            args: vec![],
        };
        let mut job = spawn_process("t", command, Box::new(MarkerProgress), ok_finish(), None);
        match wait(&mut job, Duration::from_secs(10)).unwrap() {
            JobOutcome::Failed { next_action, .. } => {
                assert!(next_action.contains("Settings > ParaView"))
            }
            other => panic!("{other:?}"),
        }
    }
}
