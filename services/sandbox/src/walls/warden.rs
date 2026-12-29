//! The warden: it makes the namespaces and starts the enclosed process in them, gives up root,
//! hands the project's keys inside only once every wall stands, and hears each call refused inside.

use std::io;
use std::net::Shutdown;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, ExitCode, ExitStatus, Stdio};

use anyhow::Context as _;
use nix::sched::{CloneFlags, unshare};
use nix::unistd::Pid;

use super::handed::take;
use super::heard::Hearing;
use super::user::become_user;
use super::{ENCLOSED, Plan};

/// This same binary, wherever it is.
const ITSELF: &str = "/proc/self/exe";

/// Raises the walls of `plan`, which `text` is as JSON, and waits for what they hold.
pub fn warden(text: &str, plan: &Plan) -> anyhow::Result<ExitCode> {
    let hearing = Hearing::start();
    // A process started from here on is in every one of them, the first as number 1.
    unshare(
        CloneFlags::CLONE_NEWNS
            | CloneFlags::CLONE_NEWPID
            | CloneFlags::CLONE_NEWNET
            | CloneFlags::CLONE_NEWIPC
            | CloneFlags::CLONE_NEWUTS,
    )
    .context("the walls could not be raised: their namespaces could not be made")?;
    let (inside, theirs) = UnixStream::pair()?;
    let child = enclosed(text, theirs)?;
    become_user(plan.warden)?;
    let first = Pid::from_raw(i32::try_from(child.id())?);
    hearing.listen(take(&inside)?, first)?;
    let ended = waited(child, inside, &hearing)?;
    let code = ended.code().and_then(|code| u8::try_from(code).ok());
    Ok(code.map_or(ExitCode::FAILURE, ExitCode::from))
}

/// Hands the project's keys to `child` through `inside`, and waits for what it runs to end and for
/// `hearing` to tell every call refused; how it ended.
fn waited(
    mut child: Child,
    mut inside: UnixStream,
    hearing: &Hearing,
) -> anyhow::Result<ExitStatus> {
    io::copy(&mut io::stdin().lock(), &mut inside)?;
    inside.shutdown(Shutdown::Write)?;
    // The first process inside closes its output once it is the only one left, and ends when this
    // end of the pair closes, so it has the filter until every refused call is told.
    let mut last = child.stdout.take().context("its output is missing")?;
    io::copy(&mut last, &mut io::sink())?;
    hearing.finish();
    drop(inside);
    Ok(child.wait()?)
}

/// Starts the enclosed process, whose standard input is its end of the pair with the warden.
fn enclosed(text: &str, input: UnixStream) -> anyhow::Result<Child> {
    Command::new(ITSELF)
        .arg(ENCLOSED)
        .arg(text)
        .stdin(OwnedFd::from(input))
        .stdout(Stdio::piped())
        .spawn()
        .context("no process could be started inside the namespaces")
}
