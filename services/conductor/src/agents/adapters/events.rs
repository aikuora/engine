//! A session's events in conductor's PostgreSQL: each kept once as its session's next, told to every
//! replica's streams, and read in order. A screen's row names its tree, which alone keeps what it
//! says, so it is read from trees.

use std::collections::HashMap;

use serde_json::Value;
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Row};

use crate::database::{StoreError, Work, unknown};
use crate::ids::{AgentSessionId, ProjectId};
use crate::trees::{KeptScreen, PgTrees, screens};

use super::super::domain::{AnswerTree, Event, Kept};

/// The channel that tells every replica a session kept an event, naming its project, session and
/// sequence.
pub const EVENTS_CHANNEL: &str = "aikuora_session_events";
/// An event's columns.
macro_rules! event_columns {
    () => {
        "seq, turn, body::text AS body,
         to_char(at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS at"
    };
}

pub(super) fn kept(row: &PgRow) -> Result<Kept, StoreError> {
    let body: String = row.try_get("body")?;
    let turn: i32 = row.try_get("turn")?;
    Ok(Kept {
        seq: row.try_get("seq")?,
        turn: u32::try_from(turn).map_err(|_| unknown(&turn.to_string()))?,
        at: row.try_get("at")?,
        event: serde_json::from_str(&body).map_err(|error| unknown(&error.to_string()))?,
    })
}

/// The session's events after `after`, at most `limit`, in order, as part of `work`; each screen's
/// tree with a null message unless `whole`.
pub(super) async fn events_in(
    work: &mut Work,
    id: &AgentSessionId,
    (after, limit): (i64, u32),
    whole: bool,
) -> Result<Vec<Kept>, StoreError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        event_columns!(),
        " FROM session_event WHERE session_id = $1::uuid AND seq > $2 ORDER BY seq LIMIT $3"
    ))
    .bind(id.as_str())
    .bind(after)
    .bind(i64::from(limit))
    .fetch_all(work.connection())
    .await?;
    let mut events: Vec<Kept> = rows.iter().map(kept).collect::<Result<_, _>>()?;
    draw(work, &mut events, whole).await?;
    Ok(events)
}

/// Gives each screen of `events` its message and its text form, which its tree alone keeps.
async fn draw(work: &mut Work, events: &mut [Kept], whole: bool) -> Result<(), StoreError> {
    let ids: Vec<String> = events
        .iter()
        .filter_map(|kept| match &kept.event {
            Event::Answer { tree, .. } => tree.as_ref().map(|tree| tree.id.clone()),
            _ => None,
        })
        .collect();
    let mut screens: HashMap<String, KeptScreen> = screens(&PgTrees, work, &ids, whole)
        .await?
        .into_iter()
        .map(|screen| (screen.id.clone(), screen))
        .collect();
    for kept in events {
        if let Event::Answer {
            text,
            tree: Some(tree),
            ..
        } = &mut kept.event
        {
            let screen = screens
                .remove(&tree.id)
                .ok_or_else(|| unknown("a screen without its tree"))?;
            (tree.message, *text) = (screen.message, screen.text);
        }
    }
    Ok(())
}

/// `event` as its row keeps it: a screen without what its tree keeps.
fn body(event: &Event) -> Result<String, StoreError> {
    let body = match event {
        Event::Answer {
            finish,
            tree: Some(tree),
            ..
        } => serde_json::to_string(&Event::Answer {
            text: String::new(),
            finish: finish.clone(),
            tree: Some(AnswerTree {
                message: Value::Null,
                ..tree.clone()
            }),
        }),
        _ => serde_json::to_string(event),
    };
    body.map_err(|error| unknown(&error.to_string()))
}

/// Keeps `event` as the session's next event, on `connection`, whose transaction holds the
/// session's row, and tells every replica's streams of the session, once it commits.
pub(super) async fn insert_event(
    connection: &mut PgConnection,
    (project, session): (&ProjectId, &AgentSessionId),
    (turn, origin): (i32, &str),
    (seq, event): (i64, &Event),
) -> Result<(), StoreError> {
    let body = body(event)?;
    sqlx::query(
        "WITH kept AS (
             INSERT INTO session_event (project_id, session_id, seq, turn, kind, body, origin)
             VALUES ($1::uuid, $2::uuid, $3, $4, $5, $6::jsonb, $7) RETURNING seq)
         SELECT pg_notify($8, json_build_object('project_id', $1, 'session_id', $2, 'seq', $3)::text)
         FROM kept",
    )
    .bind(project.as_str())
    .bind(session.as_str())
    .bind(seq)
    .bind(turn)
    .bind(event.kind())
    .bind(body)
    .bind(origin)
    .bind(EVENTS_CHANNEL)
    .execute(connection)
    .await?;
    Ok(())
}
