//! What a script asks of the work API: each tool it calls, and the component it goes on with, which
//! its project's process sends before the script waits and reads when another build of the engine
//! takes it up.

use axum::Json;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use protocol::{COMPONENT_MAX_BYTES, SCRIPT_INPUT_MAX_BYTES};
use serde::de::IgnoredAny;
use serde_json::Value;
use utoipa_axum::router::{OpenApiRouter, UtoipaMethodRouterExt};
use utoipa_axum::routes;

use crate::http::{NoComponentSent, SentComponent, component_answer, error, internal};
use crate::ids::{ProjectId, RunId};
use crate::platform::Platform;

use super::super::application::{ScriptError, ask_tool, keep_script_component, script_component};
use super::super::domain::{AskedTool, HandedScript, ToolAnswer, ToolRefusal};

/// The largest body of a tool a script asks to call: its input, escaped as JSON text.
const ASKED_MAX_BYTES: usize = SCRIPT_INPUT_MAX_BYTES * 6 + 4096;

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(tool_handler).layer(DefaultBodyLimit::max(ASKED_MAX_BYTES)))
        .routes(routes!(keep_handler).layer(DefaultBodyLimit::max(COMPONENT_MAX_BYTES)))
        .routes(routes!(component_handler))
}

/// A script handed out, as the contract writes it.
pub fn script_body(script: HandedScript) -> protocol::ScriptWork {
    protocol::ScriptWork {
        text: script.text,
        tools: script.tools,
        unix_seconds: script.unix_seconds,
        seed: URL_SAFE_NO_PAD.encode(script.seed),
        component_sha256: script.component_sha256,
        component_kept: script.component_kept,
    }
}

/// Why a refused `tool` did not run, as its script reads it.
pub(super) fn told(refusal: ToolRefusal, tool: &str) -> String {
    let tool: String = tool.chars().take(64).collect();
    match refusal {
        ToolRefusal::NotOffered => format!("{tool} is not a tool of this agent"),
        ToolRefusal::NoGrant => format!("{tool} has no Grant"),
        ToolRefusal::InvalidInput => {
            format!("the input of {tool} is not a JSON object it can take")
        }
        ToolRefusal::TooManyCalls => "the script called too many tools".to_owned(),
    }
}

/// `output` when it is JSON, or the JSON text that says it, since a script reads JSON.
pub(super) fn as_json(output: String) -> String {
    match serde_json::from_str::<IgnoredAny>(&output) {
        Ok(_) => output,
        Err(_) => Value::String(output).to_string(),
    }
}

fn decision(answer: ToolAnswer, tool: &str) -> protocol::ToolDecision {
    let (decision, output) = match answer {
        ToolAnswer::Going => ("going", None),
        ToolAnswer::Wait => ("wait", None),
        ToolAnswer::Returned(output) => ("returned", Some(as_json(output))),
        ToolAnswer::Failed(output) => ("failed", Some(output)),
        ToolAnswer::Refused(refusal) => ("failed", Some(told(refusal, tool))),
        ToolAnswer::Diverged => ("diverged", None),
    };
    protocol::ToolDecision {
        decision: decision.to_owned(),
        output,
    }
}

/// Answers a tool a running script asks to call, by its place among the script's calls: `going` once
/// its run is queued, for the person the script acts for, when the tool is one its agent offered and
/// every endpoint it uses has a Grant that applies, and while that run goes on; `wait` while it waits
/// for its approval, which ends the script's attempt; `returned` or `failed` once it ended, or for a
/// call refused; `diverged` for a call that differs from the one saved at its place. The same call
/// asked again starts nothing. A refusal is recorded with the person, within the record's cap.
#[utoipa::path(
    post,
    path = "/internal/v1/projects/{project_id}/runs/{run_id}/script-calls",
    operation_id = "askTool",
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("run_id" = String, Path, format = "uuid"),
    ),
    request_body = protocol::AskedTool,
    security(("project" = [])),
    responses(
        (status = 200, description = "How the tool goes.", body = protocol::ToolDecision),
        (status = 400, description = "The tool's input is over its limit.", body = protocol::Error),
        (status = 409, description = "No such script is running.", body = protocol::Error),
        (status = 401, description = "No key, or one that is no caller's and not of a project key's form.", body = protocol::Error),
        (status = 403, description = "Another caller's key: `sandbox`'s, `egress`'s, or another project's own key, which is any key of a project key's form but this project's.", body = protocol::Error),
    ),
)]
async fn tool_handler(
    State(platform): State<Platform>,
    Path((project, run)): Path<(String, String)>,
    Json(asked): Json<protocol::AskedTool>,
) -> Response {
    let Some((project, run)) = ids(&project, &run) else {
        return conflict(&ScriptError::NotRunning);
    };
    if asked.input.len() > SCRIPT_INPUT_MAX_BYTES {
        return error(
            StatusCode::BAD_REQUEST,
            "the tool's input is over its limit",
        );
    }
    let call = AskedTool::read(asked.sequence, &asked.tool, &asked.input);
    let ports = (&platform.runs, &platform, &platform);
    match ask_tool(ports, (&project, &run), &call).await {
        Ok(answer) => Json(decision(answer, &asked.tool)).into_response(),
        Err(refusal) => conflict(&refusal),
    }
}

