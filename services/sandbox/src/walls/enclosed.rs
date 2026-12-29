//! The enclosed process, number 1 inside its namespaces: it builds and enters the root folder,
//! takes the project's user, loads the filter of its system calls and starts the project's process,
//! with no privilege left. When it ends, the kernel ends every process inside.

use std::os::fd::{AsFd as _, OwnedFd};
use std::os::unix::net::UnixStream;
use std::process::{Command, ExitCode};

use anyhow::Context as _;
use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
use nix::sys::wait::{WaitStatus, wait};
use nix::unistd::close;

use super::Plan;
use super::filter::load;
use super::handed::give;
use super::root::enter;
use super::user::become_user;

/// What a process ended by a signal is told as.
const KILLED: u8 = 137;

/// Stands the walls `plan` describes that are raised from inside, tells the warden, and runs the
/// plan's program until it ends.
pub fn enclosed(plan: &Plan) -> anyhow::Result<ExitCode> {
    enter(plan).context("the wall around files and processes could not be raised")?;
    become_user(plan.user)?;
    let input = std::io::stdin().as_fd().try_clone_to_owned()?;
    let warden = UnixStream::from(input);
    let listener = load()?;
    give(&warden, listener)?;
    // Only the warden may answer a refused call.
    close(listener)?;
    std::thread::spawn(move || outlived(&OwnedFd::from(warden)));
    let child = Command::new(&plan.program)
        .args(&plan.arguments)
        .current_dir(&plan.home)
        .spawn()
        .context("the project's process could not be started")?;
    Ok(ExitCode::from(ended(child.id())?))
}

/// Ends this process, and so every one inside, once `warden`, this end of the pair, says the
/// warden is gone: it is of another user, so the kernel lets it signal no process inside.
fn outlived(warden: &OwnedFd) {
    let mut waited = [PollFd::new(warden.as_fd(), PollFlags::empty())];
    while !matches!(poll(&mut waited, PollTimeout::NONE), Ok(ready) if ready > 0) {}
    std::process::exit(1);
}

/// Waits for the process `project`, and for every other one left to number 1 until then; the code
/// it ended with.
fn ended(project: u32) -> anyhow::Result<u8> {
    loop {
        match wait()? {
            WaitStatus::Exited(pid, code) if pid.as_raw().cast_unsigned() == project => {
                return Ok(u8::try_from(code).unwrap_or(1));
            }
            WaitStatus::Signaled(pid, ..) if pid.as_raw().cast_unsigned() == project => {
                return Ok(KILLED);
            }
            _ => {}
        }
    }
}
