//! How a script ends other than by its last line: a no, an approval that expired, a run that is no
//! replay of the one before, its own error, and an engine that cannot run it any more.

use super::*;

#[tokio::test]
async fn a_no_to_a_write_ends_its_script_as_rejected_in_postgres() {
    let (taking, write, approval) = Taking::waiting().await;
    let platformed = &taking.agents.platformed;
    assert_eq!(platformed.reject_run(&approval).await.status, 200);
    assert_eq!(platformed.run_state(&write).await.0, "rejected");
    assert_eq!(taking.state().await, "rejected");
    let ended = taking.ended().await;
    assert_eq!(ended["state"], "failed");
    assert_eq!(ended["error"]["code"], "rejected");
    assert!(taking.agents.asked()[1].to_string().contains("rejected"));
    assert!(platformed.hand_out_on(COMPONENT).await.is_none());
}

#[tokio::test]
async fn an_approval_that_expires_ends_its_script_as_expired_in_postgres() {
    let (taking, _, approval) = Taking::waiting().await;
    let agents = &taking.agents;
    agents
        .admin_sql("UPDATE approval SET expires_at = now() - interval '1 second'")
        .await;
    assert_eq!(agents.platformed.approve_run(&approval).await.status, 409);
    assert_eq!(taking.state().await, "expired");
    assert_eq!(taking.ended().await["error"]["code"], "expired");
}

/// The script goes on, told that its tool failed, since it may do without it.
#[tokio::test]
async fn a_revocation_fails_the_write_a_script_waits_for_and_the_script_goes_on_in_postgres() {
    let (taking, write, _) = Taking::waiting().await;
    let agents = &taking.agents;
    let revoked = agents.platformed.revoke_credential(&agents.admin, "notes");
    assert_eq!(revoked.await.status, 200);
    assert_eq!(agents.platformed.run_state(&write).await.0, "failed");
    assert_eq!(agents.next("run_script").await, taking.run);
    let asked = taking.asks((1, "add_note", NOTE)).await;
    assert_eq!(asked["decision"], "failed");
}

/// The answer may come while the script still runs, before it reports that it waits.
#[tokio::test]
async fn a_no_before_the_script_reports_that_it_waits_ends_it_in_postgres() {
    let taking = Taking::begun().await;
    taking.asks((1, "add_note", NOTE)).await;
    let write = taking.agents.next("add_note").await;
    taking.write_waits(&write).await;
    let approval = taking.approval().await;
    let platformed = &taking.agents.platformed;
    assert_eq!(platformed.reject_run(&approval).await.status, 200);
    assert_eq!(taking.state().await, "running");
    let asked = taking.asks((1, "add_note", NOTE)).await;
    assert_eq!(asked, json!({"decision": "wait"}));
    assert_eq!(taking.ends(("waiting", "")).await, 204);
    assert_eq!(taking.state().await, "rejected");
    assert_eq!(taking.ended().await["error"]["code"], "rejected");
}

/// The write may be approved and end while the script still runs: whichever comes second of its end
/// and the script's report that it waits queues the script, once.
#[tokio::test]
async fn a_write_that_ends_before_the_script_reports_that_it_waits_queues_it_once_in_postgres() {
    let taking = Taking::begun().await;
    taking.asks((1, "add_note", NOTE)).await;
    let agents = &taking.agents;
    let write = agents.next("add_note").await;
    taking.write_waits(&write).await;
    let asked = taking.asks((1, "add_note", NOTE)).await;
    assert_eq!(asked, json!({"decision": "wait"}));
    let approval = taking.approval().await;
    assert_eq!(agents.platformed.approve_run(&approval).await.status, 200);
    taking.write_ends(&write).await;
    assert_eq!(taking.state().await, "running");
    assert_eq!(taking.keeps(COMPONENT).await.status, 204);
    assert_eq!(taking.ends(("waiting", "")).await, 204);
    assert_eq!(agents.next("run_script").await, taking.run);
    assert!(agents.platformed.hand_out_on(COMPONENT).await.is_none());
}

