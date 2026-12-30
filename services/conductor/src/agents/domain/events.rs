//! A session's durable events, its content, each kept once with a gap-free sequence: a message,
//! a whole answer, an attempt whose shown text is dropped, a tool call or a script, its wait for
//! approval with the interface tree the approval is shown in, its result, and the end of a turn with its reason.

use protocol::{ToolError, one_of};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::ToSchema;
use utoipa::openapi::schema::Object;

use crate::trees::{InterfaceTree, Refused};

/// The code of a screen that was refused.
const TREE_REFUSED: &str = "tree_refused";

/// Why a turn ended, each named so the app can show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// The model answered without choosing a tool.
    Answered,
    /// The model would have needed more answers than a turn allows.
    TooManyAnswers,
    /// One answer chose more tools than an answer may.
    TooManyToolCalls,
    /// The turn spent more time than it may, not counting its waits for runs, or was taken up
    /// again more often than it may after its lease ran out.
    TurnTooLong,
    /// The answer was cut at the model's output limit.
    OutputLimit,
    /// No key was ever entered for the provider's name and kind.
    KeyMissing,
    /// The provider's last key for its name and kind was revoked.
    KeyRevoked,
    /// The provider failed, with the code it or `egress` named.
    ProviderFailed(String),
    /// No active version declares the session's agent any more.
    AgentGone,
}

/// Every reason a turn ends with, as the contract names them.
pub const REASONS: [&str; 9] = [
    "answered",
    "too_many_answers",
    "too_many_tool_calls",
    "turn_too_long",
    "output_limit",
    "key_missing",
    "key_revoked",
    "provider_failed",
    "agent_gone",
];

impl Stop {
    pub fn reason(&self) -> &'static str {
        match self {
            Self::Answered => REASONS[0],
            Self::TooManyAnswers => REASONS[1],
            Self::TooManyToolCalls => REASONS[2],
            Self::TurnTooLong => REASONS[3],
            Self::OutputLimit => REASONS[4],
            Self::KeyMissing => REASONS[5],
            Self::KeyRevoked => REASONS[6],
            Self::ProviderFailed(_) => REASONS[7],
            Self::AgentGone => REASONS[8],
        }
    }

    /// The event that ends the turn.
    pub fn event(&self) -> Event {
        let code = match self {
            Self::ProviderFailed(code) => Some(code.clone()),
            _ => None,
        };
        Event::TurnEnded {
            reason: self.reason().to_owned(),
            code,
        }
    }
}

fn reasons() -> Object {
    one_of(&REASONS)
}

fn results() -> Object {
    one_of(&["succeeded", "failed"])
}

/// Why a tool failed, as its result event keeps it: its code and what the code says it with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = ToolFailure, examples(json!({"code": "no_grant", "parameters": {"tool": "add_note"}})))]
pub struct Failure {
    pub code: String,
    pub parameters: Value,
}

impl From<&ToolError> for Failure {
    fn from(error: &ToolError) -> Self {
        Self {
            code: error.code.clone(),
            parameters: error.parameters.clone(),
        }
    }
}

impl From<&Failure> for ToolError {
    fn from(failure: &Failure) -> Self {
        Self {
            code: failure.code.clone(),
            parameters: failure.parameters.clone(),
        }
    }
}

fn tree_example() -> Value {
    json!({
        "id": "5f0c7a3e-2b1d-4e8f-9a6c-3d2e1f0a9b8c",
        "version": 1,
        "message": {"version": "1.0", "createSurface": {
            "surfaceId": "5f0c7a3e-2b1d-4e8f-9a6c-3d2e1f0a9b8c",
            "catalogId": "urn:aikuora:catalog:9e8d7c6b-5a49-4382-a716-f5e4d3c2b1a0:assistant",
            "components": [
                {"id": "root", "component": "group", "children": ["n1"]},
                {"id": "n1", "component": "text", "text": "Three notes."}
            ]
        }},
        "tool_call_id": "t1/a1/c1"
    })
}

/// The screen an answer is: its tree and that tree's version, and the A2UI 1.0 message that draws it,
/// one `createSurface`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(examples(json!(tree_example())))]
pub struct AnswerTree {
    #[schema(format = "uuid")]
    pub id: String,
    #[schema(minimum = 1)]
    pub version: u32,
    #[schema(value_type = Object)]
    pub message: Value,
    /// The step of the model's that showed it.
    pub tool_call_id: String,
}

