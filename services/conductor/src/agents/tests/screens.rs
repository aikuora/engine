//! A screen an agent answers its person with: offered by every agent, its text always in the answer,
//! kept once with its version and read again as it was shown, only by that person; one that is
//! refused reaches the model with why, and nobody else.

use serde_json::{Value, json};

use crate::database::Work;
use crate::identity::tests::exchange::END_USER;
use crate::identity::tests::modelled::agents as manifest;
use crate::ids::ProjectId;
use crate::trees::{PgTrees, screens};

use super::super::application::Taken;
use super::{Agents, agents_platform, agents_platform_of, chooses, says};

/// What only the screens of these tests hold.
const MARK: &str = "a datum only its person sees";

/// `agents()` with an assistant that may show a note, and screens of the engine's own kinds.
fn showing() -> Value {
    let mut manifest = manifest();
    manifest["components"] = json!([{
        "name": "note",
        "description": "One of the user's notes.",
        "data": {
            "type": "object",
            "properties": {"id": {"type": "integer"}, "text": {"type": "string"}},
            "required": ["id"],
            "additionalProperties": false
        }
    }]);
    manifest["agents"][0]["components"] = json!(["note"]);
    manifest
}

/// A table of one note, with numbers no rounding may change.
fn table() -> Value {
    json!({"title": "Notes", "content": [
        {"kind": "collection", "columns": ["id", "text", "score"],
         "rows": [[18_446_744_073_709_551_615_u64, MARK, 0.300_000_000_000_000_04]]}
    ]})
}

impl Agents {
    /// A session whose assistant showed `input` and then said `Here.`.
    async fn showed(&self, input: Value) -> String {
        let session = self.session().await;
        self.say(&session, "Show my notes.").await;
        self.script([chooses(&[("show", input)]), says("Here.")]);
        assert!(matches!(self.take().await[..], [Ok(Taken::Ended(_))]));
        session
    }

    /// What the model read last: the messages of its last call.
    fn read_last(&self) -> String {
        self.asked().last().unwrap()["call"]["messages"].to_string()
    }

    /// The names of the tools offered in the last model call.
    fn offered(&self) -> Vec<Value> {
        let asked = self.asked();
        let tools = asked.last().unwrap()["call"]["tools"].as_array().unwrap();
        tools.iter().map(|tool| tool["name"].clone()).collect()
    }
}

