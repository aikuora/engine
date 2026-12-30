//! `conductor`'s work API, for this sandbox's one project: its runs, each with its version's
//! component, the call route each run asks before every call, and how each attempt ended.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use link::Link;
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::super::domain::{
    Answer, Asked, AskedTogether, AskedTool, Decision, Finished, Handed, Moment, Script,
    ScriptTool, ToolDecision, Tools, Work,
};
use super::super::ports::{
    CallRoute, ComponentSource, NotAsked, PortError, ScriptCalls, ScriptComponents, Unanswered,
    WorkSource,
};
use super::conductor_together::{ask_together, taking_outcomes};

const HANDED_OUT: u16 = 200;
const NOTHING_QUEUED: u16 = 204;
/// Why a decision `conductor` made is not followed.
const UNREADABLE: &str = "conductor's decision could not be read";
const DECIDED: u16 = 200;
const ANSWERED: u16 = 200;
const KEPT: u16 = 204;
/// The first status that says a unit failed, rather than refused what it was asked.
const FAILED: u16 = 500;
const NONE_KEPT: u16 = 404;

#[derive(Clone)]
pub struct ConductorWork {
    client: Link,
    project_id: String,
}

impl ConductorWork {
    /// `conductor` through `client`, for the project `project_id`.
    pub fn new(client: Link, project_id: &str) -> Self {
        Self {
            client,
            project_id: project_id.to_owned(),
        }
    }

    /// What `conductor` decided about `body`, asked at `path`, or why it could not be asked.
    async fn decided<B: Serialize + Sync, D: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<D, Unanswered> {
        let asked = self.client.post_json(path, body).await;
        let answer = asked.map_err(|_| Unanswered::Away)?;
        if answer.status != DECIDED {
            return Err(unanswered(answer.status));
        }
        answer
            .json()
            .map_err(|_| Unanswered::Said(UNREADABLE.to_owned()))
    }
}

/// What an answer of `status` that gives nothing says: `conductor` could not answer now, or said no.
fn unanswered(status: u16) -> Unanswered {
    if status >= FAILED {
        Unanswered::Away
    } else {
        Unanswered::Said(format!("conductor answered {status}"))
    }
}

fn unavailable(error: &dyn std::fmt::Display) -> PortError {
    PortError(error.to_string())
}

impl WorkSource for ConductorWork {
    async fn next(&self, scripts: Option<&str>) -> Result<Option<Handed>, PortError> {
        let path = format!("/internal/v1/projects/{}/work", self.project_id);
        let asked = protocol::WorkRequest {
            script_component_sha256: scripts.map(ToOwned::to_owned),
        };
        let answer = self
            .client
            .post_json(&path, &asked)
            .await
            .map_err(|error| unavailable(&error))?;
        match answer.status {
            NOTHING_QUEUED => Ok(None),
            HANDED_OUT => {
                let work: protocol::Work = answer.json().map_err(|error| unavailable(&error))?;
                work_from_wire(work).map(Some)
            }
            other => Err(unavailable(&format!("conductor answered {other}"))),
        }
    }

    async fn hold(&self, runs: &[String]) -> Result<(), PortError> {
        let path = format!("/internal/v1/projects/{}/runs/held", self.project_id);
        let held = protocol::HeldRuns {
            runs: runs.to_vec(),
        };
        crate::conductor::store(&self.client, &path, &held)
            .await
            .map_err(PortError)
    }

    async fn report(&self, run_id: &str, finished: Finished) -> Result<(), PortError> {
        let path = format!(
            "/internal/v1/projects/{}/runs/{run_id}/result",
            self.project_id
        );
        crate::conductor::store(&self.client, &path, &result_to_wire(finished))
            .await
            .map_err(PortError)
    }
}

fn result_to_wire(finished: Finished) -> protocol::RunResult {
    protocol::RunResult {
        outcome: finished.outcome.as_str().to_owned(),
        output: finished.output,
        startup_micros: finished.startup_micros,
        run_micros: finished.run_micros,
        refused: finished.refused,
    }
}

fn work_from_wire(work: protocol::Work) -> Result<Handed, PortError> {
    let Some(script) = work.script else {
        return Ok(Handed::Tool(Work {
            run_id: work.run_id,
            tool: work.tool,
            input: work.input.to_string(),
            tools: Tools::named(work.version_id, work.component_sha256),
        }));
    };
    let seed = seed(&script.seed).ok_or_else(|| unavailable(&"a script came with no seed"))?;
    Ok(Handed::Script(Script {
        run_id: work.run_id,
        text: script.text,
        tools: script.tools.into_iter().map(script_tool).collect(),
        moment: Moment {
            unix_seconds: script.unix_seconds,
            seed,
        },
        component_sha256: script.component_sha256,
        component_kept: script.component_kept,
    }))
}

