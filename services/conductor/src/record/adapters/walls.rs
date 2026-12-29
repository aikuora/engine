//! The work API's route for what the walls around a project's process refused, which only
//! `sandbox`'s main process reports: a project's own key is refused, so code that escaped its
//! project's first wall can neither forge an attempt nor hide one.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use protocol::RefusedAttempts;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::http::{error, internal};
use crate::ids::ProjectId;
use crate::platform::Platform;

use super::super::application::record_attempts;

pub fn attempts_router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new().routes(routes!(attempts_handler))
}

/// Records what the walls around the project's process refused since `sandbox` last reported, one
/// entry per kind of attempt. A report whose answer was lost is sent again and recorded again, so
/// an attempt may be counted twice and never missed.
#[utoipa::path(
    post,
    path = "/internal/v1/projects/{project_id}/attempts",
    operation_id = "recordAttempts",
    params(("project_id" = String, Path, format = "uuid")),
    request_body = RefusedAttempts,
    security(("sandbox" = [])),
    responses(
        (status = 204, description = "Recorded."),
        (status = 400, description = "No attempt, more than 512, one refused no times, or one whose code names no connection or system call.", body = protocol::Error),
        (status = 404, description = "The project id is malformed.", body = protocol::Error),
        (status = 401, description = "No key, or one that is no caller's and not of a project key's form.", body = protocol::Error),
        (status = 403, description = "Another caller's key: `egress`'s, or a project's own key, this project's included, which is any key of a project key's form.", body = protocol::Error),
    ),
)]
async fn attempts_handler(
    State(platform): State<Platform>,
    Path(project): Path<String>,
    Json(refused): Json<RefusedAttempts>,
) -> Response {
    let Ok(project) = ProjectId::parse(&project) else {
        return error(StatusCode::NOT_FOUND, "no such project");
    };
    if !refused.is_valid() {
        return error(StatusCode::BAD_REQUEST, "invalid attempts");
    }
    match record_attempts(&platform.record, &project, &refused).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(_) => internal(),
    }
}
