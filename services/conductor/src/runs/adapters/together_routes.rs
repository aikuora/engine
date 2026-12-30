//! The route a script asks on for a tool with many inputs at once.

use axum::Json;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use protocol::{TOGETHER_INPUTS_MAX_BYTES, TOGETHER_OUTCOMES_MAX_BYTES, TogetherOutcome};
use serde_json::Value;
use utoipa_axum::router::{OpenApiRouter, UtoipaMethodRouterExt};
use utoipa_axum::routes;

use crate::http::error;
use crate::platform::Platform;

use super::super::application::{ScriptError, ask_together};
use super::super::domain::{AskedTogether, InputOutcome, TogetherAnswer};
use super::script_work::{as_json, conflict, ids, told};

/// The largest body of a call: its inputs, escaped as JSON text, and what is around them.
const ASKED_MAX_BYTES: usize = TOGETHER_INPUTS_MAX_BYTES * 6 + 64 * 1024;
/// What the outcomes hold beside their texts, at most, for each of them.
const AROUND_BYTES: usize = 64;
const LEFT_OUT: &str = "what the calls gave is over 8 MiB together, so this was left out";

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(together_handler).layer(DefaultBodyLimit::max(ASKED_MAX_BYTES)))
}

/// Answers a tool a running script asks to call with many inputs at once, each with a place of its own
/// among the script's calls: `going` while the run of one goes on; `wait` once none does and one waits
/// for its approval, which ends the script's attempt; `returned` once every one ended, with how each
/// did; `diverged` for a call that differs from the one saved there. All its runs are queued together or
/// none is, and the same call asked again starts nothing. An input that cannot run is `refused` and
/// stops no other; each refusal is recorded with the person, within the record's cap.
#[utoipa::path(
    post,
    path = "/internal/v1/projects/{project_id}/runs/{run_id}/script-calls/together",
    operation_id = "askTogether",
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("run_id" = String, Path, format = "uuid"),
    ),
    request_body = protocol::AskedTogether,
    security(("project" = [])),
    responses(
        (status = 401, description = "No key, or one that is no caller's and not of a project key's form.", body = protocol::Error),
        (status = 403, description = "Another caller's key: `sandbox`'s, `egress`'s, or another project's own key, which is any key of a project key's form but this project's.", body = protocol::Error),
        (status = 200, description = "How the call goes.", body = protocol::TogetherDecision),
        (status = 400, description = "It has no input, more than the script has calls left, or inputs over their limit.", body = protocol::Error),
        (status = 409, description = "No such script is running.", body = protocol::Error),
    ),
)]
async fn together_handler(
    State(platform): State<Platform>,
    Path((project, run)): Path<(String, String)>,
    Json(asked): Json<protocol::AskedTogether>,
) -> Response {
    let Some((project, run)) = ids(&project, &run) else {
        return conflict(&ScriptError::NotRunning);
    };
    let bytes: usize = asked.inputs.iter().map(String::len).sum();
    let call = AskedTogether::read(asked.sequence, &asked.tool, &asked.inputs);
    let Some(call) = call.filter(|_| bytes <= TOGETHER_INPUTS_MAX_BYTES) else {
        return error(StatusCode::BAD_REQUEST, "the inputs are none or too many");
    };
    let ports = (&platform.runs, &platform, &platform);
    let answered = ask_together(ports, (&project, &run), &call).await;
    answered.map_or_else(
        |refusal| conflict(&refusal),
        |answer| Json(decision(answer, &asked.tool)).into_response(),
    )
}

fn decision(answer: TogetherAnswer, tool: &str) -> protocol::TogetherDecision {
    let (decision, outcomes) = match answer {
        TogetherAnswer::Going => ("going", None),
        TogetherAnswer::Wait => ("wait", None),
        TogetherAnswer::Diverged => ("diverged", None),
        TogetherAnswer::Returned(ended) => {
            let outcomes = ended.into_iter().map(|each| outcome(each, tool)).collect();
            (
                "returned",
                Some(within(outcomes, TOGETHER_OUTCOMES_MAX_BYTES)),
            )
        }
    };
    protocol::TogetherDecision {
        decision: decision.to_owned(),
        outcomes,
    }
}

fn outcome(ended: InputOutcome, tool: &str) -> TogetherOutcome {
    let (state, output, error) = match ended {
        InputOutcome::Done(output) => ("done", Some(as_json(output)), None),
        InputOutcome::Not(not, why) => (not.as_str(), None, Some(why)),
        InputOutcome::Refused(refusal) => ("refused", None, Some(told(refusal, tool))),
    };
    TogetherOutcome {
        state: state.to_owned(),
        output,
        error,
    }
}

/// `outcomes` within `most` bytes of JSON: every state stays, and a text that no longer fits is left
/// out, saying so. Room for that is kept for each, so what is left out never takes the place of a state.
fn within(outcomes: Vec<TogetherOutcome>, most: usize) -> Vec<TogetherOutcome> {
    let mut room = most.saturating_sub(outcomes.len() * (LEFT_OUT.len() + AROUND_BYTES));
    let mut fits = |text: Option<String>| {
        let text = text?;
        let bytes = Value::String(text.clone()).to_string().len();
        room = room.checked_sub(bytes)?;
        Some(text)
    };
    outcomes
        .into_iter()
        .map(|outcome| {
            let output = fits(outcome.output);
            let error = fits(outcome.error);
            let error = error.or_else(|| output.is_none().then(|| LEFT_OUT.to_owned()));
            TogetherOutcome {
                state: outcome.state,
                output,
                error,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::super::domain::ToolRefusal;
    use super::super::super::domain::together::NotDone;
    use super::*;

    #[test]
    fn each_outcome_says_its_state_and_its_output_or_why_it_has_none() {
        let not = |not: NotDone| InputOutcome::Not(not, "why".to_owned());
        let ended = vec![
            InputOutcome::Done("plain".to_owned()),
            not(NotDone::Failed),
            not(NotDone::Uncertain),
            not(NotDone::Diverged),
            not(NotDone::Refused),
            InputOutcome::Refused(ToolRefusal::NoGrant),
        ];
        let told = decision(TogetherAnswer::Returned(ended), "add_note");
        let told: Vec<_> = told
            .outcomes
            .unwrap()
            .into_iter()
            .map(|each| (each.state, each.output, each.error))
            .collect();
        let said = |state: &str, why: &str| (state.to_owned(), None, Some(why.to_owned()));
        assert_eq!(
            told,
            [
                ("done".to_owned(), Some("\"plain\"".to_owned()), None),
                said("failed", "why"),
                said("uncertain", "why"),
                said("diverged", "why"),
                said("refused", "why"),
                said("refused", "add_note has no Grant"),
            ]
        );
    }

    #[test]
    fn what_the_calls_gave_is_left_out_past_its_limit_and_never_a_state() {
        // JSON writes a control character as six.
        let text = "\u{1}".repeat(20);
        let done = || InputOutcome::Done(text.clone());
        let outcomes: Vec<_> = (0..200).map(|_| outcome(done(), "add_note")).collect();
        let most = 40_000;
        let kept = within(outcomes, most);
        assert!(serde_json::to_string(&kept).unwrap().len() <= most);
        assert_eq!(kept.len(), 200);
        assert!(kept.iter().all(|each| each.state == "done"));
        assert!(kept[0].output.is_some());
        assert_eq!(kept[199].error.as_deref(), Some(LEFT_OUT));
    }
}
