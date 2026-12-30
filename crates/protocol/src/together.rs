//! The wire types of `together`, a tool a script calls with many inputs in one call: what is asked,
//! and how the run of each input ended.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa::openapi::schema::Object;

use crate::one_of;

/// The most bytes the inputs of one `together` hold, all of them as JSON.
pub const TOGETHER_INPUTS_MAX_BYTES: usize = 512 * 1024;
/// The most bytes what one `together` gives back holds, as JSON.
pub const TOGETHER_OUTCOMES_MAX_BYTES: usize = 8 * 1024 * 1024;

/// A tool a script asks to call with each of `inputs`, by the place of the first among the script's
/// calls; each input takes a place of its own, in order. Asked again, it is the same call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({
    "sequence": 1,
    "tool": "add_note",
    "inputs": ["{\"text\":\"one\"}", "{\"text\":\"two\"}"]
})))]
pub struct AskedTogether {
    #[schema(minimum = 1)]
    pub sequence: u32,
    pub tool: String,
    /// Each a JSON object, at most 65,536 bytes of UTF-8; all together, at most 524,288.
    #[schema(min_items = 1, max_items = 200)]
    pub inputs: Vec<String>,
}

const DECISIONS: [&str; 4] = ["going", "wait", "returned", "diverged"];

fn decisions() -> Object {
    one_of(&DECISIONS)
}

/// How a `together` goes: a run of it goes on; none does and one waits for an approval, which ends
/// the script's attempt; every one ended, each as `outcomes` says, in the order of the inputs; or the
/// call differs from the one saved at its place, which ends the script.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(
    json!({"decision": "going"}),
    json!({"decision": "returned", "outcomes": [
        {"state": "done", "output": "{\"id\":1}"},
        {"state": "failed", "error": "notes answered 500"}
    ]})
))]
pub struct TogetherDecision {
    #[schema(schema_with = decisions)]
    pub decision: String,
    /// With `returned` alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcomes: Option<Vec<TogetherOutcome>>,
}

const STATES: [&str; 6] = [
    "done",
    "taken_out",
    "refused",
    "failed",
    "uncertain",
    "diverged",
];

fn states() -> Object {
    one_of(&STATES)
}

/// How the run of one input ended: its tool returned; the person took it out of its list, so nothing
/// was sent; a call of it was refused, so that call was not sent, though an earlier one may have been; its tool failed; its call was sent and no answer is
/// known; or its call differed from the one saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(
    json!({"state": "done", "output": "{\"id\":1}"}),
    json!({"state": "uncertain", "error": "the call was sent and its answer is not known"})
))]
pub struct TogetherOutcome {
    #[schema(schema_with = states)]
    pub state: String,
    /// What the tool gave, as JSON; with `done` alone, unless it was left out for the size of all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    /// Why there is no output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}
