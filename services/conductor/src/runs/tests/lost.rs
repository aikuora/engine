//! A run whose `sandbox` stopped, or found another unit away: nobody holds it any more, so it is
//! queued again with its saved steps, and its write leaves once, or is uncertain.

use serde_json::{Value, json};

use crate::identity::tests::governed::{WORK, governed};
use crate::identity::tests::{Call, Platformed};

use super::super::adapters::lost_runs_sweep::sweep_lost;
use super::super::domain::LOST;

impl Platformed {
    /// Every run handed out was last held too long ago, as once its process stopped.
    async fn nobody_holds(&self) {
        sqlx::query("UPDATE run SET held_until = now() - interval '1 second'")
            .execute(&self.database.admin)
            .await
            .unwrap();
    }

    /// Nobody holds any run, and the sweep looks.
    async fn loses_all(&self) {
        self.nobody_holds().await;
        sweep_lost(&self.platform).await;
    }

    /// `sandbox` says it still has `runs`.
    async fn holds(&self, runs: Value) -> u16 {
        let path = "/internal/v1/projects/{project_id}/runs/held";
        let call = Call::new("POST", path, &[&self.project]).json(&json!({"runs": runs}));
        self.send_to(&self.internal, WORK, call).await.status
    }
}

#[tokio::test]
async fn an_approved_write_lost_before_it_was_sent_leaves_once_when_taken_back_in_postgres() {
    let (platform, _) = governed().await;
    let run = platform.running_run().await;
    let decided = platform.ask_call(&run, 1, "notes.create").await.json();
    assert_eq!(decided["decision"], "send");
    platform.loses_all().await;
    assert_eq!(platform.hand_out().await.unwrap()["run_id"], run.as_str());
    let decided = platform.ask_call(&run, 1, "notes.create").await.json();
    assert_eq!(decided["decision"], "send");
    assert_eq!(platform.record(&run).await.status, 201);
    assert_eq!(platform.record(&run).await.status, 409);
    assert_eq!(platform.finish(&run, "succeeded").await.status, 204);
}

#[tokio::test]
async fn a_write_lost_once_it_was_sent_never_leaves_again_in_postgres() {
    let answered = json!({"answered": {"status": 201, "body": "{}"}});
    for (outcome, again) in [
        (None, json!({"decision": "refused", "reason": "uncertain"})),
        (
            Some(answered),
            json!({"decision": "replay", "answer": {"status": 201, "body": "{}"}}),
        ),
    ] {
        let (platform, _) = governed().await;
        let run = platform.running_run().await;
        platform.ask_call(&run, 1, "notes.create").await;
        let sent = platform.record(&run).await;
        assert_eq!(sent.status, 201);
        if let Some(outcome) = outcome {
            let reported = platform.report(&sent.json()["entry_id"], &outcome).await;
            assert_eq!(reported.status, 201);
        }
        platform.loses_all().await;
        assert_eq!(platform.hand_out().await.unwrap()["run_id"], run.as_str());
        let decided = platform.ask_call(&run, 1, "notes.create").await.json();
        assert_eq!(decided, again);
        assert_eq!(platform.record(&run).await.status, 409);
    }
}

#[tokio::test]
async fn a_run_its_process_still_holds_is_not_taken_back_in_postgres() {
    let (platform, _) = governed().await;
    let run = platform.running_run().await;
    platform.nobody_holds().await;
    assert_eq!(platform.holds(json!([run])).await, 204);
    sweep_lost(&platform.platform).await;
    assert_eq!(platform.run_state(&run).await.0, "running");
    assert_eq!(platform.holds(json!(["no-run"])).await, 400);
}

#[tokio::test]
async fn a_run_lost_a_third_time_in_a_row_fails_in_postgres() {
    let (platform, _) = governed().await;
    let run = platform.running_run().await;
    for _ in 0..2 {
        platform.loses_all().await;
        assert_eq!(platform.hand_out().await.unwrap()["run_id"], run.as_str());
    }
    platform.loses_all().await;
    let (state, output) = platform.run_state(&run).await;
    assert_eq!((state.as_str(), output.as_deref()), ("failed", Some(LOST)));
    assert!(platform.hand_out().await.is_none());
}
