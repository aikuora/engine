//! The root folder a project's process finds: a small one in memory with only what its plan names,
//! each at the path it has outside, two devices and a `/proc` that shows the processes inside and
//! nothing of the machine. Whatever else the container holds does not exist there.

use std::env::set_current_dir;
use std::fs;
use std::io;
use std::os::unix::fs::{chroot, symlink};
use std::path::{Path, PathBuf};

use anyhow::Context as _;
use nix::mount::{MsFlags, mount};

use super::Plan;

/// Where the new root is put together, an empty folder of every Debian image.
const BUILT: &str = "/mnt";
/// Every program and library of the image.
const PROGRAMS: &str = "/usr";
/// The devices a program expects: one that discards, one that gives random bytes.
const DEVICES: [&str; 2] = ["/dev/null", "/dev/urandom"];
/// The root folder holds only empty folders, links and files to put others over.
const SIZE: &str = "size=1m,mode=755";
const NONE: Option<&str> = None;

/// Builds the root folder `plan` describes, in a mount namespace of its own, and enters it for
/// good: what it leaves outside has no path from inside.
pub fn enter(plan: &Plan) -> anyhow::Result<()> {
    // Nothing mounted from here on reaches the container's own folders.
    mount(NONE, "/", NONE, MsFlags::MS_REC | MsFlags::MS_PRIVATE, NONE)
        .context("the mounts could not be made its own")?;
    let narrow = MsFlags::MS_NOSUID | MsFlags::MS_NODEV;
    mount(Some("root"), BUILT, Some("tmpfs"), narrow, Some(SIZE))
        .context("the new root folder could not be made")?;
    fill(plan)?;
    let kept_empty = MsFlags::MS_REMOUNT | MsFlags::MS_RDONLY | narrow;
    mount(NONE, BUILT, NONE, kept_empty, Some(SIZE))
        .context("the new root folder could not be closed to writing")?;
    moved().context("the new root folder could not be entered")
}

/// Shows in the new root what `plan` names, the devices, the links to programs and `/proc`.
fn fill(plan: &Plan) -> anyhow::Result<()> {
    for path in shown(&plan.read) {
        bind(&path, MsFlags::MS_NODEV | MsFlags::MS_RDONLY)?;
    }
    for path in [&plan.kept, &plan.home] {
        bind(path, MsFlags::MS_NODEV)?;
    }
    for device in DEVICES {
        bind(Path::new(device), MsFlags::MS_RDONLY)?;
    }
    links()?;
    processes()
}

/// Puts what was built in the place of the root folder, over the old one.
fn moved() -> io::Result<()> {
    // Docker's own seccomp profile never allows `pivot_root`, so the new root is moved over the old.
    set_current_dir(BUILT)?;
    mount(Some("."), "/", NONE, MsFlags::MS_MOVE, NONE)?;
    chroot(".")?;
    set_current_dir("/")
}

/// The programs of the image and each of `read`, but none inside another, which shows it already.
fn shown(read: &[PathBuf]) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = read.to_vec();
    paths.push(PathBuf::from(PROGRAMS));
    paths.sort();
    let mut shown: Vec<PathBuf> = Vec::new();
    for path in paths {
        if !shown.iter().any(|above| path.starts_with(above)) {
            shown.push(path);
        }
    }
    shown
}

/// `path`, which is absolute, in the new root.
fn built(path: &Path) -> PathBuf {
    Path::new(BUILT).join(path.strip_prefix("/").unwrap_or(path))
}

/// Shows the file or folder at `path` in the new root, at the same path, under `flags`; no program
/// there gives its owner's rights.
fn bind(path: &Path, flags: MsFlags) -> anyhow::Result<()> {
    let to = built(path);
    let shown = || -> anyhow::Result<()> {
        if fs::metadata(path)?.is_dir() {
            fs::create_dir_all(&to)?;
        } else {
            fs::create_dir_all(to.parent().unwrap_or(Path::new(BUILT)))?;
            fs::write(&to, "")?;
        }
        let bound = MsFlags::MS_BIND | MsFlags::MS_REC;
        mount(Some(path), &to, NONE, bound, NONE)?;
        let narrowed = MsFlags::MS_BIND | MsFlags::MS_REMOUNT | MsFlags::MS_NOSUID | flags;
        mount(NONE, &to, NONE, narrowed, NONE)?;
        Ok(())
    };
    shown().with_context(|| format!("`{}` could not be shown inside", path.display()))
}

/// Debian's links from the root folder into its programs, such as `/lib` and `/bin`.
fn links() -> anyhow::Result<()> {
    for entry in fs::read_dir("/").context("the root folder could not be read")? {
        let path = entry?.path();
        let Ok(target) = fs::read_link(&path) else {
            continue;
        };
        if target.starts_with(PROGRAMS.trim_start_matches('/')) || target.starts_with(PROGRAMS) {
            symlink(&target, built(&path))
                .with_context(|| format!("`{}` could not be linked inside", path.display()))?;
        }
    }
    Ok(())
}

/// `/proc` as the process inside sees it: the processes inside, and nothing of the machine.
fn processes() -> anyhow::Result<()> {
    let to = built(Path::new("/proc"));
    fs::create_dir_all(&to)?;
    let flags = MsFlags::MS_NOSUID | MsFlags::MS_NODEV | MsFlags::MS_NOEXEC;
    mount(Some("proc"), &to, Some("proc"), flags, Some("subset=pid"))
        .context("the list of its own processes could not be shown inside")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_shown_folder_holds_is_not_shown_again() {
        let read = [
            "/usr/local/bin/node",
            "/opt/aikuora/compiler",
            "/opt/aikuora/compiler/tool.wit",
            "/opt/aikuora/compilers",
            "/run/secrets/ca",
        ]
        .map(PathBuf::from);
        assert_eq!(
            shown(&read),
            [
                "/opt/aikuora/compiler",
                "/opt/aikuora/compilers",
                "/run/secrets/ca",
                "/usr"
            ]
            .map(PathBuf::from)
        );
    }

    #[test]
    fn a_path_keeps_its_place_in_the_new_root() {
        assert_eq!(built(Path::new("/proc")), Path::new("/mnt/proc"));
    }
}
