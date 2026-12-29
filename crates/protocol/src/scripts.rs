//! The wire types of an agent's scripts in the work contract: the script a run handed out to
//! `sandbox` runs, each tool it asks to call, and what `conductor` answers.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa::openapi::schema::Object;

use crate::one_of;

/// The longest script, in bytes.
pub const SCRIPT_MAX_BYTES: usize = 64 * 1024;
/// The largest input a script gives a tool, in bytes.
pub const SCRIPT_INPUT_MAX_BYTES: usize = 64 * 1024;
/// The most tools one script calls.
pub const SCRIPT_CALLS_MAX: u32 = 200;

/// Asks for work. A script is handed out only when the component that runs new ones is named.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(
    json!({"script_component_sha256": "9f2c1d0e8b7a6f5e4d3c2b1a0f9e8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b3a2f10"}),
    json!({})
))]
pub struct WorkRequest {
    /// The SHA-256 of the component this `sandbox` runs new scripts on, in lowercase hexadecimal;
    /// absent while it has no room for one more script.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(pattern = "^[0-9a-f]{64}$")]
    pub script_component_sha256: Option<String>,
}

/// The script of a run: its text, the tools it may call, and what makes it repeat itself when it
/// runs again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({
    "text": "len(list_notes(page=1))",
    "tools": [{"name": "list_notes", "fields": ["page"], "description": "Lists the notes."}],
    "unix_seconds": 1_798_545_600,
    "seed": "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8",
    "component_sha256": "9f2c1d0e8b7a6f5e4d3c2b1a0f9e8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b3a2f10",
    "component_kept": false
})))]
pub struct ScriptWork {
    /// At most 65,536 bytes of UTF-8.
    #[schema(max_length = 65536)]
    pub text: String,
    pub tools: Vec<ScriptTool>,
    /// The time the script reads, fixed when it first ran.
    pub unix_seconds: u64,
    /// The 32 bytes its random numbers come from, in unpadded base64url.
    #[schema(min_length = 43, max_length = 43)]
    pub seed: String,
    /// The SHA-256 of the component it first ran on, in lowercase hexadecimal: the only one it goes
    /// on with.
    #[schema(pattern = "^[0-9a-f]{64}$")]
    pub component_sha256: String,
    /// Whether `conductor` keeps that component: while it does not, it takes no end of an attempt
    /// that waits.
    pub component_kept: bool,
}

/// A tool a script may call: its name, its input's fields in the order a call with no names gives
/// them, and its description.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({"name": "list_notes", "fields": ["page"], "description": "Lists the notes."})))]
pub struct ScriptTool {
    #[schema(min_length = 1, max_length = 64)]
    pub name: String,
    pub fields: Vec<String>,
    pub description: String,
}

/// A tool a script asks to call, by its place among the script's calls. Asked again, it is the same
/// call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({"sequence": 1, "tool": "list_notes", "input": "{\"page\":1}"})))]
pub struct AskedTool {
    #[schema(minimum = 1)]
    pub sequence: u32,
    pub tool: String,
    /// A JSON object, at most 65,536 bytes of UTF-8.
    #[schema(max_length = 65536)]
    pub input: String,
}

/// What a tool a script asked to call may be answered.
const DECISIONS: [&str; 5] = ["going", "wait", "returned", "failed", "diverged"];

fn decisions() -> Object {
    one_of(&DECISIONS)
}

/// How a tool a script called goes: its run goes on, waits for an approval, which ends the script's
/// attempt, returned its output, or failed or was refused, for the reason in `output`; or the call
/// differs from the one saved at its sequence, which ends the script.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(
    json!({"decision": "going"}),
    json!({"decision": "returned", "output": "[{\"id\":1}]"}),
    json!({"decision": "failed", "output": "list_notes has no Grant"})
))]
pub struct ToolDecision {
    #[schema(schema_with = decisions)]
    pub decision: String,
    /// With `returned` and `failed` alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
}
