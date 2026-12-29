//! The enclosed process, number 1 inside its namespaces: it builds and enters the root folder,
//! takes the project's user, loads the filter of its system calls and starts the project's process,
//! with no privilege left. When that ends, it ends every other process inside and tells the warden,
//! and it ends once the warden is done, or gone.

use std::io::{Read as _, Write as _};
use std::os::fd::{AsFd as _, AsRawFd as _, OwnedFd};
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use anyhow::Context as _;
use nix::errno::Errno;
use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
use nix::sys::signal::{Signal, kill};
use nix::sys::wait::{WaitStatus, wait};
use nix::unistd::{Pid, close};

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
    let (warden, keys) = filtered()?;
    let code = Arc::new(AtomicU8::new(1));
    let told = Arc::clone(&code);
    let released = std::thread::spawn(move || released(&OwnedFd::from(warden), &told));
    let child = project(plan, &keys)?;
    drop(keys);
    code.store(ended(child.id())?, Ordering::Relaxed);
    alone()?;
    // The warden reads this output's end: no one is left to call.
    close(std::io::stdout().as_raw_fd())?;
    let _never = released.join();
    Ok(ExitCode::FAILURE)
}

/// Loads the filter of system calls and gives what hears it to the warden, at the standard input:
/// this end of the pair with it, and the keys it then hands on.
fn filtered() -> anyhow::Result<(UnixStream, Vec<u8>)> {
    let input = std::io::stdin().as_fd().try_clone_to_owned()?;
    let mut warden = UnixStream::from(input);
    let listener = load()?;
    give(&warden, listener)?;
    // Only the warden may answer a refused call.
    close(listener)?;
    let mut keys = Vec::new();
    warden.read_to_end(&mut keys)?;
    Ok((warden, keys))
}

/// Starts the plan's program with `keys` on its standard input: a pipe, so it holds nothing that
/// leads to the warden.
fn project(plan: &Plan, keys: &[u8]) -> anyhow::Result<Child> {
    let mut child = Command::new(&plan.program)
        .args(&plan.arguments)
        .current_dir(&plan.home)
        .stdin(Stdio::piped())
        .stdout(std::io::stderr())
        .spawn()
        .context("the project's process could not be started")?;
    if let Some(mut input) = child.stdin.take() {
        // One that ended before it read them ends as it does.
        let _unread = input.write_all(keys);
    }
    Ok(child)
}

/// Ends every process left inside but this one.
fn alone() -> anyhow::Result<()> {
    loop {
        let _none_left = kill(Pid::from_raw(-1), Signal::SIGKILL);
        match wait() {
            Err(Errno::ECHILD) => return Ok(()),
            ended => ended?,
        };
    }
}

/// Ends this process with `code`, and so every one inside, once `warden`, this end of the pair, says
/// the warden closed its own or is gone: it is of another user, so the kernel lets it signal no
/// process inside.
fn released(warden: &OwnedFd, code: &AtomicU8) {
    let mut waited = [PollFd::new(warden.as_fd(), PollFlags::empty())];
    while !matches!(poll(&mut waited, PollTimeout::NONE), Ok(ready) if ready > 0) {}
    std::process::exit(i32::from(code.load(Ordering::Relaxed)));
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
