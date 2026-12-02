#[cfg(target_os = "linux")]
use std::ffi::OsString;
#[cfg(target_os = "linux")]
use std::os::unix::process::CommandExt as _;

#[cfg(target_os = "linux")]
use nix::sys::signal::Signal;
#[cfg(target_os = "linux")]
use nix::unistd::{self, Pid};

#[cfg(target_os = "linux")]
pub const SUBCOMMAND: &str = "__parent-death";

#[cfg(target_os = "linux")]
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("failed to exec {program}: {source}")]
    Exec {
        program: String,
        source: std::io::Error,
    },

    #[error("missing command after --")]
    MissingCommand,

    #[error("compose {parent} exited before the parent death signal was set")]
    ParentExited { parent: i32 },

    #[error("failed to set the parent death signal: {0}")]
    Prctl(#[from] nix::errno::Errno),
}

#[cfg(target_os = "linux")]
pub fn command(program: &str) -> std::process::Command {
    let parent = unistd::getpid().to_string();
    let mut cmd = std::process::Command::new("/proc/self/exe");
    cmd.arg0("compose")
        .arg(SUBCOMMAND)
        .arg("--parent")
        .arg(parent)
        .arg("--")
        .arg(program);
    cmd
}

#[cfg(not(target_os = "linux"))]
pub fn command(program: &str) -> std::process::Command {
    std::process::Command::new(program)
}

#[cfg(target_os = "linux")]
pub fn exec(parent: i32, command: &[OsString]) -> Error {
    if let Err(err) = arm(parent) {
        return err;
    }
    let Some((program, args)) = command.split_first() else {
        return Error::MissingCommand;
    };
    let source = std::process::Command::new(program).args(args).exec();
    let program = program.to_string_lossy().to_string();
    Error::Exec { program, source }
}

#[cfg(target_os = "linux")]
fn arm(parent: i32) -> Result<(), Error> {
    nix::sys::prctl::set_pdeathsig(Signal::SIGTERM)?;
    let expected = Pid::from_raw(parent);
    if unistd::getppid() != expected {
        return Err(Error::ParentExited { parent });
    }
    Ok(())
}