/// One durable event of a session, by its `type`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
#[schema(as = SessionEventKind, examples(
    json!({"type": "message", "id": "7b1e3c5a-2d4f-4e6a-9b8c-0d1e2f3a4b5c", "text": "Hi."}),
    json!({"type": "tool_result", "tool_call_id": "t1/a1/c1", "state": "failed",
           "error": {"code": "no_grant", "parameters": {"tool": "add_note"}}}),
    json!({"type": "script", "tool_call_id": "t1/a1/c1", "text": "len(list_notes())"}),
    json!({"type": "script_ended", "tool_call_id": "t1/a1/c1", "state": "succeeded",
           "output": {"value": 3, "printed": ""}}),
    json!({"type": "answer", "text": "Three notes.", "finish": "tool_calls", "tree": tree_example()}),
    json!({"type": "tree_refused", "tool_call_id": "t1/a1/c1",
           "error": {"code": "tree_refused",
                     "parameters": {"at": "content[0].data", "why": "`days` is not declared"}}}),
    json!({"type": "turn_ended", "reason": "provider_failed", "code": "rate_limited"})
))]
pub enum Event {
    /// What the app wrote, by the id it gave it.
    Message {
        #[schema(format = "uuid")]
        id: String,
        text: String,
    },
    /// A whole answer of the model, once it is recorded, and why it ended. An answer may be a screen
    /// the model showed with `show`, in place of a tool call and its result: `text` is then the whole
    /// screen as text, as every app shows it, and `tree` the same screen for an app that draws it in
    /// place of that text.
    Answer {
        text: String,
        finish: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tree: Option<AnswerTree>,
    },
    /// The live text pieces of this session step belong to an attempt that was lost: drop them.
    AttemptDropped { session_step: String },
    /// A tool the model chose, with its whole input, once its answer is recorded.
    ToolCall {
        tool_call_id: String,
        tool: String,
        input: Value,
    },
    /// A script the model wrote with `run_script`, whole, once its answer is recorded, in place of a
    /// tool call.
    Script { tool_call_id: String, text: String },
    /// A call of the tool call's run, or of the script's, writes, and waits for this approval, shown in this tree,
    /// which the person who asked answers with one of its actions and its version; one for each
    /// such call.
    ToolWaiting {
        tool_call_id: String,
        #[schema(format = "uuid")]
        approval_id: String,
        tree: InterfaceTree,
    },
    /// What the tool gave the model: its output, or its error.
    ToolResult {
        tool_call_id: String,
        #[schema(schema_with = results)]
        state: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<Failure>,
    },
    /// How a script ended, in place of a tool result: `succeeded` with what it returned and printed,
    /// or `failed` with its error, among them `rejected` and `expired` when the person who asked did
    /// not approve a call of it, and `diverged`.
    ScriptEnded {
        tool_call_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<Failure>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output: Option<Value>,
        #[schema(schema_with = results)]
        state: String,
    },
    /// A screen of the model's that was refused, which its app never gets: where it is wrong and why.
    TreeRefused {
        tool_call_id: String,
        error: Failure,
    },
    /// The turn ended, for this reason; `provider_failed` names the provider's code.
    TurnEnded {
        #[schema(schema_with = reasons)]
        reason: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<String>,
    },
}

impl Event {
    /// The event that keeps why the screen of `tool_call_id` was refused.
    pub fn tree_refused(tool_call_id: String, refused: &Refused) -> Self {
        Self::TreeRefused {
            tool_call_id,
            error: Failure {
                code: TREE_REFUSED.to_owned(),
                parameters: json!({"at": refused.at, "why": refused.why}),
            },
        }
    }

    /// The kind it is kept as.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Message { .. } => "message",
            Self::Answer { .. } => "answer",
            Self::AttemptDropped { .. } => "attempt_dropped",
            Self::TurnEnded { .. } => "turn_ended",
            _ => self.chosen_kind(),
        }
    }

    /// The kind of what became of a choice of the model.
    fn chosen_kind(&self) -> &'static str {
        match self {
            Self::ToolCall { .. } => "tool_call",
            Self::ToolWaiting { .. } => "tool_waiting",
            Self::Script { .. } => "script",
            Self::ScriptEnded { .. } => "script_ended",
            Self::TreeRefused { .. } => "tree_refused",
            _ => "tool_result",
        }
    }
}

/// An event as kept: its sequence in the session, its turn, when it was kept, and what it says.
#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    pub seq: i64,
    pub turn: u32,
    pub at: String,
    pub event: Event,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_stop_names_its_reason_and_only_a_provider_failure_its_code() {
        let stops = [
            Stop::Answered,
            Stop::TooManyAnswers,
            Stop::TooManyToolCalls,
            Stop::TurnTooLong,
            Stop::OutputLimit,
            Stop::KeyMissing,
            Stop::KeyRevoked,
            Stop::ProviderFailed("rate_limited".to_owned()),
            Stop::AgentGone,
        ];
        let named: Vec<&str> = stops.iter().map(Stop::reason).collect();
        assert_eq!(named, REASONS);
        assert_eq!(
            serde_json::to_value(stops[7].event()).unwrap(),
            json!({"type": "turn_ended", "reason": "provider_failed", "code": "rate_limited"})
        );
        assert_eq!(
            serde_json::to_value(Stop::KeyRevoked.event()).unwrap(),
            json!({"type": "turn_ended", "reason": "key_revoked"})
        );
    }

    #[test]
    fn an_event_reads_back_as_it_was_kept() {
        let event = Event::ToolResult {
            tool_call_id: "t1/a1/c1".to_owned(),
            state: "failed".to_owned(),
            output: None,
            error: Some(Failure {
                code: "not_offered".to_owned(),
                parameters: json!({}),
            }),
        };
        let kept = serde_json::to_value(&event).unwrap();
        assert_eq!(kept["type"], event.kind());
        assert_eq!(serde_json::from_value::<Event>(kept).unwrap(), event);
    }
}
