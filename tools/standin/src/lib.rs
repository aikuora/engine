//! The stand-in system: it stands in for the external system of any connector, so one no real
//! system is behind yet has something to call. It keeps what it is sent in memory and answers it
//! back, and tells on its control port what it received. It never reads a request's headers, so it
//! can neither keep nor show the credential one carries.

mod control;
mod store;
mod system;

use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::net::TcpListener;

use store::Store;

/// What both ports share: one store, in which a request is received and answered at once.
#[derive(Clone, Default)]
struct Shared(Arc<Mutex<Store>>);

impl Shared {
    fn store(&self) -> MutexGuard<'_, Store> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Serves the external system on `system` and the control port on `control`, over one empty
/// store, until either fails.
///
/// # Errors
///
/// When a listener fails.
pub async fn serve(system: TcpListener, control: TcpListener) -> io::Result<()> {
    let shared = Shared::default();
    tokio::try_join!(
        async { axum::serve(system, system::router(shared.clone())).await },
        async { axum::serve(control, control::router(shared.clone())).await },
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
