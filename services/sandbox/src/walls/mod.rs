//! The walls around each project's process, which hold when its code escapes Wasmtime: Linux
//! namespaces of its own, so it finds no file, process, network, shared memory or host name but
//! those it is given; and a filter that refuses every system call it has no use for.
//! Three processes of this same binary take part for each project:
//!
//! - the warden, `sandbox warden <plan>`, started by the main process as root, which makes the
//!   namespaces, starts the next one inside and then becomes a user of its own with no capability;
//!   it hears each call the filter refuses and tells the main process;
//! - the enclosed one, `sandbox enclosed <plan>`, number 1 inside, which builds the root folder,
//!   enters it, takes the project's user and loads the filter, and only then starts the project's
//!   process; it reaps what that process leaves behind, and ends when it ends or the warden does;
//! - the project's process, which never holds a privilege.
//!
//! No process runs a project's code while it is root. Only Linux has these walls; elsewhere, where
//! only the tests run, nothing is started.

#[cfg(target_os = "linux")]
mod calls;
#[cfg(target_os = "linux")]
mod enclosed;
#[cfg(target_os = "linux")]
mod filter;
#[cfg(target_os = "linux")]
mod handed;
#[cfg(target_os = "linux")]
mod heard;
#[cfg(target_os = "linux")]
mod root;
mod tally;
#[cfg(target_os = "linux")]
mod user;
#[cfg(target_os = "linux")]
mod warden;

use std::path::PathBuf;
use std::process::ExitCode;

use serde::{Deserialize, Serialize};

pub use tally::Tally;

/// The command that starts a warden, with its plan as JSON.
pub const WARDEN: &str = "warden";
/// The command a warden starts the process inside with, with the same plan.
pub const ENCLOSED: &str = "enclosed";

/// What a warden raises its walls around, as its argument carries it: no secret, since every
/// process of the container may read it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    /// The program that runs inside, and its arguments.
    pub program: PathBuf,
    pub arguments: Vec<String>,
    /// The uid and gid it runs under.
    pub user: (u32, u32),
    /// The uid and gid the warden takes once the walls stand.
    pub warden: (u32, u32),
    /// The files and folders it finds and may only read, at the same paths as outside.
    pub read: Vec<PathBuf>,
    /// The folder of its project's kept components, which it writes.
    pub kept: PathBuf,
    /// Its home, which it writes and starts in.
    pub home: PathBuf,
}

/// Runs the part `command` names, `WARDEN` or `ENCLOSED`, of the walls `plan` describes, until what
/// they hold ends; the code it ended with.
///
/// # Errors
///
/// When a wall cannot be raised, naming which; what they would hold is then never started.
#[cfg(target_os = "linux")]
pub fn stand(command: &str, plan: &str) -> anyhow::Result<ExitCode> {
    let read: Plan = serde_json::from_str(plan)?;
    if command == WARDEN {
        warden::warden(plan, &read)
    } else {
        enclosed::enclosed(&read)
    }
}

/// Only Linux has namespaces.
#[cfg(not(target_os = "linux"))]
pub fn stand(_command: &str, _plan: &str) -> anyhow::Result<ExitCode> {
    anyhow::bail!("the walls around a project's process need Linux")
}
