//! `together`, one tool a script calls with many inputs: each a run of its own, all saved at once,
//! whose script goes on only once every one ended, told of each by what the engine saved of it.

use super::*;

const PAGES: [&str; 3] = [r#"{"page":1}"#, r#"{"page":2}"#, r#"{"page":3}"#];
const DECIDED: &str = "SELECT tool || COALESCE(' ' || parent_group, '') || ' ' || state FROM run
                       ORDER BY parent_call NULLS FIRST";

impl Taking {
    pub(super) async fn asks_together(&self, call: (u32, &str, &[&str])) -> Value {
        let answer = self.agents.platformed.ask_together(&self.run, call).await;
        assert_eq!(answer.status, 200, "{:?}", answer.json());
        answer.json()
    }
}

#[tokio::test]
async fn every_input_runs_and_the_script_goes_on_once_all_ended_in_postgres() {
    let taking = Taking::begun().await;
    let agents = &taking.agents;
    let call = (1, "list_notes", &PAGES[..]);
    assert_eq!(taking.asks_together(call).await, going());
    assert_eq!(taking.asks_together(call).await, going());
    assert_eq!(agents.platformed.rows("run").await, 4);
    let mut runs = Vec::new();
    for page in PAGES {
        let work = agents.platformed.hand_out_on(COMPONENT).await.unwrap();
        assert_eq!(work["input"], serde_json::from_str::<Value>(page).unwrap());
        runs.push(work["run_id"].as_str().unwrap().to_owned());
    }
    let platformed = &agents.platformed;
    agents.read_ends(&runs[2], "[3]").await;
    let failed = platformed.finish_as(&runs[0], ("failed", "no page"), &[]);
    assert_eq!(failed.await.status, 204);
    assert_eq!(taking.asks_together(call).await, going());
    agents.read_ends(&runs[1], "two").await;
    let returned = json!({"decision": "returned", "outcomes": [
        {"state": "failed", "error": "no page"},
        {"state": "done", "output": "\"two\""},
        {"state": "done", "output": "[3]"},
    ]});
    assert_eq!(taking.asks_together(call).await, returned);
    assert_eq!(taking.asks((4, "list_notes", "{}")).await, going());
}

#[tokio::test]
async fn an_input_that_cannot_run_is_refused_and_stops_no_other_in_postgres() {
    let taking = Taking::begun().await;
    let long = format!(r#"{{"page":"{}"}}"#, "x".repeat(65_536));
    let inputs = ["[1]", PAGES[0], &long, r#"{"a":"\u0000"}"#];
    let call = (1, "list_notes", &inputs[..]);
    assert_eq!(taking.asks_together(call).await, going());
    let read = taking.agents.next("list_notes").await;
    taking.agents.read_ends(&read, "[]").await;
    let refused = json!({"state": "refused", "error": "the input of list_notes is not a JSON object it can take"});
    let outcomes = json!([refused, {"state": "done", "output": "[]"}, refused, refused]);
    let answered = taking.asks_together(call).await;
    assert_eq!(answered["outcomes"], outcomes);
    assert_eq!(taking.asks_together(call).await, answered, "asked again");
    let kinds = "SELECT outcome FROM record_entry WHERE kind = 'tool_call.refused'";
    assert_eq!(taking.agents.texts(kinds).await, ["invalid_input"; 3]);
}

#[tokio::test]
async fn a_tool_not_offered_or_with_no_grant_is_refused_for_every_input_in_postgres() {
    let taking = Taking::begun().await;
    let hidden = taking.asks_together((1, "hide_notes", &PAGES[..2])).await;
    let error = "hide_notes is not a tool of this agent";
    let refused = json!({"state": "refused", "error": error});
    assert_eq!(hidden["outcomes"], json!([refused, refused]));
    taking
        .agents
        .admin_sql("UPDATE tool_grant SET revoked_at = now()")
        .await;
    let granted = taking.asks_together((3, "list_notes", &PAGES[..1])).await;
    let refused = json!([{"state": "refused", "error": "list_notes has no Grant"}]);
    assert_eq!(granted["outcomes"], refused);
    assert_eq!(taking.agents.platformed.rows("run").await, 1);
}

#[tokio::test]
async fn one_over_its_limits_saves_nothing_in_postgres() {
    let taking = Taking::begun().await;
    let platformed = &taking.agents.platformed;
    let many = vec!["{}"; 200];
    let half = format!(r#"{{"page":"{}"}}"#, "x".repeat(60_000));
    let heavy = vec![half.as_str(); 9];
    for (first, inputs) in [(1, &[][..]), (2, &many), (1, &heavy)] {
        let asked = platformed.ask_together(&taking.run, (first, "list_notes", inputs));
        assert_eq!(asked.await.status, 400);
    }
    assert_eq!(platformed.rows("run").await, 1);
}

/// A replay asks for the same call, whole: not in parts, with more or fewer inputs, or for one of them
/// alone.
#[tokio::test]
async fn one_asked_again_as_another_call_diverges_in_postgres() {
    let others: [(u32, &str, &[&str]); 5] = [
        (1, "list_notes", &PAGES[..1]),
        (1, "list_notes", &[PAGES[1], PAGES[0]]),
        (1, "list_notes", &PAGES),
        (2, "list_notes", &PAGES[1..2]),
        (1, "add_note", &PAGES[..2]),
    ];
    let taking = Taking::begun().await;
    taking.asks_together((1, "list_notes", &PAGES[..2])).await;
    for other in others {
        let asked = taking.asks_together(other).await;
        // Fewer inputs are told by the next call, or by the end of the script.
        let decision = if other.2.len() == 1 && other.0 == 1 {
            "going"
        } else {
            "diverged"
        };
        assert_eq!(asked["decision"], decision, "{other:?}");
    }
    let alone = taking.asks((1, "list_notes", PAGES[0])).await;
    assert_eq!(alone, json!({"decision": "diverged"}));
}

/// Of two runs that end at once, the second sees how the first did, so the script is queued once.
#[tokio::test]
async fn runs_that_end_at_once_queue_their_script_once_in_postgres() {
    let taking = Taking::begun().await;
    let agents = &taking.agents;
    let notes = [NOTE; 4];
    taking.asks_together((1, "add_note", &notes)).await;
    let mut writes = Vec::new();
    for _ in notes {
        let write = agents.next("add_note").await;
        taking.write_waits(&write).await;
        writes.push(write);
    }
    assert_eq!(
        taking.asks_together((1, "add_note", &notes)).await,
        json!({"decision": "wait"})
    );
    assert_eq!(taking.keeps(COMPONENT).await.status, 204);
    assert_eq!(taking.ends(("waiting", "")).await, 204);
    agents
        .admin_sql("UPDATE run SET state = 'running' WHERE parent_run_id IS NOT NULL")
        .await;
    let platformed = &agents.platformed;
    let ends = writes
        .iter()
        .map(|write| platformed.finish_as(write, ("succeeded", "{}"), &[]));
    for ended in futures_util::future::join_all(ends).await {
        assert_eq!(ended.status, 204);
    }
    assert_eq!(taking.state().await, "queued");
    let states = agents.texts(DECIDED).await;
    assert_eq!(states[1..], ["add_note 1 succeeded"; 4]);
}

/// What the script is told comes from what the engine saved of each run, not from its tool's words.
#[tokio::test]
async fn each_state_is_told_apart_in_postgres() {
    let taking = Taking::begun().await;
    let agents = &taking.agents;
    let platformed = &agents.platformed;
    let call = (1, "list_notes", &PAGES[..]);
    taking.asks_together(call).await;
    let refused = agents.next("list_notes").await;
    let decided = platformed.ask_call(&refused, 1, "notes.create").await;
    assert_eq!(decided.json()["reason"], "not_used");
    let sent = agents.next("list_notes").await;
    let decided = platformed.ask_with(&sent, (1, "notes.list"), "").await;
    let request = &decided.json()["request"];
    assert_eq!(platformed.record_body(&sent, request, "").await.status, 201);
    let other = agents.next("list_notes").await;
    for (run, outcome) in [
        (&refused, "failed"),
        (&sent, "failed"),
        (&other, "diverged"),
    ] {
        let ended = platformed.finish_as(run, (outcome, "why"), &[]).await;
        assert_eq!(ended.status, 204);
    }
    let answered = taking.asks_together(call).await;
    assert_eq!(states(&answered), ["refused", "uncertain", "diverged"]);
}

/// A call refused before it is read, or once it was let out, is as refused as one its tool never uses.
#[tokio::test]
async fn a_call_over_its_limits_or_refused_by_the_record_is_told_as_refused_in_postgres() {
    let taking = Taking::begun().await;
    let agents = &taking.agents;
    let platformed = &agents.platformed;
    let call = (1, "list_notes", &PAGES[..2]);
    taking.asks_together(call).await;
    let long = agents.next("list_notes").await;
    let body = "a".repeat(protocol::CALL_BODY_MAX_BYTES + 1);
    let asked = platformed.ask_with(&long, (1, "notes.list"), &body).await;
    assert_eq!(asked.status, 400);
    let let_out = agents.next("list_notes").await;
    let decided = platformed.ask_with(&let_out, (1, "notes.list"), "").await;
    let request = &decided.json()["request"];
    let revoked = platformed.revoke_credential(&agents.admin, "notes");
    assert_eq!(revoked.await.status, 200);
    let recorded = platformed.record_body(&let_out, request, "").await;
    assert_eq!(recorded.status, 409);
    for run in [&long, &let_out] {
        let ended = platformed.finish_as(run, ("failed", "why"), &[]).await;
        assert_eq!(ended.status, 204);
    }
    let answered = taking.asks_together(call).await;
    assert_eq!(states(&answered), ["refused", "refused"]);
}

#[tokio::test]
async fn a_revocation_refuses_the_runs_that_did_not_start_in_postgres() {
    let taking = Taking::begun().await;
    let agents = &taking.agents;
    let call = (1, "list_notes", &PAGES[..2]);
    taking.asks_together(call).await;
    let running = agents.next("list_notes").await;
    let revoked = agents.platformed.revoke_credential(&agents.admin, "notes");
    assert_eq!(revoked.await.status, 200);
    assert_eq!(taking.asks_together(call).await, going());
    agents.read_ends(&running, "[]").await;
    let answered = taking.asks_together(call).await;
    assert_eq!(states(&answered), ["done", "refused"]);
}

/// The state of each outcome `answered` holds, in order.
fn states(answered: &Value) -> Vec<&str> {
    let outcomes = answered["outcomes"].as_array().unwrap();
    let states = outcomes.iter().map(|outcome| outcome["state"].as_str());
    states.map(Option::unwrap).collect()
}
