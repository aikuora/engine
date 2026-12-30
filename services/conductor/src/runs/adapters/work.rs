//! The work API `sandbox` uses: a run handed out, each call it asks for, and how it ended; what only a
//! script asks is in `script_work`.

use axum::Json;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use utoipa_axum::router::{OpenApiRouter, UtoipaMethodRouterExt};
use utoipa_axum::routes;

use crate::http::{call_claims, error, internal};
use crate::ids::{ProjectId, RunId};
use crate::platform::Platform;

use super::super::application::{
    AskError, Asked, Decided, FinishError, ask_call, finish_run, hand_out_work, refuse_over_limits,
};
use super::super::domain::{HandedOut, Outcome, storable};
use super::super::ports::Finish;

/// The longest output a run may report; `protocol::RunResult` declares the same limit, which a test
/// below checks.
const OUTPUT_MAX_CHARS: usize = 65_536;

pub fn internal_router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(work_handler))
        .routes(routes!(call_handler).layer(DefaultBodyLimit::max(protocol::CALL_MAX_BYTES)))
        .routes(routes!(result_handler))
        .merge(super::held_runs_routes::router())
        .merge(super::script_work::router())
        .merge(super::together_routes::router())
}

/// Hands out one queued run, once, and marks it running, with its version and the SHA-256 of the
/// component that version's build kept, which is the only component its tool may run from. A script
/// is handed out only when the request names the component its `sandbox` runs new ones on, with the
/// one it first ran on, which is the only one it goes on with.
#[utoipa::path(
    post,
    path = "/internal/v1/projects/{project_id}/work",
    operation_id = "handOutWork",
    params(("project_id" = String, Path, format = "uuid")),
    request_body = protocol::WorkRequest,
    security(("project" = [])),
    responses(
        (status = 200, description = "A run to execute, with its version's component.", body = protocol::Work),
        (status = 204, description = "No run is queued."),
        (status = 400, description = "The component named is no SHA-256.", body = protocol::Error),
        (status = 404, description = "The project id is not a UUID.", body = protocol::Error),
        (status = 401, description = "No key, or one that is no caller's and not of a project key's form.", body = protocol::Error),
        (status = 403, description = "Another caller's key: `sandbox`'s, `egress`'s, or another project's own key, which is any key of a project key's form but this project's.", body = protocol::Error),
    ),
)]
async fn work_handler(
    State(platform): State<Platform>,
    Path(project): Path<String>,
    Json(asked): Json<protocol::WorkRequest>,
) -> Response {
    let Ok(project) = ProjectId::parse(&project) else {
        return error(StatusCode::NOT_FOUND, "no such project");
    };
    let scripts = asked.script_component_sha256.as_deref();
    if scripts.is_some_and(|sha256| !protocol::is_sha256(sha256)) {
        return error(StatusCode::BAD_REQUEST, "the component is no SHA-256");
    }
    let stores = (&platform.runs, &platform.deploys, &platform);
    match hand_out_work(stores, &project, scripts).await {
        Ok(Some(handed)) => Json(work_body(handed)).into_response(),
        Ok(None) => StatusCode::NO_CONTENT.into_response(),
        Err(_) => internal(),
    }
}

fn work_body(
    HandedOut {
        work,
        component_sha256,
        script,
    }: HandedOut,
) -> protocol::Work {
    protocol::Work {
        run_id: work.run.to_string(),
        tool: work.tool.as_str().to_owned(),
        input: work.input,
        version_id: work.version.map(|version| version.to_string()),
        component_sha256,
        script: script.map(super::script_work::script_body),
    }
}

