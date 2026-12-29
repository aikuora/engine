//! Giving up root, which every process of the walls does before a project's code can run.

use anyhow::Context as _;
use nix::sys::prctl::set_no_new_privs;
use nix::unistd::{Gid, Uid, setgroups, setresgid, setresuid};

/// Becomes `uid` and `gid` alone, with no other group. Leaving root for good also takes every
/// capability, and no program run from here on gives one back.
pub fn become_user((uid, gid): (u32, u32)) -> anyhow::Result<()> {
    let (uid, gid) = (Uid::from_raw(uid), Gid::from_raw(gid));
    let become_it = || {
        setgroups(&[])?;
        setresgid(gid, gid, gid)?;
        setresuid(uid, uid, uid)?;
        set_no_new_privs()
    };
    become_it().context("the privileges could not be given up")
}
