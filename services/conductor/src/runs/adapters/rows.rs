//! What a run's queries give back, read as the domain's values; a value a constraint keeps well
//! formed that is not is an unknown error.

use serde_json::Value;
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Row};

use crate::database::StoreError;
use crate::governance::ToolName;
use crate::ids::{AgentSessionId, PersonId, VersionId};

use super::super::domain::{Ended, Held, RunState, Work as RunWork};
use super::postgres::{run_id, unknown};

/// The tool of each of `runs`, and the declared name of the endpoint each of `steps` calls, read in
/// the caller's transaction confined to their project, each as `(id, name)`.
pub async fn names_of(
    connection: &mut PgConnection,
    (runs, steps): (&[String], &[String]),
) -> Result<(Vec<(String, String)>, Vec<(String, String)>), StoreError> {
    let tools = sqlx::query_as("SELECT id::text, tool FROM run WHERE id = ANY($1::uuid[])")
        .bind(runs)
        .fetch_all(&mut *connection)
        .await?;
    let endpoints =
        sqlx::query_as("SELECT id::text, endpoint FROM step WHERE id = ANY($1::uuid[])")
            .bind(steps)
            .fetch_all(connection)
            .await?;
    Ok((tools, endpoints))
}

pub(super) fn tool(row: &PgRow) -> Result<ToolName, StoreError> {
    let tool: String = row.try_get("tool")?;
    ToolName::parse(&tool).ok_or_else(|| unknown(&tool))
}

pub(super) fn person(row: &PgRow) -> Result<Option<PersonId>, StoreError> {
    person_id(row.try_get("person_id")?)
}

pub(super) fn handed_out(row: &PgRow) -> Result<RunWork, StoreError> {
    let run: String = row.try_get("id")?;
    let input: String = row.try_get("input")?;
    let version: Option<String> = row.try_get("version_id")?;
    Ok(RunWork {
        run: run_id(&run)?,
        tool: tool(row)?,
        input: serde_json::from_str::<Value>(&input)
            .map_err(|error| unknown(&error.to_string()))?,
        version: version
            .map(|version| VersionId::parse(&version).map_err(|error| unknown(&error.0)))
            .transpose()?,
    })
}

/// The session step that started a run, if one did.
pub(super) fn session(
    session: Option<String>,
    step: Option<String>,
) -> Result<Option<(AgentSessionId, String)>, StoreError> {
    match (session, step) {
        (Some(session), Some(step)) => Ok(Some((
            AgentSessionId::parse(&session).map_err(|error| unknown(&error.0))?,
            step,
        ))),
        _ => Ok(None),
    }
}

/// A run held for one of its calls, with the session step that started it or its script.
pub(super) fn held(row: &PgRow) -> Result<Held, StoreError> {
    let call: Option<i32> = row.try_get("parent_call")?;
    Ok(Held {
        tool: tool(row)?,
        person: person(row)?,
        session: session(row.try_get("session_id")?, row.try_get("session_step")?)?,
        parent_call: call
            .map(|call| u32::try_from(call).map_err(|_| unknown(&call.to_string())))
            .transpose()?,
        grouped: row.try_get("grouped")?,
        script_ended: row.try_get("script_ended")?,
    })
}

/// What a run's end gives back: its id, its state, the run of the script that started it, the session
/// and the step of it that did, and its person.
pub(super) type EndedRow = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// A run that just ended, as `EndedRow` gives it.
pub(super) fn ended(
    (run, state, parent, started, step, person): EndedRow,
) -> Result<Ended, StoreError> {
    Ok(Ended {
        run: run_id(&run)?,
        state: RunState::parse(&state).ok_or_else(|| unknown(&state))?,
        parent: parent.as_deref().map(run_id).transpose()?,
        session: session(started, step)?,
        person: person_id(person)?,
    })
}

fn person_id(person: Option<String>) -> Result<Option<PersonId>, StoreError> {
    person
        .map(|person| PersonId::parse(&person).map_err(|error| unknown(&error.0)))
        .transpose()
}
