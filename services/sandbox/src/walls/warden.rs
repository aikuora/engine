//! The warden: it makes the namespaces and starts the enclosed process in them, gives up root,
//! hands the project's keys inside only once every wall stands, and hears each call refused inside.

use std::io;
use std::net::Shutdown;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, ExitCode};

use anyhow::Context as _;
use nix::sched::{CloneFlags, unshare};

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
    let (mut inside, theirs) = UnixStream::pair()?;
    let mut child = enclosed(text, theirs)?;
    become_user(plan.warden)?;
    hearing.listen(take(&inside)?)?;
    io::copy(&mut io::stdin().lock(), &mut inside)?;
    // The process inside ends when this end closes, so it stays open until then.
    inside.shutdown(Shutdown::Write)?;
    let ended = child.wait()?;
    hearing.finish();
    let code = ended.code().and_then(|code| u8::try_from(code).ok());
    Ok(code.map_or(ExitCode::FAILURE, ExitCode::from))
}

/// Starts the enclosed process, whose standard input is its end of the pair with the warden.
fn enclosed(text: &str, input: UnixStream) -> anyhow::Result<Child> {
    Command::new(ITSELF)
        .arg(ENCLOSED)
        .arg(text)
        .stdin(OwnedFd::from(input))
        .stdout(io::stderr())
        .spawn()
        .context("no process could be started inside the namespaces")
}
