//! Handing the filter's listener from the process inside, which loads the filter, to the warden,
//! which hears it, over the pair of sockets between them. Its arrival is how the warden knows that
//! every wall stands.

use std::io::{IoSlice, IoSliceMut};
use std::os::fd::{AsRawFd as _, RawFd};
use std::os::unix::net::UnixStream;

use anyhow::Context as _;
use nix::cmsg_space;
use nix::sys::socket::{ControlMessage, ControlMessageOwned, MsgFlags, recvmsg, sendmsg};

/// What the message holds beside the listener, since an empty one could not be told from an end.
const RAISED: [u8; 1] = [1];

/// Hands `listener` over to the warden, at the other end of `warden`.
pub fn give(warden: &UnixStream, listener: RawFd) -> anyhow::Result<()> {
    let descriptors = [listener];
    let carried = [ControlMessage::ScmRights(&descriptors)];
    let bytes = [IoSlice::new(&RAISED)];
    sendmsg::<()>(
        warden.as_raw_fd(),
        &bytes,
        &carried,
        MsgFlags::empty(),
        None,
    )
    .context("the filter's listener could not be handed over")?;
    Ok(())
}

/// The listener the process at the other end of `inside` hands over once its walls stand; it ends
/// without a word if one does not.
pub fn take(inside: &UnixStream) -> anyhow::Result<RawFd> {
    let mut raised = [0; RAISED.len()];
    let mut bytes = [IoSliceMut::new(&mut raised)];
    let mut space = cmsg_space!([RawFd; 1]);
    let flags = MsgFlags::MSG_CMSG_CLOEXEC;
    let message = recvmsg::<()>(inside.as_raw_fd(), &mut bytes, Some(&mut space), flags)?;
    message
        .cmsgs()?
        .find_map(|carried| match carried {
            ControlMessageOwned::ScmRights(descriptors) => descriptors.first().copied(),
            _ => None,
        })
        .context("the walls do not stand")
}
