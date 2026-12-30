//! The writes a script asks for together, approved in lists: shown once none of them runs any more, each
//! with every fact, answered at once, and leaving one after another with the values that were shown.

use super::*;

/// The facts of the write at `place`.
pub(super) fn facts(place: usize) -> String {
    json!({"text": format!("note {place}")}).to_string()
}

/// The session's lists, as each `tool_waiting` shows it: its id and its tree.
pub(super) type Lists = Vec<(String, Value)>;

impl Taking {
    /// Asks for `count` writes together at the place `first`: how the call goes.
    pub(super) async fn asks_for_writes(&self, (first, count): (u32, usize)) -> Value {
        let inputs: Vec<String> = (1..=count).map(facts).collect();
        let inputs: Vec<&str> = inputs.iter().map(String::as_str).collect();
        self.asks_together((first, "add_note", &inputs)).await
    }

    /// Runs `count` writes asked for together until each waits: their runs, in order.
    pub(super) async fn writes_wait(&self, count: usize) -> Vec<String> {
        assert_eq!(self.asks_for_writes((1, count)).await, going());
        let mut writes = Vec::new();
        for place in 1..=count {
            let write = self.agents.next("add_note").await;
            self.waits_with(&write, &facts(place)).await;
            writes.push(write);
        }
        writes
    }

    /// The run `write` asks for its call with `facts`, which waits, and ends its attempt.
    pub(super) async fn waits_with(&self, write: &str, facts: &str) {
        let decided = self.decided(write, (1, facts)).await;
        assert_eq!(decided, json!({"decision": "wait"}));
        let platformed = &self.agents.platformed;
        assert_eq!(platformed.finish(write, "waiting").await.status, 204);
    }

    /// The script reports that it waits for `count` writes.
    pub(super) async fn script_waits(&self, count: usize) {
        let asked = self.asks_for_writes((1, count)).await;
        assert_eq!(asked, json!({"decision": "wait"}));
        assert_eq!(self.keeps(COMPONENT).await.status, 204);
        assert_eq!(self.ends(("waiting", "")).await, 204);
    }

    /// Every list the session was shown, in order.
    pub(super) async fn lists(&self) -> Lists {
        let events = self.agents.events(&self.session).await;
        let shown = events.iter().map(|event| &event["event"]);
        shown
            .filter(|event| event["type"] == "tool_waiting")
            .map(|event| {
                assert_eq!(event["tool_call_id"], "t1/a1/c1");
                let id = event["approval_id"].as_str().unwrap().to_owned();
                (id, event["tree"].clone())
            })
            .collect()
    }

    /// Answers `list` with `node`, with `out` taken out, as who asked: its status.
    pub(super) async fn answers(&self, list: &str, node: &str, out: Option<&[&str]>) -> u16 {
        let platformed = &self.agents.platformed;
        let token = platformed.end_user(END_USER).await;
        let answer = platformed.answer_list_as(&token, list, (1, node, out));
        answer.await.status
    }

