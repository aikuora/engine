//! `conductor`'s route for a tool a script calls with many inputs at once.

use link::Link;

use super::super::domain::{AskedTogether, ToolDecision};
use super::super::ports::NotAsked;
use super::conductor::tool_decided;

/// What `conductor` holds around the outcomes in its answer.
const AROUND_BYTES: usize = 64 * 1024;

/// `client`, taking an answer as large as the outcomes of one call may be.
pub fn taking_outcomes(client: Link) -> Link {
    client.with_answer_limit(protocol::TOGETHER_OUTCOMES_MAX_BYTES + AROUND_BYTES)
}

/// What `conductor`, through `client`, answers `asked` at `path`: once every run ended, their
/// outcomes as a JSON list.
pub async fn ask_together(
    client: &Link,
    path: &str,
    asked: &AskedTogether,
) -> Result<ToolDecision, NotAsked> {
    let body = protocol::AskedTogether {
        sequence: asked.sequence,
        tool: asked.tool.clone(),
        inputs: asked.inputs.clone(),
    };
    let decided: protocol::TogetherDecision = tool_decided(client, path, &body).await?;
    match (decided.decision.as_str(), decided.outcomes) {
        ("going", None) => Ok(ToolDecision::Going),
        ("wait", None) => Ok(ToolDecision::Wait),
        ("diverged", None) => Ok(ToolDecision::Diverged),
        ("returned", Some(outcomes)) if outcomes.len() == asked.inputs.len() => {
            let outcomes = serde_json::to_string(&outcomes).map_err(|_| NotAsked::Refused)?;
            Ok(ToolDecision::Returned(outcomes))
        }
        _ => Err(NotAsked::Refused),
    }
}