fn script_tool(tool: protocol::ScriptTool) -> ScriptTool {
    ScriptTool {
        name: tool.name,
        fields: tool.fields,
        description: tool.description,
    }
}

/// The 32 bytes of a seed written as base64url.
fn seed(text: &str) -> Option<[u8; 32]> {
    URL_SAFE_NO_PAD.decode(text).ok()?.try_into().ok()
}

/// `conductor`'s answer of the component an active version of this sandbox's project kept, read
/// whole up to the largest component a build may keep.
pub struct ConductorComponents {
    client: Link,
    project_id: String,
}

impl ConductorComponents {
    /// `conductor` through `client`, for the project `project_id`.
    pub fn new(client: Link, project_id: &str) -> Self {
        Self {
            client: client.with_answer_limit(protocol::COMPONENT_MAX_BYTES),
            project_id: project_id.to_owned(),
        }
    }
}

impl ComponentSource for ConductorComponents {
    async fn component(&self, version: &str) -> Result<Vec<u8>, Unanswered> {
        let path = format!(
            "/internal/v1/projects/{}/versions/{version}/component",
            self.project_id
        );
        let answer = crate::conductor::read(&self.client, &path)
            .await
            .map_err(|_| Unanswered::Away)?;
        if answer.status != ANSWERED {
            return Err(unanswered(answer.status));
        }
        Ok(answer.body)
    }
}

impl ConductorComponents {
    fn script_path(&self, run_id: &str) -> String {
        format!(
            "/internal/v1/projects/{}/runs/{run_id}/script-component",
            self.project_id
        )
    }
}

impl ScriptComponents for ConductorComponents {
    async fn kept(&self, run_id: &str) -> Result<Option<Vec<u8>>, PortError> {
        let answer = crate::conductor::read(&self.client, &self.script_path(run_id))
            .await
            .map_err(PortError)?;
        match answer.status {
            ANSWERED => Ok(Some(answer.body)),
            NONE_KEPT => Ok(None),
            other => Err(unavailable(&format!("conductor answered {other}"))),
        }
    }

    async fn keep(&self, run_id: &str, component: Vec<u8>) -> Result<(), PortError> {
        let path = self.script_path(run_id);
        let sent = self
            .client
            .put(&path, protocol::COMPONENT_MEDIA_TYPE, component)
            .await
            .map_err(|error| unavailable(&error))?;
        if sent.status == KEPT {
            return Ok(());
        }
        Err(unavailable(&format!("conductor answered {}", sent.status)))
    }
}

/// `conductor`'s call route, which a run's connector import asks before each call: the same API
/// as the work's, apart so each run's store holds only this.
#[derive(Clone)]
pub struct ConductorCalls(ConductorWork);

impl ConductorCalls {
    /// `conductor` through `client`, for the project `project_id`.
    pub fn new(client: Link, project_id: &str) -> Self {
        Self(ConductorWork::new(client, project_id))
    }
}

impl CallRoute for ConductorCalls {
    async fn ask(&self, run_id: &str, asked: &Asked) -> Result<Decision, Unanswered> {
        let path = format!(
            "/internal/v1/projects/{}/runs/{run_id}/calls",
            self.0.project_id
        );
        let body = protocol::AskedCall {
            sequence: asked.sequence,
            endpoint: asked.endpoint.clone(),
            body: asked.body.clone(),
        };
        let decided: protocol::CallDecision = self.0.decided(&path, &body).await?;
        let given = (decided.request, decided.answer, decided.reason);
        match (decided.decision.as_str(), given) {
            ("send", (Some(request), None, None)) => Ok(Decision::Send(request)),
            ("replay", (None, Some(answer), None)) => Ok(Decision::Replay(Answer {
                status: answer.status,
                body: answer.body,
            })),
            ("wait", (None, None, None)) => Ok(Decision::Wait),
            ("refused", (None, None, Some(reason))) => Ok(Decision::Refused(reason)),
            _ => Err(Unanswered::Said(UNREADABLE.to_owned())),
        }
    }
}

/// `conductor`'s route for the tools a script calls, the same API as the work's.
#[derive(Clone)]
pub struct ConductorScriptCalls {
    work: ConductorWork,
    together: Link,
}

