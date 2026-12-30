//! The route a project's process of `sandbox` says on which runs it still has.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::http::{error, internal};
use crate::ids::{ProjectId, RunId};
use crate::platform::Platform;

use super::super::application::hold_runs;

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new().routes(routes!(held_handler))
}

/// Holds the runs a project's process of `sandbox` still runs, which it says every
/// `HOLD_AGAIN_SECONDS`. A run handed out that nobody holds is queued again, its saved steps answered
/// as they were, and one lost too often fails.
#[utoipa::path(
    post,
    path = "/internal/v1/projects/{project_id}/runs/held",
    operation_id = "holdRuns",
    params(("project_id" = String, Path, format = "uuid")),
    request_body = protocol::HeldRuns,
    security(("project" = [])),
    responses(
        (status = 204, description = "Each that still runs is held; any other is passed over."),
        (status = 400, description = "An id is not a UUID, or there are too many runs.", body = protocol::Error),
        (status = 401, description = "No key, or one that is no caller's and not of a project key's form.", body = protocol::Error),
        (status = 403, description = "Another caller's key: `sandbox`'s, `egress`'s, or another project's own key, which is any key of a project key's form but this project's.", body = protocol::Error),
    ),
)]
async fn held_handler(
    State(platform): State<Platform>,
    Path(project): Path<String>,
    Json(held): Json<protocol::HeldRuns>,
) -> Response {
    let runs: Result<Vec<RunId>, _> = held.runs.iter().map(|run| RunId::parse(run)).collect();
    let (Ok(project), Ok(runs)) = (ProjectId::parse(&project), runs) else {
        return error(StatusCode::BAD_REQUEST, "an id is not a UUID");
    };
    if runs.len() > protocol::HELD_RUNS_MAX {
        return error(StatusCode::BAD_REQUEST, "there are too many runs");
    }
    match hold_runs(&platform.runs, &project, &runs).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(_) => internal(),
    }
}