/// Keeps the component a running script began with, so it may wait and go on after an update of the
/// engine: only the one whose SHA-256 the script's first hand-out fixed, and never in place of one
/// kept. It is removed once no unfinished script of the project needs it.
#[utoipa::path(
    put,
    path = "/internal/v1/projects/{project_id}/runs/{run_id}/script-component",
    operation_id = "keepScriptComponent",
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("run_id" = String, Path, format = "uuid"),
    ),
    request_body(content(("application/wasm")), description = "The component's bytes, at most 64 MiB."),
    security(("project" = [])),
    responses(
        (status = 204, description = "Kept."),
        NoComponentSent,
        (status = 409, description = "No such script is running, or it began with another component.", body = protocol::Error),
        (status = 401, description = "No key, or one that is no caller's and not of a project key's form.", body = protocol::Error),
        (status = 403, description = "Another caller's key: `sandbox`'s, `egress`'s, or another project's own key, which is any key of a project key's form but this project's.", body = protocol::Error),
    ),
)]
async fn keep_handler(
    State(platform): State<Platform>,
    Path((project, run)): Path<(String, String)>,
    SentComponent(component): SentComponent,
) -> Response {
    let Some((project, run)) = ids(&project, &run) else {
        return conflict(&ScriptError::NotRunning);
    };
    match keep_script_component(&platform.runs, (&project, &run), &component).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(refusal) => conflict(&refusal),
    }
}

/// The component kept for a running script, which it goes on with once its SHA-256 is the one the
/// script's work names.
#[utoipa::path(
    get,
    path = "/internal/v1/projects/{project_id}/runs/{run_id}/script-component",
    operation_id = "scriptComponent",
    security(("project" = [])),
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("run_id" = String, Path, format = "uuid"),
    ),
    responses(
        (status = 200, description = "The component's bytes.", content(("application/wasm"))),
        (status = 401, description = "No key, or one that is no caller's and not of a project key's form.", body = protocol::Error),
        (status = 403, description = "Another caller's key: `sandbox`'s, `egress`'s, or another project's own key, which is any key of a project key's form but this project's.", body = protocol::Error),
        (status = 404, description = "No such script is running, or none is kept for it.", body = protocol::Error),
    ),
)]
async fn component_handler(
    State(platform): State<Platform>,
    Path((project, run)): Path<(String, String)>,
) -> Response {
    let none = "no component is kept for the script";
    match ids(&project, &run) {
        Some((project, run)) => {
            component_answer(script_component(&platform.runs, &project, &run).await, none)
        }
        None => error(StatusCode::NOT_FOUND, none),
    }
}

/// The project and run a path names, when both are ids.
pub(super) fn ids(project: &str, run: &str) -> Option<(ProjectId, RunId)> {
    Some((ProjectId::parse(project).ok()?, RunId::parse(run).ok()?))
}

pub(super) fn conflict(refusal: &ScriptError) -> Response {
    match refusal {
        ScriptError::Store(_) => internal(),
        refused => error(StatusCode::CONFLICT, refused.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_s_output_reaches_a_script_as_json_with_every_digit() {
        assert_eq!(as_json("[1.10]".to_owned()), "[1.10]");
        assert_eq!(as_json("plain".to_owned()), "\"plain\"");
        assert_eq!(as_json(String::new()), "\"\"");
    }
}
