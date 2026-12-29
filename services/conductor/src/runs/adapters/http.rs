//! The platform API's tool calls, each asked and read by the end user whose platform token the
//! request carries.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use garde::Validate;
use protocol::one_of;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;
use utoipa::openapi::schema::Object;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::governance::{TOOL_NAME_MAX, ToolName};
use crate::http::{PlatformError, Sent, internal, json_body, platform_error};
use crate::identity::{Acting, Bearer};
use crate::ids::RunId;
use crate::platform::Platform;

use super::super::application::{
    INVALID, NO_GRANT, NOT_FOUND, RequestError, read_tool_call, refuse_tool_call, request_tool_call,
};
use super::super::domain::{RunState, ToolCallView, holds_nul};

/// A tool call is queued at once; each call its run makes is decided on its own.
fn accepted_states() -> Object {
    one_of(&[RunState::Queued.as_str()])
}

fn tool_call_states() -> Object {
    one_of(&RunState::ALL.map(RunState::as_str))
}

/// A call of one of the project's tools, with its input.
#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = ToolCallRequest, examples(json!({"tool": "add_note", "input": {"text": "hello"}})))]
pub struct ToolCallRequestBody {
    #[garde(length(min = 1, max = TOOL_NAME_MAX))]
    #[schema(min_length = 1, max_length = 64)]
    pub tool: String,
    #[garde(skip)]
    #[schema(value_type = Object)]
    pub input: Value,
}

/// A tool call just accepted, queued to run.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = ToolCallAccepted, examples(
    json!({"id": "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22", "state": "queued"})
))]
pub struct ToolCallAcceptedBody {
    #[schema(format = "uuid")]
    pub id: String,
    #[schema(schema_with = accepted_states)]
    pub state: String,
}

/// A tool call's state, its output once it ran, and, while one of its calls waits for its
/// approval, that approval.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = ToolCall, examples(
    json!({
        "id": "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22",
        "tool": "add_note",
        "state": "succeeded",
        "output": "{\"id\":1,\"text\":\"hello\"}",
        "approval_id": null
    }),
    json!({
        "id": "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22",
        "tool": "add_note",
        "state": "waiting",
        "output": null,
        "approval_id": "9d8e1b52-3f0a-4c6b-a1e7-7f2d5c3b9e10"
    })
))]
pub struct ToolCallBody {
    #[schema(format = "uuid")]
    pub id: String,
    pub tool: String,
    #[schema(schema_with = tool_call_states)]
    pub state: String,
    #[schema(required = true)]
    pub output: Option<String>,
    #[schema(required = true, format = "uuid")]
    pub approval_id: Option<String>,
}

pub fn platform_router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(request_handler))
        .routes(routes!(read_handler))
}

/// Records the refusal of `acting`'s tool call for `reason`, then gives `refused`; a token that no
/// longer counts gets its 401 instead.
async fn refused(
    platform: &Platform,
    acting: &Acting,
    (reason, refused): (&str, Response),
) -> Response {
    match refuse_tool_call(platform, acting, reason).await {
        Ok(()) => refused,
        Err(error) => error.into_response(),
    }
}

