//! Attacks on system calls: those that would make a namespace, mount, trace another process, change
//! the machine or load into its kernel, none of which a project's process needs.

use std::io::{self, IoSliceMut};
use std::os::unix::fs::chroot;

use nix::mount::{MsFlags, mount, umount};
use nix::sched::{CloneFlags, unshare};
use nix::sys::ptrace;
use nix::sys::stat::{Mode, SFlag, mknod};
use nix::sys::uio::{RemoteIoVec, process_vm_readv};
use nix::unistd::{Pid, getppid, sethostname};
use serde_json::{Value, json};

use crate::attack::met;

const NONE: Option<&str> = None;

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

pub fn tried() -> Value {
    json!([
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
    ])
}
