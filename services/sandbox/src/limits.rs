//! How many files the main process may hold open. Each connection it carries for a project's process
//! takes two, so the few a container starts with would let two projects keep every other from theirs.

/// Raises this process's limit of open files to the most its container allows.
#[cfg(target_os = "linux")]
pub fn raise_open_files() -> anyhow::Result<()> {
    use nix::sys::resource::{Resource, getrlimit, setrlimit};
    let (_, most) = getrlimit(Resource::RLIMIT_NOFILE)?;
    Ok(setrlimit(Resource::RLIMIT_NOFILE, most, most)?)
}

/// Only the tests run elsewhere.
#[cfg(not(target_os = "linux"))]
#[expect(clippy::unnecessary_wraps, reason = "it can fail on Linux")]
pub fn raise_open_files() -> anyhow::Result<()> {
    Ok(())
}
