//! A session's trace for the builder: each turn's model steps and tool calls, in the order the turn
//! took them, with their state, timing, provider, model, tokens, finish reason, tool, run state and
//! error code, and each tool a script called, read from the record, metering, runs and the session's
//! events. Never content: no message, answer, script, input or output.

use crate::database::StoreError;
use crate::ids::{AgentSessionId, ProjectId};

use super::super::domain::{ModelStep, ToolStep};
use super::super::ports::{ModelTrace, RunTrace, SessionStore, ToolTrace, Traces};

/// One step of a turn: a model step, or a tool call or a script with its run once it has one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TraceStep {
    Model(ModelTrace),
    Tool(ToolTrace, Option<RunTrace>),
}

impl TraceStep {
    /// Where it falls in its session: its turn, its answer, a model step before the tools its
    /// answer chose, then its attempt or choice.
    fn place(&self) -> (u32, u32, u8, u32) {
        match self {
            Self::Model(model) => ModelStep::parse(&model.step).map_or((0, 0, 0, 0), |step| {
                (step.turn, step.answer, 0, step.attempt)
            }),
            Self::Tool(tool, _) => ToolStep::parse(&tool.step).map_or((0, 0, 1, 0), |step| {
                (step.turn, step.answer, 1, step.choice)
            }),
        }
    }
}

/// One turn's steps, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnTrace {
    pub turn: u32,
    pub steps: Vec<TraceStep>,
}

/// The trace of `session`, turn by turn.
pub async fn trace(
    (store, traces): (&impl SessionStore, &impl Traces),
    project: &ProjectId,
    session: &AgentSessionId,
) -> Result<Vec<TurnTrace>, StoreError> {
    let mut runs = traces.runs(project, session).await?;
    let mut steps: Vec<TraceStep> = traces
        .model_steps(project, session)
        .await?
        .into_iter()
        .map(TraceStep::Model)
        .collect();
    for tool in store.tool_steps(project, session).await? {
        let started = runs.iter().position(|run| run.step == tool.step);
        let run = started.map(|place| runs.swap_remove(place));
        steps.push(TraceStep::Tool(tool, run));
    }
    steps.sort_by_key(TraceStep::place);
    let mut turns: Vec<TurnTrace> = Vec::new();
    for step in steps {
        let (turn, ..) = step.place();
        match turns.last_mut() {
            Some(last) if last.turn == turn => last.steps.push(step),
            _ => turns.push(TurnTrace {
                turn,
                steps: vec![step],
            }),
        }
    }
    Ok(turns)
}
