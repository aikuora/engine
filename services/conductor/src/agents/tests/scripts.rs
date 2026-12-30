//! A script an agent's model wrote, as a run: offered only by an agent that declares `scripts`, each
//! tool it calls decided, recorded and approved as a call of the model is, for the same person, and
//! run again from its first line after it waited, with what it saved.

use std::pin::Pin;

use serde_json::{Value, json};

use crate::identity::tests::Answer;
use crate::identity::tests::exchange::END_USER;
use crate::identity::tests::modelled::agents as manifest;

use super::super::application::Taken;
use super::{Agents, agents_platform, agents_platform_of, chooses, says};

mod attacks;
mod endings;
mod list_attacks;
mod lists;
mod together;

/// The component of the engine that runs these scripts, and one of another build of it.
const COMPONENT: &str = "\0asm the engine's component";
const LATER: &str = "\0asm a later engine's component";
const TEXT: &str = "add_note(text='hello')";
const NOTE: &str = r#"{"text": "hello"}"#;

/// `agents()` with an assistant that writes scripts, which may read notes and add one, and a tool it
/// does not offer.
fn scripted() -> Value {
    let mut manifest = manifest();
    manifest["connectors"][0]["endpoints"]["list"] =
        json!({"method": "GET", "path": "/notes", "effect": "read", "facts": {}});
    let tools = manifest["tools"].as_array_mut().unwrap();
    for name in ["list_notes", "hide_notes"] {
        tools.push(
            json!({"name": name, "description": "Reads the notes.", "uses": ["notes.list"],
            "input": {"type": "object", "properties": {"page": {"type": "integer"}}}}),
        );
    }
    manifest["agents"][0]["tools"] = json!(["add_note", "list_notes"]);
    manifest["agents"][0]["scripts"] = json!(true);
    manifest
}

/// A script taken by `sandbox`, of a session whose turn waits for it.
struct Taking {
    agents: Agents,
    session: String,
    run: String,
}

impl Agents {
    /// Every row of `sql`'s one column of text, as the superuser reads them.
    async fn texts(&self, sql: &'static str) -> Vec<String> {
        sqlx::query_scalar(sql)
            .fetch_all(&self.platformed.database.admin)
            .await
            .unwrap()
    }

    /// The next work, which is of `tool`: its run.
    async fn next(&self, tool: &str) -> String {
        let work = self.platformed.hand_out_on(COMPONENT).await.unwrap();
        assert_eq!(work["tool"], tool);
        work["run_id"].as_str().unwrap().to_owned()
    }

    /// Ends `run`, which reads, with `output`.
    async fn read_ends(&self, run: &str, output: &str) {
        let ended = self
            .platformed
            .finish_as(run, ("succeeded", output), &[])
            .await;
        assert_eq!(ended.status, 204);
    }
}

impl Taking {
    /// The script `TEXT` of a new session, handed out.
    async fn begun() -> Self {
        let agents = agents_platform_of(&scripted()).await;
        let session = agents.session().await;
        agents.say(&session, "Note it.").await;
        agents.script([chooses(&[("run_script", json!({"script": TEXT}))])]);
        assert!(matches!(agents.take().await[..], [Ok(Taken::Waits)]));
        let run = agents.next("run_script").await;
        Self {
            agents,
            session,
            run,
        }
    }

    /// A script whose write waits for its approval, holding nothing: it, the run of the write and
    /// the approval.
    fn waiting() -> Pin<Box<impl Future<Output = (Self, String, String)>>> {
        Box::pin(async {
            let taking = Self::begun().await;
            assert_eq!(taking.asks((1, "add_note", NOTE)).await, going());
            let write = taking.agents.next("add_note").await;
            taking.write_waits(&write).await;
            assert_eq!(
                taking.asks((1, "add_note", NOTE)).await,
                json!({"decision": "wait"})
            );
            let kept = taking.keeps(COMPONENT).await;
            assert_eq!(kept.status, 204);
            assert_eq!(taking.ends(("waiting", "")).await, 204);
            let approval = taking.approval().await;
            (taking, write, approval)
        })
    }

    /// The write `run` asks for its call, which waits for its approval.
    async fn write_waits(&self, run: &str) {
        let platformed = &self.agents.platformed;
        let decided = platformed.ask_call(run, 1, "notes.create").await;
        assert_eq!(decided.json(), json!({"decision": "wait"}));
        assert_eq!(platformed.finish(run, "waiting").await.status, 204);
    }

