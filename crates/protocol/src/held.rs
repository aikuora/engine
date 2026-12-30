//! The runs a project's process of `sandbox` still runs, which it tells `conductor` again and again,
//! so one lost with its process is known.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// How often a process says which runs it still has, in seconds.
pub const HOLD_AGAIN_SECONDS: u32 = 10;
/// The most runs named at once.
pub const HELD_RUNS_MAX: usize = 4096;

/// The runs a process still runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({"runs": ["5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22"]})))]
pub struct HeldRuns {
    #[schema(max_items = 4096)]
    pub runs: Vec<String>,
}