/// Asks for a tool call, queued at once; each call its run makes whose Grant classifies it as a
/// write waits there for the approval of the token's person.
#[utoipa::path(
    post,
    path = "/v1/projects/{project_id}/tool-calls",
    operation_id = "requestToolCall",
    params(("project_id" = String, Path, format = "uuid")),
    request_body = ToolCallRequestBody,
    security(("bearer" = [])),
    responses(
        (status = 202, description = "Accepted: queued to run.", body = ToolCallAcceptedBody),
        (status = 400, description = "The body is not one such request, or its input is not a JSON object or holds a NUL character; the refusal is recorded with the token's person.", body = PlatformError),
        (status = 401, description = "No platform token of the project that counts.", body = PlatformError),
        (status = 404, description = "The project has no Grant for the tool; the refusal is recorded with the token's person.", body = PlatformError),
    ),
)]
async fn request_handler(
    State(platform): State<Platform>,
    Bearer(acting): Bearer,
    sent: Sent,
) -> Response {
    let body = match json_body::<ToolCallRequestBody>(sent) {
        Ok(body) => body,
        Err(invalid) => return refused(&platform, &acting, (INVALID, invalid)).await,
    };
    let no_grant = || {
        platform_error(
            StatusCode::NOT_FOUND,
            "the project has no Grant for this tool",
        )
    };
    let tool = ToolName::parse(&body.tool).filter(|_| body.validate().is_ok());
    let Some(tool) = tool else {
        return refused(&platform, &acting, (NO_GRANT, no_grant())).await;
    };
    if !body.input.is_object() || holds_nul(&body.input) {
        let invalid = platform_error(
            StatusCode::BAD_REQUEST,
            "the input must be an object without NUL characters",
        );
        return refused(&platform, &acting, (INVALID, invalid)).await;
    }
    let stores = (&platform.runs, &platform, &platform);
    let accepted = request_tool_call(stores, &acting, (&tool, &body.input)).await;
    match accepted {
        Ok(accepted) => {
            let body = ToolCallAcceptedBody {
                id: accepted.run.to_string(),
                state: accepted.state.as_str().to_owned(),
            };
            (StatusCode::ACCEPTED, Json(body)).into_response()
        }
        Err(RequestError::NoGrant) => no_grant(),
        Err(RequestError::Acting(error)) => error.into_response(),
        Err(RequestError::Store(_)) => internal(),
    }
}

/// Reads the state and output of a tool call the token's person asked for: one whose step the
/// person rejected, or whose approval expired, ended so, and nothing was sent.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/tool-calls/{tool_call_id}",
    operation_id = "readToolCall",
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("tool_call_id" = String, Path, format = "uuid"),
    ),
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The tool call.", body = ToolCallBody),
        (status = 401, description = "No platform token of the project that counts.", body = PlatformError),
        (status = 404, description = "No such tool call of the token's person.", body = PlatformError),
    ),
)]
async fn read_handler(
    State(platform): State<Platform>,
    Bearer(acting): Bearer,
    Path((_, run)): Path<(String, String)>,
) -> Response {
    let not_found = || platform_error(StatusCode::NOT_FOUND, "no such tool call");
    let Ok(run) = RunId::parse(&run) else {
        return refused(&platform, &acting, (NOT_FOUND, not_found())).await;
    };
    match read_tool_call((&platform.runs, &platform), &acting, &run).await {
        Ok(Some(view)) => Json(tool_call_body(&run, view)).into_response(),
        Ok(None) => not_found(),
        Err(error) => error.into_response(),
    }
}

fn tool_call_body(run: &RunId, view: ToolCallView) -> ToolCallBody {
    ToolCallBody {
        id: run.to_string(),
        tool: view.tool,
        state: view.state.as_str().to_owned(),
        output: view.output,
        approval_id: view.approval.map(|approval| approval.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use crate::http::contract::round_trips;

    use super::*;

    #[test]
    fn the_tool_calls_match_the_platform_contract() {
        round_trips::<ToolCallRequestBody>("external/platform.openapi.json", "ToolCallRequest");
        round_trips::<ToolCallAcceptedBody>("external/platform.openapi.json", "ToolCallAccepted");
        round_trips::<ToolCallBody>("external/platform.openapi.json", "ToolCall");
    }

    /// The `maxLength` the schema of `T` declares for `field`.
    fn max_length<T: utoipa::PartialSchema>(field: &str) -> Option<u64> {
        let schema = serde_json::to_value(T::schema()).unwrap();
        schema["properties"][field]["maxLength"].as_u64()
    }

    #[test]
    fn the_schemas_declare_the_limits_conductor_enforces() {
        let tool = u64::try_from(TOOL_NAME_MAX).ok();
        assert_eq!(max_length::<ToolCallRequestBody>("tool"), tool);
    }
}
