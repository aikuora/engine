//! Approvals attacks 29 and 30: nothing in a list is hidden, and an answer holds only for the writes its
//! person was shown. Each is its own test, named as what it defends.

use crate::governance::sweep_approvals;
use crate::runs::sweep_lost;

use super::lists::{facts, values};
use super::*;

const SOMEONE: &str = "someone-else";

impl Taking {
    /// Three writes that wait in one list, whose script waits: their runs, and the list.
    fn listed() -> Pin<Box<impl Future<Output = (Self, Vec<String>, String)>>> {
        Box::pin(async {
            let taking = Self::begun().await;
            let writes = taking.writes_wait(3).await;
            taking.script_waits(3).await;
            let (list, _) = taking.lists().await.remove(0);
            (taking, writes, list)
        })
    }

    /// The id of the approval of the write `run`.
    async fn approval_of(&self, run: &str) -> String {
        sqlx::query_scalar("SELECT id::text FROM approval WHERE run_id = $1::uuid")
            .bind(run)
            .fetch_one(&self.agents.platformed.database.admin)
            .await
            .unwrap()
    }

    /// Nobody holds any run, as once `sandbox` stopped, and the sweep looks.
    async fn loses_all(&self) {
        self.agents
            .admin_sql("UPDATE run SET held_until = now() - interval '1 second'")
            .await;
        sweep_lost(&self.agents.platformed.platform).await;
    }
}

#[tokio::test]
async fn an_answer_that_does_not_say_what_it_saw_approves_nothing_in_postgres() {
    let (taking, _, list) = Taking::listed().await;
    let platformed = &taking.agents.platformed;
    let token = platformed.end_user(END_USER).await;
    let refused: [(u64, &str, Option<&[&str]>, u16); 8] = [
        // What an earlier `client` sends, which shows no list.
        (1, "approve", None, 409),
        (2, "approve", Some(&[]), 409),
        (1, "approve", Some(&["write-4"]), 409),
        (1, "approve", Some(&["write-1", "write-1"]), 409),
        (1, "approve", Some(&["write-1-fact-text"]), 409),
        (1, "write-1", Some(&[]), 409),
        (1, "approve", Some(&[""]), 400),
        (1, "approve", Some(&["write-1"; 51]), 400),
    ];
    for answer in refused {
        let (version, node, out, status) = answer;
        let answered = platformed.answer_list_as(&token, &list, (version, node, out));
        assert_eq!(answered.await.status, status, "{answer:?}");
    }
    assert_eq!(taking.approval_states().await, ["pending"; 3]);
    taking.hands_out_nothing().await;
}

/// A write approved in a list leaves only as it was shown there.
#[tokio::test]
async fn an_approved_write_of_a_list_never_leaves_with_another_value_in_postgres() {
    let (taking, writes, list) = Taking::listed().await;
    let approved = taking.answers(&list, "approve", Some(&[])).await;
    assert_eq!(approved, 200);
    assert_eq!(taking.agents.next("add_note").await, writes[0]);
    let changed = taking.decided(&writes[0], (1, &facts(2))).await;
    assert_eq!(changed["reason"], "diverged");
    let sent = "SELECT count(*)::text FROM step WHERE state = 'sent'";
    assert_eq!(taking.agents.texts(sent).await, ["0"]);
}

#[tokio::test]
async fn a_list_is_read_and_answered_only_by_who_asked_and_only_whole_in_postgres() {
    let (taking, writes, list) = Taking::listed().await;
    let platformed = &taking.agents.platformed;
    let (token, other) = (
        platformed.end_user(END_USER).await,
        platformed.end_user(SOMEONE).await,
    );
    assert_eq!(platformed.read_approval_as(&other, &list).await.status, 404);
    let answered = platformed.answer_list_as(&other, &list, (1, "approve", Some(&[])));
    assert_eq!(answered.await.status, 404);
    for write in &writes {
        let alone = taking.approval_of(write).await;
        assert_eq!(
            platformed.read_approval_as(&token, &alone).await.status,
            404
        );
        for out in [None, Some(&[][..])] {
            let answered = platformed.answer_list_as(&token, &alone, (1, "approve", out));
            assert_eq!(answered.await.status, 404);
        }
        assert_eq!(platformed.read_tool_call(write).await["approval_id"], list);
    }
    let read = platformed.read_approval_as(&token, &list).await.json();
    assert_eq!(read["tree"], taking.lists().await[0].1);
    assert_eq!(read["state"], "pending");
    assert_eq!(taking.approval_states().await, ["pending"; 3]);
}

