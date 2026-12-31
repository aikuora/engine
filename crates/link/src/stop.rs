//! What a program that serves does when it is told to stop, by the SIGTERM that a container's stop
//! or a new version sends. It takes no new connection and ends its event streams, which their
//! clients open again. The other requests under way get their answers, for as long as
//! `UNDER_WAY_LIMIT`, and then the program ends. A container's first process gets no signal that
//! it does not handle, so without this it would go on until it is killed.

use std::future::pending;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::header;
use axum::middleware::map_response_with_state;
use axum::response::Response;
use axum::serve::Listener;
use futures_util::StreamExt as _;
use tokio::runtime::Runtime;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::watch;

/// How long what is under way goes on once the program is told to stop. A stop on one machine kills
/// the program after 2 seconds, and Docker may take almost half of one to see that it ended.
pub const UNDER_WAY_LIMIT: Duration = Duration::from_millis(1_500);
const EVENT_STREAM: &[u8] = b"text/event-stream";

/// Whether the program was told to stop.
#[derive(Clone)]
pub struct Stop {
    told: watch::Receiver<bool>,
    /// Whether something was served, so a request may be under way.
    serves: Arc<AtomicBool>,
}

impl Stop {
    /// A stop, and what tells it by sending `true`.
    #[must_use]
    pub fn new() -> (watch::Sender<bool>, Self) {
        let (tell, told) = watch::channel(false);
        let serves = Arc::default();
        (tell, Self { told, serves })
    }

    /// A stop that nothing tells, for a server that lives as long as the test that starts it.
    #[must_use]
    pub fn never() -> Self {
        Self::new().1
    }

    /// Waits until the program is told to stop.
    pub async fn told(mut self) {
        if self.told.wait_for(|told| *told).await.is_err() {
            // Nothing is left that could tell it.
            pending::<()>().await;
        }
    }

    /// Serves `router` on `listener` until the program is told to stop and every request under way
    /// got its answer.
    ///
    /// # Errors
    ///
    /// When the listener fails.
    pub async fn serve<L>(&self, listener: L, router: Router) -> io::Result<()>
    where
        L: Listener,
        L::Addr: std::fmt::Debug,
    {
        self.serves.store(true, Ordering::Relaxed);
        let router = router.layer(map_response_with_state(self.clone(), ending));
        axum::serve(listener, router)
            .with_graceful_shutdown(self.clone().told())
            .await
    }
}

/// Runs `program` until it ends, or until `UNDER_WAY_LIMIT` after a SIGTERM, which it is told of
/// through its `Stop`. One that serves nothing yet, such as while it waits for its database, ends
/// at once.
///
/// # Errors
///
/// Those of `program`, or that the system gives no thread or no signal.
pub fn run<F, E>(program: impl FnOnce(Stop) -> F) -> Result<(), E>
where
    F: Future<Output = Result<(), E>>,
    E: From<io::Error>,
{
    let runtime = Runtime::new()?;
    let ended = runtime.block_on(async {
        let mut asked = signal(SignalKind::terminate())?;
        let (tell, stop) = Stop::new();
        let serves = Arc::clone(&stop.serves);
        let overdue = async {
            asked.recv().await;
            let _nobody_serves = tell.send(true);
            if serves.load(Ordering::Relaxed) {
                tokio::time::sleep(UNDER_WAY_LIMIT).await;
            }
        };
        tokio::select! {
            ended = program(stop) => ended,
            () = overdue => Ok(()),
        }
    });
    // Without waiting for a blocking task, such as the search for a name that nobody answers.
    runtime.shutdown_background();
    ended
}

/// `response`, whose body ends at `stop` when it is an event stream: such a stream has no end of
/// its own to wait for.
async fn ending(State(stop): State<Stop>, response: Response) -> Response {
    let kind = response.headers().get(header::CONTENT_TYPE);
    if !kind.is_some_and(|kind| kind.as_bytes().starts_with(EVENT_STREAM)) {
        return response;
    }
    response.map(|body| Body::from_stream(body.into_data_stream().take_until(stop.told())))
}

#[cfg(test)]
#[path = "stop_tests.rs"]
mod tests;