impl ConductorScriptCalls {
    /// `conductor` through `client`, for the project `project_id`.
    pub fn new(client: Link, project_id: &str) -> Self {
        Self {
            together: taking_outcomes(client.clone()),
            work: ConductorWork::new(client, project_id),
        }
    }

    fn path(&self, run_id: &str) -> String {
        format!(
            "/internal/v1/projects/{}/runs/{run_id}/script-calls",
            self.work.project_id
        )
    }
}

impl ScriptCalls for ConductorScriptCalls {
    async fn ask(&self, run_id: &str, asked: &AskedTool) -> Result<ToolDecision, NotAsked> {
        let body = protocol::AskedTool {
            sequence: asked.sequence,
            tool: asked.tool.clone(),
            input: asked.input.clone(),
        };
        let decided: protocol::ToolDecision =
            tool_decided(&self.work.client, &self.path(run_id), &body).await?;
        match (decided.decision.as_str(), decided.output) {
            ("going", None) => Ok(ToolDecision::Going),
            ("wait", None) => Ok(ToolDecision::Wait),
            ("diverged", None) => Ok(ToolDecision::Diverged),
            ("returned", Some(output)) => Ok(ToolDecision::Returned(output)),
            ("failed", Some(reason)) => Ok(ToolDecision::Failed(reason)),
            _ => Err(NotAsked::Refused),
        }
    }

    async fn ask_together(
        &self,
        run_id: &str,
        asked: &AskedTogether,
    ) -> Result<ToolDecision, NotAsked> {
        let path = format!("{}/together", self.path(run_id));
        ask_together(&self.together, &path, asked).await
    }
}

/// What `conductor`, through `client`, decided about the tools `body` asks for at `path`.
pub(super) async fn tool_decided<B: Serialize + Sync, D: DeserializeOwned>(
    client: &Link,
    path: &str,
    body: &B,
) -> Result<D, NotAsked> {
    let answer = client.post_json(path, body).await;
    let answer = answer.map_err(|_| NotAsked::Unreached)?;
    if answer.status != DECIDED {
        return Err(not_asked(answer.status));
    }
    answer.json().map_err(|_| NotAsked::Refused)
}

/// What an answer of `status`, which decides nothing, says: a request that is wrong stays so.
fn not_asked(status: u16) -> NotAsked {
    if (400..500).contains(&status) {
        NotAsked::Refused
    } else {
        NotAsked::Unreached
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_result_tells_conductor_what_a_script_asked_the_system_for() {
        let mut finished = Finished::failed("stopped", 0);
        finished.refused = vec!["wasi:sockets/tcp".to_owned()];
        assert_eq!(result_to_wire(finished).refused, ["wasi:sockets/tcp"]);
    }

    #[test]
    fn only_a_request_that_is_wrong_is_not_asked_again() {
        for (status, told) in [
            (400, NotAsked::Refused),
            (409, NotAsked::Refused),
            (500, NotAsked::Unreached),
            (503, NotAsked::Unreached),
        ] {
            assert_eq!(not_asked(status), told, "{status}");
        }
    }

    fn script_work(seed: &str) -> protocol::Work {
        serde_json::from_value(json!({
            "run_id": "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22",
            "tool": "run_script",
            "input": {},
            "script": {
                "text": "list_notes(1)",
                "tools": [{"name": "list_notes", "fields": ["page"], "description": ""}],
                "unix_seconds": 7,
                "seed": seed,
                "component_sha256": "9f2c",
                "component_kept": true,
            },
        }))
        .unwrap()
    }

    #[test]
    fn a_work_with_a_script_is_a_script_with_its_moment_and_seed() {
        let handed = work_from_wire(script_work(&URL_SAFE_NO_PAD.encode([9; 32]))).unwrap();
        let Handed::Script(script) = handed else {
            panic!("a script was handed out as a tool");
        };
        assert_eq!(script.text, "list_notes(1)");
        assert_eq!(script.tools[0].fields, ["page"]);
        assert_eq!(script.moment.unix_seconds, 7);
        assert_eq!(script.moment.seed, [9; 32]);
        assert_eq!(script.component_sha256, "9f2c");
    }

    #[test]
    fn a_script_with_no_seed_of_32_bytes_is_not_run() {
        for seed in ["", "AAAA", "not base64!"] {
            assert!(work_from_wire(script_work(seed)).is_err(), "{seed}");
        }
    }
}