/// A write that may still come is never added to a list that was seen: none is shown before.
#[tokio::test]
async fn a_list_is_shown_only_once_no_other_write_can_come_in_postgres() {
    let taking = Taking::begun().await;
    assert_eq!(taking.asks_for_writes((1, 3)).await, going());
    let mut writes = Vec::new();
    for place in 1..=3 {
        let write = taking.agents.next("add_note").await;
        if place > 1 {
            taking.waits_with(&write, &facts(place)).await;
        }
        writes.push(write);
    }
    assert_eq!(taking.lists().await, []);
    let platformed = &taking.agents.platformed;
    let token = platformed.end_user(END_USER).await;
    let gathered = taking.approval_of(&writes[1]).await;
    let read = platformed.read_approval_as(&token, &gathered).await;
    assert_eq!(read.status, 404);
    let answered = platformed.approve_run_as(&token, &gathered).await;
    assert_eq!(answered.status, 404);
    let read = platformed.read_tool_call(&writes[1]).await;
    assert!(read.get("approval_id").is_none_or(Value::is_null));
    sweep_approvals(&platformed.platform).await;
    assert_eq!(taking.approval_states().await, ["pending"; 2]);
    taking.waits_with(&writes[0], &facts(1)).await;
    let lists = taking.lists().await;
    assert_eq!(lists.len(), 1);
    assert_eq!(values(&lists[0].1), ["note 1", "note 2", "note 3"]);
}

#[tokio::test]
async fn of_two_answers_at_once_only_one_counts_in_postgres() {
    let (taking, _, list) = Taking::listed().await;
    let (yes, no) = tokio::join!(
        taking.answers(&list, "approve", Some(&["write-1"])),
        taking.answers(&list, "reject", None),
    );
    let mut statuses = [yes, no];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409]);
    let states = taking.approval_states().await;
    if yes == 200 {
        assert_eq!(states, ["rejected", "approved", "approved"]);
    } else {
        assert_eq!(states, ["rejected"; 3]);
    }
    let entries = "SELECT kind FROM record_entry
                   WHERE kind IN ('approval.approved', 'approval.rejected')";
    assert_eq!(taking.agents.texts(entries).await.len(), 3);
}

/// A no before the script reports that it waits already stops the other lists.
#[tokio::test]
async fn a_no_leaves_no_other_list_to_approve_in_postgres() {
    let taking = Taking::begun().await;
    taking.writes_wait(51).await;
    let lists = taking.lists().await;
    assert_eq!(taking.answers(&lists[1].0, "reject", None).await, 200);
    assert_eq!(taking.state().await, "running");
    assert_eq!(taking.answers(&lists[0].0, "approve", Some(&[])).await, 409);
    taking.script_waits(51).await;
    assert_eq!(taking.state().await, "rejected");
    taking.hands_out_nothing().await;
}

/// A no counts too while the script, taken back after a restart, has not asked for its writes again.
#[tokio::test]
async fn a_no_while_a_script_starts_again_stops_the_other_lists_in_postgres() {
    let taking = Taking::begun().await;
    taking.writes_wait(51).await;
    let lists = taking.lists().await;
    taking.loses_all().await;
    assert_eq!(taking.agents.next("run_script").await, taking.run);
    assert_eq!(taking.answers(&lists[1].0, "reject", None).await, 200);
    assert_eq!(taking.answers(&lists[0].0, "approve", Some(&[])).await, 409);
    taking.script_waits(51).await;
    assert_eq!(taking.state().await, "rejected");
    taking.hands_out_nothing().await;
}

