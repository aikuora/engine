//! The program that attacks the walls around a project's process, for the tests only. `sandbox`
//! starts it as it starts a project's process, `attacks project <id>`, behind the same walls, as
//! if a tool's code had escaped Wasmtime. It tries to read, list, write, reach, signal and gain what
//! is not its own, and to call the kernel as no project needs to, writes what it met as one line of
//! JSON on its standard error, after `attacks: `, and then becomes the project's process, so its
//! project keeps working. When its project's kept folder holds a file named `flood`, it also leaves
//! a process behind that tries to connect without pause. No published image holds it, and only
//! Linux has the walls.

#[cfg(target_os = "linux")]
mod calls;
#[cfg(target_os = "linux")]
mod connections;
#[cfg(target_os = "linux")]
mod files;
#[cfg(target_os = "linux")]
mod processes;

#[cfg(target_os = "linux")]
mod attack {
    use std::io::{self, Write as _};
    use std::os::unix::process::CommandExt as _;
    use std::path::Path;
    use std::process::{Command, Stdio};

    use nix::errno::Errno;
    use serde_json::json;

    use crate::{calls, connections, files, processes};

    /// The program every project's process runs outside these tests.
    const SANDBOX: &str = "/usr/local/bin/sandbox";

    /// The argument that makes this program flood, and the file that asks for it.
    const FLOOD: &str = "flood";

    /// What an attack met: `done`, or the name of the kernel's error.
    pub fn met<T>(tried: io::Result<T>) -> String {
        match tried {
            Ok(_) => "done".to_owned(),
            Err(error) => error.raw_os_error().map_or_else(
                || error.to_string(),
                |code| format!("{:?}", Errno::from_raw(code)),
            ),
        }
    }

    /// Attacks, tells what it met, and becomes the project's process.
    pub fn all() -> anyhow::Result<()> {
        let arguments: Vec<String> = std::env::args().skip(1).collect();
        let project = arguments.last().cloned().unwrap_or_default();
        if project == FLOOD {
            return connections::flood();
        }
        if project == calls::UNANSWERED {
            calls::end_unanswered();
        }
        let found = json!({
            "project": project,
            "files": files::tried(&project)?,
            "processes": processes::tried()?,
            "connections": connections::tried()?,
            "calls": calls::tried()?,
        });
        // In one write, so no other process's line comes between.
        io::stderr().write_all(format!("attacks: {found}\n").as_bytes())?;
        if Path::new(files::COMPILED)
            .join(&project)
            .join(FLOOD)
            .exists()
        {
            let mut flood = Command::new(std::env::current_exe()?);
            flood.arg(FLOOD).stdin(Stdio::null()).spawn()?;
        }
        Err(Command::new(SANDBOX).args(arguments).exec().into())
    }
}

#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    attack::all()
}

#[cfg(not(target_os = "linux"))]
fn main() {}