#[tokio::test]
async fn a_script_that_asks_for_something_else_when_it_runs_again_diverges_in_postgres() {
    let others = [
        (1, "add_note", r#"{"text": "other"}"#),
        (1, "list_notes", NOTE),
        (2, "add_note", NOTE),
    ];
    for other in others {
        let (taking, write, approval) = Taking::waiting().await;
        let agents = &taking.agents;
        agents.platformed.approve_run(&approval).await;
        taking.write_ends(&write).await;
        assert_eq!(agents.next("run_script").await, taking.run);
        assert_eq!(taking.asks(other).await, json!({"decision": "diverged"}));
        assert_eq!(taking.ends(("diverged", "")).await, 204);
        assert_eq!(taking.ended().await["error"]["code"], "diverged");
        assert_eq!(agents.platformed.rows("run").await, 2);
    }
}

#[tokio::test]
async fn a_script_that_calls_fewer_tools_when_it_runs_again_diverges_in_postgres() {
    let (taking, write, approval) = Taking::waiting().await;
    taking.agents.platformed.approve_run(&approval).await;
    taking.write_ends(&write).await;
    taking.agents.next("run_script").await;
    assert_eq!(taking.ends(("succeeded", r#"{"value":1}"#)).await, 204);
    assert_eq!(taking.state().await, "diverged");
    assert_eq!(taking.ended().await["error"]["code"], "diverged");
}

#[tokio::test]
async fn a_script_that_fails_gives_the_model_its_error_and_its_line_in_postgres() {
    let taking = Taking::begun().await;
    let error = r#"{"error":"NameError: x","line":2,"printed":"a"}"#;
    assert_eq!(taking.ends(("failed", error)).await, 204);
    let ended = taking.ended().await;
    assert_eq!(ended["error"]["code"], "script_failed");
    let told = taking.agents.asked()[1].to_string();
    assert!(told.contains("NameError: x"), "{told}");
}

#[tokio::test]
async fn a_script_the_engine_cannot_run_any_more_ends_saying_so_in_postgres() {
    let (taking, write, approval) = Taking::waiting().await;
    let agents = &taking.agents;
    agents.platformed.approve_run(&approval).await;
    taking.write_ends(&write).await;
    agents.platformed.hand_out_on(LATER).await.unwrap();
    assert_eq!(taking.ends(("engine_changed", "")).await, 204);
    assert_eq!(taking.state().await, "failed");
    assert_eq!(taking.ended().await["error"]["code"], "engine_changed");
}

#[tokio::test]
async fn a_script_waits_only_once_the_component_it_began_with_is_kept_in_postgres() {
    let taking = Taking::begun().await;
    taking.asks((1, "add_note", NOTE)).await;
    let write = taking.agents.next("add_note").await;
    taking.write_waits(&write).await;
    assert_eq!(taking.ends(("waiting", "")).await, 409);
    assert_eq!(taking.state().await, "running");
    assert_eq!(taking.keeps(LATER).await.status, 409);
    let platformed = &taking.agents.platformed;
    assert_eq!(platformed.script_component(&taking.run).await.status, 404);
    assert_eq!(taking.keeps(COMPONENT).await.status, 204);
    assert_eq!(taking.ends(("waiting", "")).await, 204);
    assert_eq!(taking.keeps(COMPONENT).await.status, 409);
}

#[tokio::test]
async fn a_component_is_kept_while_another_script_needs_it_in_postgres() {
    let (taking, _, approval) = Taking::waiting().await;
    let agents = &taking.agents;
    let session = agents.session().await;
    agents.say(&session, "Again.").await;
    agents.script([chooses(&[("run_script", json!({"script": TEXT}))])]);
    agents.take().await;
    let work = agents.platformed.hand_out_on(COMPONENT).await.unwrap();
    assert_eq!(work["script"]["component_kept"], true);
    agents.platformed.reject_run(&approval).await;
    assert_eq!(taking.state().await, "rejected");
    let other = work["run_id"].as_str().unwrap();
    let kept = agents.platformed.script_component(other).await;
    assert_eq!(kept.body, COMPONENT.as_bytes());
    agents.read_ends(other, r#"{"value":1}"#).await;
    let left = agents.texts("SELECT sha256 FROM script_component").await;
    assert!(left.is_empty(), "{left:?}");
}

#[tokio::test]
async fn a_script_that_ends_while_its_write_waits_cancels_the_approval_in_postgres() {
    let taking = Taking::begun().await;
    taking.asks((1, "add_note", NOTE)).await;
    let write = taking.agents.next("add_note").await;
    taking.write_waits(&write).await;
    let approval = taking.approval().await;
    assert_eq!(taking.ends(("failed", r#"{"error":"lost"}"#)).await, 204);
    let platformed = &taking.agents.platformed;
    assert_eq!(platformed.run_state(&write).await.0, "failed");
    assert_ne!(platformed.approve_run(&approval).await.status, 200);
    let states = taking.agents.texts("SELECT state FROM approval").await;
    assert_eq!(states, ["cancelled"]);
}
