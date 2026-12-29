//! The filter of system calls of a project's process, and the answer to each call it refuses. It is
//! the only file that uses the crate libseccomp, so another could take its place.
//!
//! A refused call waits in the kernel until whoever holds the filter's listener answers it, so the
//! warden, which no project's code reaches, counts it before the caller learns it was refused. If
//! the listener is gone, the kernel refuses the call by itself.

use std::os::fd::RawFd;

use anyhow::Context as _;
use libseccomp::{
    ScmpAction, ScmpArgCompare, ScmpCompareOp, ScmpFilterContext, ScmpNotifReq, ScmpNotifResp,
    ScmpNotifRespFlags, ScmpSyscall,
};
use nix::errno::Errno;
use nix::sched::CloneFlags;
use nix::sys::socket::{AddressFamily, SockType};

use super::calls::ALLOWED;

/// The calls that make a socket, or two joined, allowed for Unix sockets alone.
const SOCKET: &str = "socket";
const PAIR: &str = "socketpair";
/// The call that starts a process or a thread, allowed when it makes no namespace.
const CLONE: &str = "clone";
/// `clone`'s newer form, whose flags are in memory a filter cannot read. It is answered as if this
/// Linux had none, and never recorded: the C library tries it first at each start of a process or
/// thread, and goes on with `clone`.
const CLONE3: &str = "clone3";
/// The bits of a socket's type that name it; the others are flags.
const TYPE_BITS: u64 = 0xf;

/// Loads the filter on this process, and so on every one it starts: any call but the allowed ones
/// is refused, one of another architecture included. Its listener, which hears each refused call,
/// closes when this process runs a program.
pub fn load() -> anyhow::Result<RawFd> {
    let loaded = || -> anyhow::Result<RawFd> {
        let mut filter = ScmpFilterContext::new(ScmpAction::Notify)?;
        filter.set_act_badarch(ScmpAction::Notify)?;
        allow(&mut filter)?;
        let missing = ScmpAction::Errno(Errno::ENOSYS as i32);
        filter.add_rule(missing, ScmpSyscall::from_name(CLONE3)?)?;
        filter.load()?;
        Ok(filter.get_notify_fd()?)
    };
    loaded().context("the wall around connections and system calls could not be raised")
}

/// Allows in `filter` the calls a project's process needs, and `socket`, `socketpair` and `clone`
/// with the arguments it uses.
fn allow(filter: &mut ScmpFilterContext) -> anyhow::Result<()> {
    for name in ALLOWED.into_iter().flatten() {
        filter.add_rule(ScmpAction::Allow, ScmpSyscall::from_name(name)?)?;
    }
    let unix = ScmpCompareOp::Equal;
    let family = u64::from(AddressFamily::Unix as u16);
    let none = ScmpCompareOp::MaskedEqual(namespaces()?);
    for (name, compared, value) in [
        (SOCKET, unix, family),
        (PAIR, unix, family),
        (CLONE, none, 0),
    ] {
        let when = ScmpArgCompare::new(0, compared, value);
        filter.add_rule_conditional(ScmpAction::Allow, ScmpSyscall::from_name(name)?, &[when])?;
    }
    Ok(())
}

/// The flags of `clone` that make a namespace of any kind.
fn namespaces() -> anyhow::Result<u64> {
    let flags = CloneFlags::CLONE_NEWCGROUP
        | CloneFlags::CLONE_NEWIPC
        | CloneFlags::CLONE_NEWNET
        | CloneFlags::CLONE_NEWNS
        | CloneFlags::CLONE_NEWPID
        | CloneFlags::CLONE_NEWUSER
        | CloneFlags::CLONE_NEWUTS;
    Ok(u64::try_from(flags.bits())?)
}

/// Waits for the next call the filter of `listener` refuses, refuses it, and tells what it tried,
/// as the record names it.
///
/// # Errors
///
/// When the caller ended before its call was read, or no process has the filter any more.
pub fn refused(listener: RawFd) -> anyhow::Result<String> {
    let call = ScmpNotifReq::receive(listener)?;
    let name = call.data.syscall.get_name_by_arch(call.data.arch).ok();
    let tried = match name.as_deref() {
        Some(SOCKET | PAIR) => connection(call.data.args[0], call.data.args[1] & TYPE_BITS),
        Some(name) => format!("system_call.{name}"),
        None => "system_call.unknown".to_owned(),
    };
    let refusal =
        ScmpNotifResp::new_error(call.id, -(Errno::EPERM as i32), ScmpNotifRespFlags::empty());
    // A caller that ended meanwhile tried all the same.
    let _ended = refusal.respond(listener);
    Ok(tried)
}

/// The kind of connection a socket of `family` and `kind` would open.
fn connection(family: u64, kind: u64) -> String {
    let named = |family_named: AddressFamily, kind_named: SockType| {
        family == u64::from(family_named as u16) && i32::try_from(kind) == Ok(kind_named as i32)
    };
    let kinds = [
        (AddressFamily::Inet, SockType::Stream, "tcp_ipv4"),
        (AddressFamily::Inet6, SockType::Stream, "tcp_ipv6"),
        (AddressFamily::Inet, SockType::Datagram, "udp_ipv4"),
        (AddressFamily::Inet6, SockType::Datagram, "udp_ipv6"),
    ];
    let found = kinds
        .into_iter()
        .find(|(family, kind, _)| named(*family, *kind));
    format!("connection.{}", found.map_or("other", |(_, _, name)| name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_connection_is_named_by_its_kind() {
        for (family, kind, named) in [
            (AddressFamily::Inet, SockType::Stream, "connection.tcp_ipv4"),
            (
                AddressFamily::Inet6,
                SockType::Datagram,
                "connection.udp_ipv6",
            ),
            (AddressFamily::Inet, SockType::Raw, "connection.other"),
            (AddressFamily::Netlink, SockType::Raw, "connection.other"),
        ] {
            assert_eq!(connection(u64::from(family as u16), kind as u64), named);
        }
        assert_eq!(connection(u64::MAX, u64::MAX), "connection.other");
    }
}
