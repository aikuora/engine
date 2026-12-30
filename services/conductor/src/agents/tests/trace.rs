//! A session's trace through the operation API, for the operator who made the project: each
//! turn's model steps and tool calls with their state, timing, provider, model, tokens, tool and
//! run state, and never any content.

use serde_json::{Value, json};

use crate::identity::tests::{Answer, Call};

use super::{Agents, agents_platform, agents_platform_of, chooses, says};

const OPERATION: &str = "external/operation.openapi.json";
const SESSIONS: &str = "/v1/projects/{project_id}/sessions";
const TRACE: &str = "/v1/projects/{project_id}/sessions/{session_id}/trace";

impl Agents {
    async fn operate(&self, mut call: Call<'_>, bearer: Option<&str>) -> Answer {
        call.bearer = bearer.map(str::to_owned);
        let router = &self.platformed.router;
        self.platformed.send_to(router, OPERATION, call).await
    }
}

#[tokio::test]
async fn a_trace_shows_each_step_of_a_turn_without_its_content_in_postgres() {
    let agents = agents_platform().await;
    let operator = agents.platformed.operator.clone();
    let session = agents.session().await;
    agents.say(&session, "Keep the secret words.").await;
    let input = json!({"text": "hidden input"});
    agents.script([
        chooses(&[("add_note", input)]),
        says("Kept the hidden answer."),
    ]);
    agents.take().await;
    agents.until_it_waits().await;
    agents.approve_and_run(&session, "succeeded").await;
    agents.take().await;
    let project = agents.project().to_owned();
    let listed = agents
        .operate(Call::new("GET", SESSIONS, &[&project]), Some(&operator))
        .await;
    assert_eq!(listed.status, 200);
    assert_eq!(listed.json()["sessions"][0]["id"], session.as_str());
    let trace = agents
        .operate(
            Call::new("GET", TRACE, &[&project, &session]),
            Some(&operator),
        )
        .await;
    assert_eq!(trace.status, 200);
    let body = String::from_utf8(trace.body.clone()).unwrap();
    for content in ["secret words", "hidden input", "hidden answer", "\"id\":1"] {
        assert!(!body.contains(content), "the trace shows {content}");
    }
    let trace = trace.json();
    let steps = trace["turns"][0]["steps"].as_array().unwrap();
    let shown: Vec<(Value, Value, Value)> = steps
        .iter()
        .map(|step| {
            (
                step["session_step"].clone(),
                step["kind"].clone(),
                step["state"].clone(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            (json!("t1/a1/1"), json!("model"), json!("answered")),
            (json!("t1/a1/c1"), json!("tool"), json!("succeeded")),
            (json!("t1/a2/1"), json!("model"), json!("answered")),
        ]
    );
    assert_eq!(steps[0]["tokens"], json!({"input": 100, "output": 10}));
    assert_eq!(
        steps[0]["provider"],
        json!({"name": "anthropic", "kind": "anthropic"})
    );
    assert_eq!(steps[0]["finish"], "tool_calls");
    assert_eq!(steps[1]["tool"], "add_note");
    assert_eq!(steps[1]["run_state"], "succeeded");
}

/// Interface attack 8, in part: the builder's trace says there was a screen, or that one was
/// refused, and nothing of either.
#[tokio::test]
async fn a_trace_shows_each_screen_and_how_it_went_without_its_content_in_postgres() {
    let mut manifest = crate::identity::tests::modelled::agents();
    manifest["agents"][0]["components"] = json!([]);
    let agents = agents_platform_of(&manifest).await;
    let session = agents.session().await;
    agents.say(&session, "Show it.").await;
    let content = |kind: &str| json!({"content": [{"kind": kind, "text": "hidden text"}]});
    let screens = [("show", content("text")), ("show", content("media"))];
    agents.script([chooses(&screens), says("Done.")]);
    agents.take().await;
    let project = agents.project().to_owned();
    let call = Call::new("GET", TRACE, &[&project, &session]);
    let operator = agents.platformed.operator.clone();
    let trace = agents.operate(call, Some(&operator)).await.json();
    let step = |place: usize| {
        let step = &trace["turns"][0]["steps"][place];
        (
            step["tool"].clone(),
            step["state"].clone(),
            step["error_code"].clone(),
        )
    };
    assert_eq!(step(1), (json!("show"), json!("succeeded"), Value::Null));
    assert_eq!(
        step(2),
        (json!("show"), json!("failed"), json!("tree_refused"))
    );
    let written = trace.to_string();
    for content in ["hidden text", "media", "createSurface"] {
        assert!(!written.contains(content), "the trace shows {content}");
    }
}

#[tokio::test]
async fn sessions_and_traces_are_only_for_the_operator_who_made_the_project_in_postgres() {
    let agents = agents_platform().await;
    let session = agents.session().await;
    let project = agents.project().to_owned();
    let operator = agents.platformed.operator.clone();
    for bearer in [None, Some("not-the-credential")] {
        let listed = agents
            .operate(Call::new("GET", SESSIONS, &[&project]), bearer)
            .await;
        assert_eq!(listed.status, 401);
        let traced = agents
            .operate(Call::new("GET", TRACE, &[&project, &session]), bearer)
            .await;
        assert_eq!(traced.status, 401);
    }
    let other = super::new_id(&agents.platformed).await;
    let missing = agents
        .operate(
            Call::new("GET", TRACE, &[&project, &other]),
            Some(&operator),
        )
        .await;
    assert_eq!(missing.status, 404);
    let elsewhere = agents
        .operate(Call::new("GET", SESSIONS, &[&other]), Some(&operator))
        .await;
    assert_eq!(elsewhere.status, 404);
    let mut call = Call::new("GET", SESSIONS, &[&project]);
    call.query = "?limit=101";
    assert_eq!(agents.operate(call, Some(&operator)).await.status, 400);
}

#[tokio::test]
async fn another_operators_sessions_and_traces_of_a_real_session_are_not_found_in_postgres() {
    let agents = agents_platform().await;
    let session = agents.session().await;
    let project = agents.project().to_owned();
    let rival = "rival-operator-credential";
    sqlx::query(
        "INSERT INTO operator_credential (secret_hash) VALUES (sha256(convert_to($1, 'UTF8')))",
    )
    .bind(rival)
    .execute(&agents.platformed.database.admin)
    .await
    .unwrap();
    let listed = agents
        .operate(Call::new("GET", SESSIONS, &[&project]), Some(rival))
        .await;
    assert_eq!(listed.status, 404);
    let traced = agents
        .operate(Call::new("GET", TRACE, &[&project, &session]), Some(rival))
        .await;
    assert_eq!(traced.status, 404);
    let own = agents.platformed.operator.clone();
    let listed = agents
        .operate(Call::new("GET", SESSIONS, &[&project]), Some(&own))
        .await;
    assert_eq!(listed.json()["sessions"][0]["id"], session.as_str());
}
