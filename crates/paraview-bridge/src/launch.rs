//! Starting ParaView's programs. Every launch is a program and a list of separate arguments —
//! never a shell string — so a case path with spaces, quotes or shell characters is passed as
//! data. A WSL ParaView is started through `wsl.exe -d <distribution> --exec <program> …`
//! (`--exec` runs the program directly, without the distribution's shell).

use crate::discovery::{InstallLocation, ParaViewInstall, Program};
use std::process::{Command, Stdio};

/// A program and its arguments, ready to start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchCommand {
    pub program: String,
    pub args: Vec<String>,
}

impl LaunchCommand {
    /// `program args…` of `install`, wrapped in `wsl.exe` for a WSL installation.
    pub fn for_program(install: &ParaViewInstall, program: Program, args: Vec<String>) -> Self {
        let path = install.program_path(program);
        match &install.location {
            InstallLocation::Native { .. } => Self {
                program: path,
                args,
            },
            InstallLocation::Wsl { distribution, .. } => {
                let mut wsl = vec![
                    "-d".to_string(),
                    distribution.clone(),
                    "--exec".to_string(),
                    path,
                ];
                wsl.extend(args);
                Self {
                    program: "wsl.exe".to_string(),
                    args: wsl,
                }
            }
        }
    }

    pub fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.args(&self.args);
        command
    }

    /// Starts the program and returns at once; it is reaped on a background thread so it never
    /// becomes a zombie and the UI thread never waits on it. Its output is discarded (ParaView
    /// shows its own errors in its Output Messages window).
    pub fn spawn_detached(&self) -> std::io::Result<()> {
        let mut command = self.command();
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if self.program == "wsl.exe" {
            hide_console(&mut command);
        }
        let mut child = command.spawn()?;
        std::thread::Builder::new()
            .name("stokesfoam-paraview-reaper".into())
            .spawn(move || {
                let _ = child.wait();
            })?;
        Ok(())
    }
}

/// `paraview --state=<state>`: opens a generated view.
pub fn open_state(install: &ParaViewInstall, state: &str) -> LaunchCommand {
    LaunchCommand::for_program(install, Program::ParaView, vec![format!("--state={state}")])
}

/// `paraview --script=<script>`: runs a starter script (live reload).
pub fn open_script(install: &ParaViewInstall, script: &str) -> LaunchCommand {
    LaunchCommand::for_program(
        install,
        Program::ParaView,
        vec![format!("--script={script}")],
    )
}

/// `paraview --live=<port>`: opens ParaView connected to a Catalyst Live session.
pub fn connect_live(install: &ParaViewInstall, port: u16) -> LaunchCommand {
    LaunchCommand::for_program(install, Program::ParaView, vec![format!("--live={port}")])
}

/// `pvbatch <script> <args…>` (offscreen rendering) or `pvpython <script> <args…>`.
pub fn run_python(
    install: &ParaViewInstall,
    program: Program,
    script: &str,
    args: &[String],
) -> LaunchCommand {
    // pvbatch renders offscreen wherever the build supports it; forcing it with
    // `--force-offscreen-rendering` aborts builds that only have an X11 window (checked on
    // Ubuntu's ParaView 5.11.2), so it is left to ParaView.
    let mut all = vec![script.to_string()];
    all.extend(args.iter().cloned());
    LaunchCommand::for_program(install, program, all)
}

/// On Windows, starts a console program without flashing a console window.
pub fn hide_console(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = command;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discovery::InstallSource;
    use std::path::PathBuf;

    fn native() -> ParaViewInstall {
        ParaViewInstall {
            location: InstallLocation::Native {
                bin_dir: PathBuf::from("/opt/ParaView 5.12/bin"),
            },
            source: InstallSource::ProgramFiles,
            version: None,
            has_pvpython: true,
            has_pvbatch: true,
            has_para_foam: false,
        }
    }

    fn wsl() -> ParaViewInstall {
        ParaViewInstall {
            location: InstallLocation::Wsl {
                distribution: "Ubuntu".into(),
                bin_dir: "/usr/bin".into(),
            },
            ..native()
        }
    }

    #[test]
    fn test_native_launch_passes_the_state_as_one_argument() {
        let c = open_state(&native(), r"C:\my cases\a&b\view.pvsm");
        assert_eq!(
            c.program,
            PathBuf::from("/opt/ParaView 5.12/bin")
                .join(Program::ParaView.native_file_name())
                .to_string_lossy()
        );
        assert_eq!(c.args, vec![r"--state=C:\my cases\a&b\view.pvsm"]);
    }

    #[test]
    fn test_wsl_launch_goes_through_wsl_exec() {
        let c = open_state(&wsl(), "/mnt/c/my cases/view.pvsm");
        assert_eq!(c.program, "wsl.exe");
        assert_eq!(
            c.args,
            vec![
                "-d",
                "Ubuntu",
                "--exec",
                "/usr/bin/paraview",
                "--state=/mnt/c/my cases/view.pvsm"
            ]
        );
        let c = connect_live(&wsl(), 22222);
        assert_eq!(c.args.last().unwrap(), "--live=22222");
        let c = run_python(&wsl(), Program::PvBatch, "/tmp/r.py", &["--x".into()]);
        assert_eq!(
            c.args,
            vec![
                "-d",
                "Ubuntu",
                "--exec",
                "/usr/bin/pvbatch",
                "/tmp/r.py",
                "--x"
            ]
        );
        let c = open_script(&native(), "live.py");
        assert_eq!(c.args, vec!["--script=live.py"]);
    }
}
