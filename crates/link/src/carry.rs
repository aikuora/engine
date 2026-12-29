//! Carrying what connects at a Unix socket to the one unit a base URL names, for a process that has
//! no network: bytes only, so the TLS its client speaks goes from it to the unit, and whoever
//! carries it reads none of it.

use std::sync::Arc;
use std::time::Duration;

use tokio::io::copy_bidirectional;
use tokio::net::{TcpStream, UnixListener, UnixStream};
use tokio::sync::Semaphore;
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::{sleep, timeout};

use crate::{CALL_TIME_LIMIT, ClientError, Url, base_url};

/// How long to wait before taking another connection when one could not be taken.
const RETRY: Duration = Duration::from_millis(10);

/// The connections taken at one socket, all closed when this is dropped.
#[derive(Debug)]
pub struct Carrier(AbortHandle);

impl Carrier {
    /// Takes each connection at `socket` and carries it to the unit at `base`, such as
    /// `https://conductor:8081`, and nowhere else. A connection holds one of `at_once` while it
    /// lasts, and the ones past them wait at the socket.
    ///
    /// # Errors
    ///
    /// When `base` is not an http or https URL.
    pub fn start(
        socket: UnixListener,
        base: &str,
        at_once: Arc<Semaphore>,
    ) -> Result<Self, ClientError> {
        let unit =
            unit_of(&base_url(base)?).ok_or_else(|| ClientError::InvalidBase(base.into()))?;
        let taking = tokio::spawn(take(socket, unit, at_once));
        Ok(Self(taking.abort_handle()))
    }
}

impl Drop for Carrier {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// The host and port `base` names.
fn unit_of(base: &Url) -> Option<(String, u16)> {
    let host = base.host_str()?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    Some((host.to_owned(), base.port_or_known_default()?))
}

/// Takes connections until it is aborted, which ends each one it carries.
async fn take(socket: UnixListener, unit: (String, u16), at_once: Arc<Semaphore>) {
    let mut carried = JoinSet::new();
    // It is never closed, so a permit always comes.
    while let Ok(permit) = Arc::clone(&at_once).acquire_owned().await {
        while carried.try_join_next().is_some() {}
        let Ok((inside, _)) = socket.accept().await else {
            sleep(RETRY).await;
            continue;
        };
        let unit = unit.clone();
        carried.spawn(async move {
            carry(inside, unit).await;
            drop(permit);
        });
    }
}

/// Carries `inside`'s bytes to `unit` and back until both ends close, or one fails, which closes
/// the other: its client sees a connection lost, as it would with no one between.
#[expect(
    clippy::disallowed_methods,
    reason = "the one connection a process with no network has, to the unit the operator configured"
)]
async fn carry(mut inside: UnixStream, (host, port): (String, u16)) {
    let connecting = TcpStream::connect((host.as_str(), port));
    let Ok(Ok(mut outside)) = timeout(CALL_TIME_LIMIT, connecting).await else {
        return;
    };
    let _latency = outside.set_nodelay(true);
    let _closed = copy_bidirectional(&mut inside, &mut outside).await;
}
