//! The control port, in plain HTTP, where a test, or whoever runs the platform, reads what the
//! external system received.

use axum::Router;
use axum::extract::State;
use axum::response::Json;
use axum::routing::get;

use crate::Shared;
use crate::store::Received;

/// The routes of the control port over `shared`.
pub fn router(shared: Shared) -> Router {
    Router::new()
        .route("/ready", get(|| async { "ready" }))
        .route("/received", get(received))
        .with_state(shared)
}

/// `GET /received`: every request it still keeps, oldest first.
async fn received(State(shared): State<Shared>) -> Json<Vec<Received>> {
    Json(shared.store().received())
}