#[tokio::test]
async fn a_screen_is_kept_once_with_its_version_and_read_again_as_it_was_shown_in_postgres() {
    let agents = agents_platform_of(&showing()).await;
    let session = agents.showed(table()).await;
    assert_eq!(agents.offered(), ["add_note", "show"]);
    assert!(agents.read_last().contains(r#""output":{"shown":true}"#));
    assert_eq!(
        agents.kinds(&session).await,
        ["message", "answer", "answer", "turn_ended"]
    );
    let shown = agents.events(&session).await[1]["event"].clone();
    let tree = &shown["tree"];
    let surface = &tree["message"]["createSurface"];
    assert_eq!(tree["version"], 1);
    assert_eq!(surface["surfaceId"], tree["id"]);
    assert_eq!(agents.events(&session).await[2]["event"].get("tree"), None);
    let catalog = surface["catalogId"].as_str().unwrap();
    assert!(catalog.starts_with("urn:aikuora:catalog:") && catalog.ends_with(":assistant"));
    let written = surface["components"].to_string();
    for value in ["18446744073709551615", "0.30000000000000004", MARK] {
        assert!(written.contains(value), "{value}: {written}");
    }
    assert!(shown["text"].as_str().unwrap().contains(MARK));
    assert_eq!(agents.events(&session).await[1]["event"], shown);
}

#[tokio::test]
async fn a_turn_taken_up_again_shows_nothing_twice_in_postgres() {
    let agents = agents_platform_of(&showing()).await;
    let session = agents.session().await;
    agents.say(&session, "Show and add.").await;
    let add = ("add_note", json!({"text": "hello"}));
    agents.script([chooses(&[("show", table()), add]), says("Done.")]);
    assert!(matches!(agents.take().await[..], [Ok(Taken::Waits)]));
    let first = agents.events(&session).await[1].clone();
    agents.until_it_waits().await;
    agents.approve_and_run(&session, "succeeded").await;
    assert!(matches!(agents.take().await[..], [Ok(Taken::Ended(_))]));
    assert_eq!(agents.events(&session).await[1], first);
    let events = agents.events(&session).await;
    let shown = events
        .iter()
        .filter(|kept| kept["event"]["type"] == "answer" && kept["event"]["tree"].is_object());
    assert_eq!(shown.count(), 1);
    let kept: i64 =
        sqlx::query_scalar("SELECT count(*) FROM interface_tree WHERE message IS NOT NULL")
            .fetch_one(&agents.platformed.database.admin)
            .await
            .unwrap();
    assert_eq!(kept, 1);
}

/// Interface attacks 1 and 13, at the agent loop: what `trees` refuses never reaches the app.
#[tokio::test]
async fn a_refused_screen_reaches_the_model_with_why_and_the_app_with_no_part_of_it_in_postgres() {
    let agents = agents_platform_of(&showing()).await;
    for (content, at) in [
        (
            json!([{"kind": "text", "text": MARK, "onClick": "alert(1)"}]),
            "content[0]",
        ),
        (
            json!([{"kind": "value", "label": MARK, "value": {"call": "openUrl"}}]),
            "content[0].value",
        ),
        (json!([{"kind": "media", "address": MARK}]), "content[0]"),
        (
            json!([{"kind": "text", "text": MARK.repeat(1000)}]),
            "content[0].text",
        ),
    ] {
        let session = agents.showed(json!({"content": content})).await;
        assert_eq!(
            agents.kinds(&session).await,
            ["message", "tree_refused", "answer", "turn_ended"]
        );
        let refused = agents.events(&session).await[1]["event"].clone();
        assert_eq!(refused["error"]["code"], "tree_refused");
        assert_eq!(refused["error"]["parameters"]["at"], at);
        assert!(!refused.to_string().contains(MARK), "{refused}");
        let why = &refused["error"]["parameters"]["why"];
        assert!(agents.read_last().contains(&why.to_string()));
    }
}

#[tokio::test]
async fn the_next_turn_reads_as_text_what_the_agent_showed_in_postgres() {
    let agents = agents_platform_of(&showing()).await;
    let session = agents.showed(table()).await;
    agents.say(&session, "What is its text?").await;
    agents.script([says("As you saw.")]);
    agents.take().await;
    let read = agents.read_last();
    assert!(
        read.contains("[show gave the person this screen]") && read.contains(MARK),
        "{read}"
    );
}

/// Interface attack 8, in part: a screen is read only by the person it was shown to.
#[tokio::test]
async fn a_screen_is_unknown_to_another_person_and_another_project_in_postgres() {
    let agents = agents_platform_of(&showing()).await;
    let session = agents.showed(table()).await;
    let someone = agents.platformed.end_user("someone-else").await;
    let mine = agents.platformed.end_user(END_USER).await;
    assert_eq!(agents.events_as(&mine, &session).await.status, 200);
    let theirs = agents.events_as(&someone, &session).await;
    let unknown = super::new_id(&agents.platformed).await;
    let missing = agents.events_as(&someone, &unknown).await;
    assert_eq!((theirs.status, theirs.json()), (404, missing.json()));

    let tree = agents.events(&session).await[1]["event"]["tree"]["id"].clone();
    let ids = [tree.as_str().unwrap().to_owned()];
    let own = ProjectId::parse(agents.project()).unwrap();
    let other = ProjectId::parse(&unknown).unwrap();
    for (project, found) in [(own, 1), (other, 0)] {
        let pool = &agents.platformed.database.app;
        let mut work = Work::begin(pool, &project).await.unwrap();
        let read = screens(&PgTrees, &mut work, &ids, true).await.unwrap();
        assert_eq!(read.len(), found);
    }
}

/// Nothing is declared for a table: the agent of an earlier project answers with one too.
#[tokio::test]
async fn an_agent_without_components_shows_a_table_and_no_component_in_postgres() {
    let agents = agents_platform().await;
    let session = agents.showed(table()).await;
    assert_eq!(agents.offered(), ["add_note", "show"]);
    let events = agents.events(&session).await;
    assert!(events[1]["event"]["tree"].is_object());
    let note = json!({"content": [{"kind": "component", "name": "note", "data": {"id": 1}}]});
    let session = agents.showed(note).await;
    assert_eq!(agents.kinds(&session).await[1], "tree_refused");
}

/// A builder's own component is checked against its schema, and its data kept as written.
#[tokio::test]
async fn a_component_is_shown_with_the_data_it_declares_and_no_other_in_postgres() {
    let agents = agents_platform_of(&showing()).await;
    let note =
        |data: Value| json!({"content": [{"kind": "component", "name": "note", "data": data}]});
    let session = agents.showed(note(json!({"id": 7, "text": MARK}))).await;
    let answer = agents.events(&session).await[1]["event"].clone();
    let drawn = &answer["tree"]["message"]["createSurface"]["components"][1];
    assert_eq!(
        drawn,
        &json!({"id": "n1", "component": "note", "data": {"id": 7, "text": MARK}})
    );
    assert_eq!(answer["text"], format!("note:\nid: 7\ntext: {MARK}"));
    for (data, named) in [
        (json!({"id": 7, "owner": MARK}), "owner"),
        (json!({"id": MARK}), "/id"),
        (json!({"text": "a"}), "id"),
    ] {
        let session = agents.showed(note(data)).await;
        let refused = agents.events(&session).await[1]["event"].to_string();
        assert!(
            refused.contains("tree_refused") && refused.contains(named),
            "{refused}"
        );
        assert!(!refused.contains(MARK), "{refused}");
    }
}

/// A project that had a tool named `show` before the engine did keeps it: its agent runs that tool,
/// with its own input, and answers with text.
#[tokio::test]
async fn an_agent_with_its_own_tool_named_show_keeps_it_and_shows_no_screen_in_postgres() {
    let agents = agents_platform_of(&with_its_own_show()).await;
    let session = agents.session().await;
    agents.say(&session, "Show it.").await;
    agents.script([
        chooses(&[("show", json!({"text": "hello"}))]),
        says("Done."),
    ]);
    agents.take().await;
    assert_eq!(agents.offered(), ["show"]);
    let call = agents.events(&session).await[1]["event"].clone();
    assert_eq!(
        (&call["type"], &call["tool"]),
        (&json!("tool_call"), &json!("show"))
    );
}

/// `manifest()` with its writing tool, which waits for its approval, named `show`.
fn with_its_own_show() -> Value {
    let mut own = manifest();
    own["tools"][0]["name"] = json!("show");
    own["agents"][0]["tools"] = json!(["show"]);
    own
}

/// `with_its_own_show()` with the tool `add_note` too, which its agent does not offer.
fn with_both() -> Value {
    let mut both = with_its_own_show();
    let add_note = manifest()["tools"][0].clone();
    both["tools"].as_array_mut().unwrap().push(add_note);
    both
}

/// A turn goes on with the `show` it offered: the project's own, whose write a person approved, keeps
/// its result though its agent in the newest version has no such tool.
#[tokio::test]
async fn an_agent_that_drops_its_own_show_mid_turn_keeps_the_result_of_its_write_in_postgres() {
    let agents = agents_platform_of(&with_its_own_show()).await;
    let session = agents.session().await;
    agents.say(&session, "Show it.").await;
    agents.script([
        chooses(&[("show", json!({"text": "hello"}))]),
        says("Done."),
    ]);
    assert!(matches!(agents.take().await[..], [Ok(Taken::Waits)]));
    agents.until_it_waits().await;
    let mut without = with_both();
    without["agents"][0]["tools"] = json!(["add_note"]);
    agents.platformed.deploy(&without).await;
    agents.approve_and_run(&session, "succeeded").await;
    assert!(matches!(agents.take().await[..], [Ok(Taken::Ended(_))]));
    assert_eq!(
        agents.kinds(&session).await,
        [
            "message",
            "tool_call",
            "tool_waiting",
            "tool_result",
            "answer",
            "turn_ended"
        ]
    );
}

/// The other way: the screen a model wrote for its person never reaches a tool named `show` that the
/// project adds mid-turn.
#[tokio::test]
async fn a_screen_never_reaches_a_tool_named_show_that_is_added_mid_turn_in_postgres() {
    let agents = agents_platform_of(&manifest()).await;
    let session = agents.session().await;
    agents.say(&session, "Add it and show it.").await;
    let add = ("add_note", json!({"text": "hello"}));
    agents.script([chooses(&[add, ("show", table())]), says("Done.")]);
    assert!(matches!(agents.take().await[..], [Ok(Taken::Waits)]));
    agents.until_it_waits().await;
    agents.platformed.deploy(&with_both()).await;
    agents.approve_and_run(&session, "succeeded").await;
    assert!(matches!(agents.take().await[..], [Ok(Taken::Ended(_))]));
    let events = agents.events(&session).await;
    let shown = events
        .iter()
        .filter(|kept| kept["event"]["type"] == "answer" && kept["event"]["tree"].is_object());
    assert_eq!(shown.count(), 1, "{events:?}");
}
