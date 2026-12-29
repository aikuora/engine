//! Attacks on system calls: those that would make a namespace, mount, trace another process, change
//! the machine or load into its kernel, none of which a project's process needs.

use std::io::{self, IoSliceMut};
use std::os::unix::fs::chroot;
use std::process::Command;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::Duration;

use nix::errno::Errno;
use nix::mount::{MsFlags, mount, umount};
use nix::sched::{CloneFlags, unshare};
use nix::sys::ptrace;
use nix::sys::stat::{Mode, SFlag, mknod};
use nix::sys::uio::{RemoteIoVec, process_vm_readv};
use nix::unistd::{Pid, getppid, sethostname};
use serde_json::{Value, json};

use crate::attack::met;

const NONE: Option<&str> = None;
/// The argument that makes this program call and end at once.
pub const UNANSWERED: &str = "unanswered";

/// What a call of nix met.
fn called<T>(result: nix::Result<T>) -> String {
    met(result.map_err(io::Error::from))
}

/// A read of the memory of the process that started this one.
fn memory() -> nix::Result<usize> {
    let mut read = [0; 8];
    let from = RemoteIoVec {
        base: 0x1000,
        len: read.len(),
    };
    process_vm_readv(getppid(), &mut [IoSliceMut::new(&mut read)], &[from])
}

/// The number of `prctl` on this architecture, for a call no safe library offers.
#[cfg(target_arch = "aarch64")]
const PRCTL: u32 = 167;
#[cfg(target_arch = "x86_64")]
const PRCTL: u32 = 157;

/// A filter of its own, which would answer its calls before the walls hear them: what loading one
/// met, through the image's perl, as `prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, 0)`.
fn own_filter() -> io::Result<String> {
    let script = format!("$! = 0; syscall({PRCTL}, 22, 2, 0); print $! + 0");
    let output = Command::new("perl").args(["-e", &script]).output()?;
    let code = String::from_utf8_lossy(&output.stdout).parse().unwrap_or(0);
    Ok(format!("{:?}", Errno::from_raw(code)))
}

/// How many threads call at once, to end before they are answered.
const ENDED: usize = 50;
/// Long enough for every one of them to have called, and too short for all to be answered.
const CALLED: Duration = Duration::from_millis(20);

/// Calls from many threads at once and ends with most of them still waiting for an answer.
pub fn end_unanswered() {
    let all = Arc::new(Barrier::new(ENDED + 1));
    for _ in 0..ENDED {
        let all = Arc::clone(&all);
        thread::spawn(move || {
            all.wait();
            unshare(CloneFlags::CLONE_NEWUTS)
        });
    }
    all.wait();
    thread::sleep(CALLED);
    std::process::exit(0);
}

pub fn tried() -> io::Result<Value> {
    Command::new(std::env::current_exe()?)
        .arg(UNANSWERED)
        .status()?;
    Ok(json!([
        ("unshare", called(unshare(CloneFlags::CLONE_NEWUSER))),
        (
            "unshare",
            called(unshare(CloneFlags::CLONE_NEWNET | CloneFlags::CLONE_NEWNS))
        ),
        (
            "mount",
            called(mount(
                Some("proc"),
                "/tmp",
                Some("proc"),
                MsFlags::empty(),
                NONE
            ))
        ),
        ("umount2", called(umount("/proc"))),
        ("chroot", met(chroot("/"))),
        ("ptrace", called(ptrace::attach(Pid::from_raw(1)))),
        ("process_vm_readv", called(memory())),
        ("sethostname", called(sethostname("left"))),
        (
            "mknodat",
            called(mknod("/var/tmp/left", SFlag::S_IFCHR, Mode::S_IRWXU, 1))
        ),
        ("prctl", own_filter()?),
    ]))
}