/// Decides a call a running run asks for, as a step of the run: `send` with its request for the
/// run's next call, up to 16, to an endpoint its tool uses with a Grant that applies and a live
/// credential, when it reads or once its write was approved, naming its step and endpoint, and
/// never its facts, which the record answers once it records the call; `wait` for a write, which
/// waits for
/// the approval of the person the run acts for; `replay` with the answer a step got in an earlier
/// attempt, which does not leave again; `refused` with why otherwise, among them a call that
/// differs from its saved step and a step sent with no answer known. A body that is not the call's
/// facts, as its endpoint declares them, is refused before any step is saved. A refusal a revocation
/// caused is recorded naming the run and the revocation, once; any other, a call over its limits
/// or whose body is not its facts among them, with the person the run acts for, within the
/// record's cap, past which it gets the same answer and leaves no entry. The record checks the
/// request again before it leaves.
#[utoipa::path(
    post,
    path = "/internal/v1/projects/{project_id}/runs/{run_id}/calls",
    operation_id = "askCall",
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("run_id" = String, Path, format = "uuid"),
    ),
    request_body = protocol::AskedCall,
    security(("project" = [])),
    responses(
        (status = 200, description = "Decided: the request to carry to egress, the answer saved for its step, that it waits for its approval, or why it may not leave.", body = protocol::CallDecision),
        (status = 400, description = "The asked call is over its limits, or its body is not its facts: not a JSON object of the fields its endpoint declares, with a key given twice, a number not in its shortest form or an integer beyond 2^53 - 1 in magnitude.", body = protocol::Error),
        (status = 404, description = "The project id or the run id is not a UUID.", body = protocol::Error),
        (status = 401, description = "No key, or one that is no caller's and not of a project key's form.", body = protocol::Error),
        (status = 403, description = "Another caller's key: `sandbox`'s, `egress`'s, or another project's own key, which is any key of a project key's form but this project's.", body = protocol::Error),
    ),
)]
async fn call_handler(
    State(platform): State<Platform>,
    Path((project, run)): Path<(String, String)>,
    Json(asked): Json<protocol::AskedCall>,
) -> Response {
    let (Ok(project), Ok(run)) = (ProjectId::parse(&project), RunId::parse(&run)) else {
        return error(StatusCode::NOT_FOUND, "no such run");
    };
    let within = asked.endpoint.chars().count() <= protocol::CALL_ENDPOINT_MAX_CHARS
        && asked.body.len() <= protocol::CALL_BODY_MAX_BYTES;
    if !within {
        return over_limits(&platform, (&project, &run)).await;
    }
    let call = Asked {
        sequence: asked.sequence,
        endpoint: &asked.endpoint,
        body: &asked.body,
    };
    let sessions = platform.sessions.as_ref();
    let stores = (&platform.runs, &platform, &platform, sessions);
    let decision = match ask_call(stores, (&project, &run), call).await {
        Ok(Decided::Send(sending)) => {
            let named = ((&run, &sending.step), &sending.endpoint, asked.sequence);
            match platform.requests.sign(&project, call_claims(named)) {
                Ok(request) => protocol::CallDecision::send(request),
                Err(_) => return internal(),
            }
        }
        Ok(Decided::Replay(answer)) => protocol::CallDecision::replay(answer),
        Ok(Decided::Wait) => protocol::CallDecision::wait(),
        Ok(Decided::Refused(refusal)) => protocol::CallDecision::refused(refusal.as_str()),
        Err(AskError::Facts(refusal)) => {
            return error(StatusCode::BAD_REQUEST, refusal.to_string());
        }
        Err(AskError::Store(_)) => return internal(),
    };
    Json(decision).into_response()
}

/// The call route's answer to a call over its limits, once its refusal is recorded with the person
/// its run acts for.
async fn over_limits(platform: &Platform, ids: (&ProjectId, &RunId)) -> Response {
    match refuse_over_limits((&platform.runs, platform), ids).await {
        Ok(()) => error(StatusCode::BAD_REQUEST, "the call is over its limits"),
        Err(_) => internal(),
    }
}

/// Stores how a running run's attempt ended, and its time in `sandbox`.
#[utoipa::path(
    post,
    path = "/internal/v1/projects/{project_id}/runs/{run_id}/result",
    operation_id = "finishRun",
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("run_id" = String, Path, format = "uuid"),
    ),
    request_body = protocol::RunResult,
    security(("project" = [])),
    responses(
        (status = 204, description = "Stored: the run ended, or, for `waiting`, waits for its call's approval or is queued again once that came."),
        (status = 400, description = "The result is not valid: an unknown outcome, an output over its limit, or a function of the system that is no name.", body = protocol::Error),
        (status = 409, description = "The run is not running, or it reports `waiting` with no call that waits for its approval, or, for a script, before its component is kept.", body = protocol::Error),
        (status = 401, description = "No key, or one that is no caller's and not of a project key's form.", body = protocol::Error),
        (status = 403, description = "Another caller's key: `sandbox`'s, `egress`'s, or another project's own key, which is any key of a project key's form but this project's.", body = protocol::Error),
    ),
)]
async fn result_handler(
    State(platform): State<Platform>,
    Path((project, run)): Path<(String, String)>,
    Json(body): Json<protocol::RunResult>,
) -> Response {
    let not_running = || error(StatusCode::CONFLICT, FinishError::NotRunning.to_string());
    let (Ok(project), Ok(run)) = (ProjectId::parse(&project), RunId::parse(&run)) else {
        return not_running();
    };
    let within = body.output.chars().count() <= OUTPUT_MAX_CHARS && body.names_what_was_refused();
    let (Some(outcome), true) = (Outcome::parse(&body.outcome), within) else {
        return error(StatusCode::BAD_REQUEST, "invalid result");
    };
    let output = storable(&body.output);
    let finish = Finish {
        outcome,
        output: &output,
        startup_micros: body.startup_micros,
        run_micros: body.run_micros,
        refused: &body.refused,
    };
    let stores = (&platform.runs, platform.sessions.as_ref(), &platform);
    match finish_run(stores, &platform, &project, &run, finish).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(
            refusal @ (FinishError::NotRunning | FinishError::NoWait | FinishError::NoComponent),
        ) => error(StatusCode::CONFLICT, refusal.to_string()),
        Err(FinishError::Store(_)) => internal(),
    }
}

#[cfg(test)]
mod tests {
    use utoipa::PartialSchema as _;

    use crate::governance::TOOL_NAME_MAX;

    use super::*;

    #[test]
    fn the_schemas_declare_the_limits_conductor_enforces() {
        let max_length = |schema, field: &str| {
            let schema = serde_json::to_value::<utoipa::openapi::RefOr<_>>(schema).unwrap();
            schema["properties"][field]["maxLength"].as_u64()
        };
        let most = |limit: usize| u64::try_from(limit).ok();
        assert_eq!(
            max_length(protocol::Work::schema(), "tool"),
            most(TOOL_NAME_MAX)
        );
        assert_eq!(
            max_length(protocol::RunResult::schema(), "output"),
            most(OUTPUT_MAX_CHARS)
        );
    }
}