    /// The write `write`, taken now, leaves with exactly `facts` and ends.
    pub(super) async fn leaves(&self, write: &str, facts: &str) {
        assert_eq!(self.agents.next("add_note").await, write);
        self.sends(write, facts).await;
        self.agents.read_ends(write, r#"{"id":1}"#).await;
    }

    /// What is decided of the call `sequence` of `write`, with `facts`.
    pub(super) async fn decided(&self, write: &str, (sequence, facts): (u32, &str)) -> Value {
        let call = (sequence, "notes.create");
        let platformed = &self.agents.platformed;
        platformed.ask_with(write, call, facts).await.json()
    }

    /// The first call of `write` is let out with `facts` and recorded: what the record answers.
    pub(super) async fn sends(&self, write: &str, facts: &str) -> Value {
        let decided = self.decided(write, (1, facts)).await;
        assert_eq!(decided["decision"], "send");
        let platformed = &self.agents.platformed;
        let sent = platformed.record_body(write, &decided["request"], facts);
        let sent = sent.await;
        assert_eq!(sent.status, 201);
        sent.json()
    }

    pub(super) async fn hands_out_nothing(&self) {
        let platformed = &self.agents.platformed;
        assert!(platformed.hand_out_on(COMPONENT).await.is_none());
    }

    /// The states of the approvals, in the order they were asked for.
    pub(super) async fn approval_states(&self) -> Vec<String> {
        self.agents
            .texts(
                "SELECT approval.state FROM approval JOIN run ON run.id = approval.run_id
                 ORDER BY run.parent_call",
            )
            .await
    }
}

/// The values of the fact `text` of each write `tree` shows, in order.
pub(super) fn values(tree: &Value) -> Vec<String> {
    let children = tree["root"]["children"].as_array().unwrap();
    let effects = children.iter().filter(|child| child["kind"] == "effect");
    effects
        .map(|effect| effect["children"][0]["value"].as_str().unwrap().to_owned())
        .collect()
}

fn numbers(tree: &Value) -> [u64; 4] {
    ["number", "of", "count", "total_count"].map(|name| tree["root"][name].as_u64().unwrap())
}

#[tokio::test]
async fn forty_writes_are_one_list_and_all_but_the_one_taken_out_leave_in_order_in_postgres() {
    let taking = Taking::begun().await;
    let writes = taking.writes_wait(40).await;
    let lists = taking.lists().await;
    let [(list, tree)] = &lists[..] else {
        panic!("{} lists", lists.len())
    };
    assert_eq!(numbers(tree), [1, 1, 40, 40]);
    let shown: Vec<String> = (1..=40).map(|place| format!("note {place}")).collect();
    assert_eq!(values(tree), shown);
    taking.script_waits(40).await;
    taking.hands_out_nothing().await;
    assert_eq!(
        taking.answers(list, "approve", Some(&["write-7"])).await,
        200
    );
    let mut states = ["approved"; 40];
    states[6] = "rejected";
    assert_eq!(taking.approval_states().await, states);
    for (at, write) in writes.iter().enumerate() {
        if at == 6 {
            continue;
        }
        taking.leaves(write, &facts(at + 1)).await;
    }
    assert_eq!(taking.agents.next("run_script").await, taking.run);
    let answered = taking.asks_for_writes((1, 40)).await;
    let outcomes = answered["outcomes"].as_array().unwrap();
    for (at, outcome) in outcomes.iter().enumerate() {
        let expected = if at == 6 {
            json!({"state": "taken_out",
                   "error": "the person took the call out of its list, so nothing was sent"})
        } else {
            json!({"state": "done", "output": r#"{"id":1}"#})
        };
        assert_eq!(outcome, &expected, "{at}");
    }
    assert_eq!(outcomes.len(), 40);
    let sent = "SELECT count(*)::text FROM step WHERE state = 'sent'";
    assert_eq!(taking.agents.texts(sent).await, ["39"]);
    let answers = "SELECT DISTINCT node FROM record_entry
                   WHERE kind IN ('approval.approved', 'approval.rejected') ORDER BY node";
    assert_eq!(taking.agents.texts(answers).await, ["approve", "write-7"]);
}

/// The writes of a list leave one after another: the next starts once the one before it ended.
#[tokio::test]
async fn the_next_write_of_a_list_starts_once_the_one_before_it_ended_in_postgres() {
    let taking = Taking::begun().await;
    let writes = taking.writes_wait(3).await;
    let (list, _) = taking.lists().await.remove(0);
    taking.script_waits(3).await;
    assert_eq!(taking.answers(&list, "approve", Some(&[])).await, 200);
    let agents = &taking.agents;
    assert_eq!(agents.next("add_note").await, writes[0]);
    taking.hands_out_nothing().await;
    let failed = agents
        .platformed
        .finish_as(&writes[0], ("failed", "no"), &[]);
    assert_eq!(failed.await.status, 204);
    assert_eq!(agents.next("add_note").await, writes[1]);
    taking.hands_out_nothing().await;
}

#[tokio::test]
async fn a_hundred_and_twenty_writes_are_three_lists_and_a_no_stops_only_what_has_no_yes_in_postgres()
 {
    let taking = Taking::begun().await;
    let writes = taking.writes_wait(120).await;
    taking.script_waits(120).await;
    let lists = taking.lists().await;
    let shown: Vec<_> = lists.iter().map(|(_, tree)| numbers(tree)).collect();
    assert_eq!(shown, [[1, 3, 50, 120], [2, 3, 50, 120], [3, 3, 20, 120]]);
    let ids: Vec<&str> = lists.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(taking.answers(ids[0], "approve", Some(&[])).await, 200);
    assert_eq!(taking.answers(ids[1], "reject", None).await, 200);
    assert_eq!(taking.state().await, "rejected");
    assert_eq!(taking.answers(ids[2], "approve", Some(&[])).await, 409);
    let mut states = vec!["approved"; 50];
    states.extend(vec!["rejected"; 50]);
    states.extend(vec!["cancelled"; 20]);
    assert_eq!(taking.approval_states().await, states);
    let platformed = &taking.agents.platformed;
    let token = platformed.end_user(END_USER).await;
    for (list, state) in ids.iter().zip(["approved", "rejected", "cancelled"]) {
        let read = platformed.read_approval_as(&token, list).await.json();
        assert_eq!(read["state"], state);
    }
    // The person said yes to these, so they leave though the script ended.
    for (at, write) in writes[..50].iter().enumerate() {
        taking.leaves(write, &facts(at + 1)).await;
    }
    taking.hands_out_nothing().await;
    assert_eq!(taking.ended().await["error"]["code"], "rejected");
}

#[tokio::test]
async fn a_list_rejected_emptied_or_expired_ends_its_script_and_nothing_leaves_in_postgres() {
    let all = ["write-1", "write-2"];
    for (node, out, state) in [
        ("reject", None, "rejected"),
        ("approve", Some(&all[..]), "rejected"),
        ("approve", Some(&[][..]), "expired"),
    ] {
        let taking = Taking::begun().await;
        taking.writes_wait(2).await;
        taking.script_waits(2).await;
        let (list, _) = taking.lists().await.remove(0);
        if state == "expired" {
            taking
                .agents
                .admin_sql("UPDATE approval SET expires_at = now() - interval '1 second'")
                .await;
        }
        let status = if state == "expired" { 409 } else { 200 };
        assert_eq!(taking.answers(&list, node, out).await, status);
        assert_eq!(taking.state().await, state);
        assert_eq!(taking.approval_states().await, [state; 2]);
        taking.hands_out_nothing().await;
        assert_eq!(taking.ended().await["error"]["code"], state);
        let ended = "SELECT state FROM run WHERE parent_run_id IS NOT NULL";
        assert_eq!(taking.agents.texts(ended).await, [state; 2]);
    }
}

/// A tool that writes twice is asked about its second write in another list, once the first ones left.
#[tokio::test]
async fn a_second_write_of_a_run_is_shown_in_a_list_of_its_own_in_postgres() {
    let taking = Taking::begun().await;
    let writes = taking.writes_wait(2).await;
    taking.script_waits(2).await;
    let (list, _) = taking.lists().await.remove(0);
    assert_eq!(taking.answers(&list, "approve", Some(&[])).await, 200);
    let platformed = &taking.agents.platformed;
    let first = &writes[0];
    assert_eq!(&taking.agents.next("add_note").await, first);
    let sent = taking.sends(first, &facts(1)).await;
    let answered = json!({"answered": {"status": 201, "body": "{}"}});
    platformed.report(&sent["entry_id"], &answered).await;
    let second = taking.decided(first, (2, &facts(9))).await;
    assert_eq!(second, json!({"decision": "wait"}));
    assert_eq!(platformed.finish(first, "waiting").await.status, 204);
    assert_eq!(taking.lists().await.len(), 1, "one still runs");
    taking.leaves(&writes[1], &facts(2)).await;
    let lists = taking.lists().await;
    assert_eq!(lists.len(), 2);
    assert_eq!(values(&lists[1].1), ["note 9"]);
    assert_eq!(taking.answers(&lists[1].0, "reject", None).await, 200);
    assert_eq!(taking.state().await, "rejected");
}
