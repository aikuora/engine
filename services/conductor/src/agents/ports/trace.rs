//! What the builder's trace of a session reads of the other modules.

use std::future::Future;

use protocol::ModelProvider;

use crate::database::StoreError;
use crate::ids::{AgentSessionId, ProjectId};

/// A model step as the trace shows it: never its content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelTrace {
    pub step: String,
    /// `open`, `answered`, `failed`, `uncertain` or `refused`.
    pub state: &'static str,
    pub start: String,
    pub duration_ms: Option<i64>,
    pub provider: ModelProvider,
    pub model: String,
    /// The tokens metered for it, by kind.
    pub tokens: Vec<(String, i64)>,
    pub finish: Option<String>,
    /// The failure's code, or why the record refused it.
    pub error_code: Option<String>,
}

/// A tool call as the trace shows it: never its input or output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolTrace {
    pub step: String,
    pub tool: String,
    /// `called`, `waiting`, `succeeded` or `failed`.
    pub state: String,
    pub start: String,
    pub duration_ms: Option<i64>,
    pub error_code: Option<String>,
}

/// What a step's run is in the trace: its state and, for a script, each tool it called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunTrace {
    pub step: String,
    pub state: &'static str,
    pub calls: Option<Vec<CallTrace>>,
}

/// A tool a script called as the trace shows it: never its input or output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallTrace {
    pub tool: String,
    /// Its run's state, or `refused` for one that started none.
    pub state: &'static str,
    pub start: String,
    pub duration_ms: Option<i64>,
}

/// What the trace reads of the other modules: the record's model steps with what metering keeps
/// of them, and each run a step started.
pub trait Traces: Sync {
    fn model_steps(
        &self,
        project: &ProjectId,
        session: &AgentSessionId,
    ) -> impl Future<Output = Result<Vec<ModelTrace>, StoreError>> + Send;

    /// Each run a step of the session started.
    fn runs(
        &self,
        project: &ProjectId,
        session: &AgentSessionId,
    ) -> impl Future<Output = Result<Vec<RunTrace>, StoreError>> + Send;
}