/// Once its script ended, a run whose write was approved leaves that write and no other.
#[tokio::test]
async fn an_approved_run_of_an_ended_script_makes_no_other_call_in_postgres() {
    let taking = Taking::begun().await;
    let writes = taking.writes_wait(51).await;
    taking.script_waits(51).await;
    let lists = taking.lists().await;
    assert_eq!(taking.answers(&lists[0].0, "approve", Some(&[])).await, 200);
    assert_eq!(taking.answers(&lists[1].0, "reject", None).await, 200);
    let platformed = &taking.agents.platformed;
    let write = &writes[0];
    assert_eq!(&taking.agents.next("add_note").await, write);
    let sent = taking.sends(write, &facts(1)).await;
    let answered = json!({"answered": {"status": 201, "body": "{}"}});
    platformed.report(&sent["entry_id"], &answered).await;
    for endpoint in ["notes.create", "notes.list"] {
        let other = platformed.ask_with(write, (2, endpoint), &facts(2)).await;
        assert_eq!(other.json()["decision"], "refused", "{endpoint}");
    }
    assert_eq!(taking.lists().await.len(), 2);
}

/// `sandbox` stops while a write runs before its list is made, and while the approved ones leave: the list
/// is made once, and each write leaves once.
#[tokio::test]
async fn a_restart_shows_one_list_and_sends_each_write_once_in_postgres() {
    let taking = Taking::begun().await;
    assert_eq!(taking.asks_for_writes((1, 2)).await, going());
    let platformed = &taking.agents.platformed;
    let first = taking.agents.next("add_note").await;
    let decided = taking.decided(&first, (1, &facts(1))).await;
    assert_eq!(decided, json!({"decision": "wait"}));
    taking.loses_all().await;
    assert_eq!(taking.lists().await, []);
    // The script was lost too, and is taken again before what it asked for.
    assert_eq!(taking.agents.next("run_script").await, taking.run);
    assert_eq!(taking.agents.next("add_note").await, first);
    taking.waits_with(&first, &facts(1)).await;
    let second = taking.agents.next("add_note").await;
    taking.waits_with(&second, &facts(2)).await;
    taking.script_waits(2).await;
    taking.loses_all().await;
    let lists = taking.lists().await;
    assert_eq!(lists.len(), 1);
    assert_eq!(values(&lists[0].1), ["note 1", "note 2"]);
    assert_eq!(taking.answers(&lists[0].0, "approve", Some(&[])).await, 200);
    assert_eq!(taking.agents.next("add_note").await, first);
    taking.sends(&first, &facts(1)).await;
    taking.loses_all().await;
    assert_eq!(taking.agents.next("add_note").await, first);
    let again = taking.decided(&first, (1, &facts(1))).await;
    assert_eq!(again["reason"], "uncertain");
    let ended = platformed.finish_as(&first, ("failed", "unknown"), &[]);
    assert_eq!(ended.await.status, 204);
    taking.leaves(&second, &facts(2)).await;
    assert_eq!(taking.agents.next("run_script").await, taking.run);
    let answered = taking.asks_for_writes((1, 2)).await;
    assert_eq!(answered["outcomes"][0]["state"], "uncertain");
    assert_eq!(answered["outcomes"][1]["state"], "done");
}

/// A revocation leaves no list to approve, and the script is told that each was refused.
#[tokio::test]
async fn a_revocation_cancels_a_list_and_the_script_goes_on_in_postgres() {
    let (taking, _, list) = Taking::listed().await;
    let agents = &taking.agents;
    let revoked = agents.platformed.revoke_credential(&agents.admin, "notes");
    assert_eq!(revoked.await.status, 200);
    assert_eq!(taking.answers(&list, "approve", Some(&[])).await, 409);
    assert_eq!(taking.approval_states().await, ["cancelled"; 3]);
    assert_eq!(agents.next("run_script").await, taking.run);
    let answered = taking.asks_for_writes((1, 3)).await;
    for outcome in answered["outcomes"].as_array().unwrap() {
        assert_eq!(outcome["state"], "refused");
    }
}

/// Interface attack: a call that waits alone is no list, and is not answered as one.
#[tokio::test]
async fn what_is_taken_out_is_said_only_of_a_list_in_postgres() {
    let (taking, _, approval) = Taking::waiting().await;
    assert_eq!(taking.answers(&approval, "approve", Some(&[])).await, 409);
    assert_eq!(taking.approval_states().await, ["pending"]);
    assert_eq!(taking.answers(&approval, "approve", None).await, 200);
}