    /// The write `run`, approved, is let out and ends.
    async fn write_ends(&self, run: &str) {
        assert_eq!(self.agents.next("add_note").await, run);
        let platformed = &self.agents.platformed;
        let decided = platformed.ask_call(run, 1, "notes.create").await;
        assert_eq!(decided.json()["decision"], "send");
        assert_eq!(platformed.record(run).await.status, 201);
        self.agents.read_ends(run, r#"{"id":1}"#).await;
    }

    async fn asks(&self, call: (u32, &str, &str)) -> Value {
        let answer = self.agents.platformed.ask_tool(&self.run, call).await;
        assert_eq!(answer.status, 200, "{:?}", answer.json());
        answer.json()
    }

    async fn keeps(&self, component: &str) -> Answer {
        let platformed = &self.agents.platformed;
        platformed.keep_script_component(&self.run, component).await
    }

    async fn ends(&self, ended: (&str, &str)) -> u16 {
        let platformed = &self.agents.platformed;
        platformed.finish_as(&self.run, ended, &[]).await.status
    }

    async fn state(&self) -> String {
        self.agents.platformed.run_state(&self.run).await.0
    }

    /// The approval the session's last `tool_waiting` names.
    async fn approval(&self) -> String {
        let events = self.agents.events(&self.session).await;
        let waiting = events
            .iter()
            .rev()
            .find(|event| event["event"]["type"] == "tool_waiting");
        let waiting = &waiting.unwrap()["event"];
        assert_eq!(waiting["tool_call_id"], "t1/a1/c1");
        waiting["approval_id"].as_str().unwrap().to_owned()
    }

    /// The `script_ended` of the session, once its turn went on.
    async fn ended(&self) -> Value {
        self.agents.script([says("Done.")]);
        self.agents.take().await;
        let events = self.agents.events(&self.session).await;
        let ended = events
            .iter()
            .find(|event| event["event"]["type"] == "script_ended");
        ended.unwrap()["event"].clone()
    }
}

fn going() -> Value {
    json!({"decision": "going"})
}

fn failed(why: &str) -> Value {
    json!({"decision": "failed", "output": why})
}

#[tokio::test]
async fn a_script_runs_once_and_only_what_it_returns_reaches_the_model_in_postgres() {
    let taking = Taking::begun().await;
    let agents = &taking.agents;
    let offered = agents.asked()[0]["call"]["tools"].clone();
    let names: Vec<_> = offered
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| &tool["name"])
        .collect();
    assert_eq!(names, ["add_note", "list_notes", "run_script", "show"]);
    let list = (1, "list_notes", r#"{"page": 1}"#);
    assert_eq!(taking.asks(list).await, going());
    assert_eq!(taking.asks(list).await, going());
    assert_eq!(taking.state().await, "running");
    let read = agents.next("list_notes").await;
    assert!(agents.platformed.hand_out_on(COMPONENT).await.is_none());
    agents
        .read_ends(&read, r#"[{"text":"seen by none"}]"#)
        .await;
    assert_eq!(
        taking.asks(list).await,
        json!({"decision": "returned", "output": r#"[{"text":"seen by none"}]"#})
    );
    let returned = r#"{"value":1,"printed":"one"}"#;
    assert_eq!(taking.ends(("succeeded", returned)).await, 204);
    let ended = taking.ended().await;
    assert_eq!(
        ended,
        json!({"type": "script_ended", "tool_call_id": "t1/a1/c1", "state": "succeeded",
               "output": {"value": 1, "printed": "one"}})
    );
    let kinds = agents.kinds(&taking.session).await;
    assert_eq!(
        kinds[1..],
        ["script", "script_ended", "answer", "turn_ended"]
    );
    let events = agents.events(&taking.session).await;
    assert_eq!(events[1]["event"]["text"], TEXT);
    let told = agents.asked()[1].to_string();
    assert!(told.contains("printed"));
    assert!(!told.contains("seen by none"));
}

#[tokio::test]
async fn a_write_of_a_script_waits_holding_nothing_and_goes_on_once_approved_in_postgres() {
    let (taking, write, approval) = Taking::waiting().await;
    let agents = &taking.agents;
    assert_eq!(taking.state().await, "waiting");
    assert!(agents.platformed.hand_out_on(COMPONENT).await.is_none());
    assert_eq!(agents.platformed.approve_run(&approval).await.status, 200);
    assert_eq!(taking.state().await, "waiting");
    taking.write_ends(&write).await;
    let work = agents.platformed.hand_out_on(LATER).await.unwrap();
    assert_eq!(work["run_id"], taking.run.as_str());
    assert_eq!(work["script"]["component_kept"], true);
    assert_eq!(
        agents.platformed.script_component(&taking.run).await.body,
        COMPONENT.as_bytes()
    );
    assert_eq!(
        taking.asks((1, "add_note", NOTE)).await,
        json!({"decision": "returned", "output": r#"{"id":1}"#})
    );
    assert_eq!(taking.ends(("succeeded", r#"{"value":1}"#)).await, 204);
    assert_eq!(taking.ended().await["state"], "succeeded");
    assert_eq!(agents.platformed.rows("run").await, 2);
    let kept = agents.texts("SELECT sha256 FROM script_component").await;
    assert!(kept.is_empty(), "its component outlives it");
}

#[tokio::test]
async fn a_script_handed_out_again_reads_the_same_clock_seed_and_component_in_postgres() {
    let (taking, write, approval) = Taking::waiting().await;
    let agents = &taking.agents;
    let moment = "SELECT unix_seconds::text || encode(seed, 'hex') || component_sha256 FROM script";
    let first = agents.texts(moment).await;
    agents.platformed.approve_run(&approval).await;
    taking.write_ends(&write).await;
    let work = agents.platformed.hand_out_on(LATER).await.unwrap();
    assert_eq!(agents.texts(moment).await, first);
    assert_eq!(work["script"]["text"], TEXT);
    let tools = &work["script"]["tools"];
    assert_eq!(tools[0]["fields"], json!(["text"]));
    assert_eq!(tools[1]["name"], "list_notes");
}

#[tokio::test]
async fn an_agent_without_scripts_has_none_in_postgres() {
    let agents = agents_platform().await;
    let session = agents.session().await;
    agents.say(&session, "Note it.").await;
    let script = json!({"script": TEXT});
    agents.script([chooses(&[("run_script", script)]), says("I cannot.")]);
    agents.take().await;
    assert!(
        !agents.asked()[0]["call"]["tools"]
            .to_string()
            .contains("run_script")
    );
    let events = agents.events(&session).await;
    assert_eq!(events[1]["event"]["type"], "tool_call");
    assert_eq!(events[2]["event"]["error"]["code"], "not_offered");
    assert_eq!(agents.platformed.rows("run").await, 0);
}

#[tokio::test]
async fn an_engine_that_runs_no_scripts_is_handed_none_in_postgres() {
    let agents = agents_platform_of(&scripted()).await;
    let session = agents.session().await;
    agents.say(&session, "Note it.").await;
    agents.script([chooses(&[("run_script", json!({"script": TEXT}))])]);
    agents.take().await;
    assert!(agents.platformed.hand_out().await.is_none());
    agents.next("run_script").await;
}

#[tokio::test]
async fn an_input_that_holds_no_script_runs_nothing_in_postgres() {
    let agents = agents_platform_of(&scripted()).await;
    let session = agents.session().await;
    agents.say(&session, "Note it.").await;
    let none = json!({"code": TEXT});
    agents.script([chooses(&[("run_script", none)]), says("Sorry.")]);
    agents.take().await;
    let events = agents.events(&session).await;
    assert_eq!(events[2]["event"]["error"]["code"], "invalid_input");
    assert_eq!(agents.platformed.rows("run").await, 0);
}

/// `END_USER`'s turn taken up again, as after a crash, asks for the same script.
#[tokio::test]
async fn a_turn_taken_up_again_starts_its_script_once_in_postgres() {
    let taking = Taking::begun().await;
    let agents = &taking.agents;
    agents.age_record().await;
    agents
        .admin_sql("UPDATE session SET state = 'working', lease_until = '-infinity'")
        .await;
    assert!(matches!(agents.take().await[..], [Ok(Taken::Waits)]));
    assert_eq!(agents.platformed.rows("run").await, 1);
    assert_eq!(agents.asked().len(), 1);
    let token = agents.platformed.end_user(END_USER).await;
    let seen = agents.read_as(&token, &taking.session).await;
    assert_eq!(seen.json()["state"], "waiting");
}
