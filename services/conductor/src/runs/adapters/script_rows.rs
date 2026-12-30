//! What the scripts' store reads of its rows: a script's columns, the call saved at a place, and the
//! calls of a session's scripts.

use protocol::ScriptTool;
use serde::Deserialize;

use crate::database::{StoreError, Work, unknown};

use super::super::domain::{AskedTool, KeptCall, RunState, SavedCall, ToolRefusal};

/// A refused call as its script keeps it: the SHA-256 of what was asked, and why; beside them, its
/// tool, when it is one offered, and when, which only a trace reads; and where its group starts, when it
/// was asked for with others in one call.
#[derive(Deserialize)]
struct Refused {
    sha256: String,
    reason: String,
    #[serde(default)]
    group: Option<u32>,
}

/// Each call of the scripts of a session: the runs they started and the calls refused for a tool
/// offered; a script that called none gives one row with no tool.
pub const SESSION_CALLS: &str = "
    SELECT parent.session_step AS step, call.tool, call.state,
           to_char(call.start AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS start,
           (extract(epoch FROM call.ended_at - call.start) * 1000)::bigint AS took
    FROM run parent JOIN script ON script.run_id = parent.id
    LEFT JOIN LATERAL (
        SELECT parent_call AS place, tool, state, created_at AS start, ended_at
        FROM run WHERE parent_run_id = parent.id
        UNION ALL
        SELECT key::integer, value->>'tool', NULL, (value->>'at')::timestamptz,
               (value->>'at')::timestamptz
        FROM jsonb_each(script.refused) WHERE value->>'tool' IS NOT NULL) call ON true
    WHERE parent.session_id = $1::uuid
    ORDER BY parent.created_at, call.place";

/// A script's columns as `begin_script` returns them.
pub type Begun = (String, String, i64, Vec<u8>, String);

/// What `hold_script` reads: the tools offered, the calls of this attempt, the run at the call's
/// place with its output and whether it is the same call, and the refusal kept there.
pub type Saved = (
    String,
    i32,
    Option<String>,
    Option<String>,
    bool,
    Option<String>,
);

pub fn place(sequence: u32) -> i32 {
    i32::try_from(sequence).unwrap_or(i32::MAX)
}

pub fn count(number: i64) -> u32 {
    u32::try_from(number).unwrap_or(u32::MAX)
}

pub fn tools(text: &str) -> Result<Vec<ScriptTool>, StoreError> {
    serde_json::from_str(text).map_err(|error| unknown(&error.to_string()))
}

pub fn state(text: &str) -> Result<RunState, StoreError> {
    RunState::parse(text).ok_or_else(|| unknown(text))
}

/// The SHA-256 of `text`, in lowercase hexadecimal.
pub async fn sha256(work: &mut Work, text: &str) -> Result<String, StoreError> {
    Ok(
        sqlx::query_scalar("SELECT encode(sha256(convert_to($1, 'UTF8')), 'hex')")
            .bind(text)
            .fetch_one(work.connection())
            .await?,
    )
}

/// The call saved at the place of `asked`, as `row` reads it, if one is.
pub async fn saved(
    work: &mut Work,
    asked: &AskedTool<'_>,
    (started, output, same, refused): (Option<String>, Option<String>, bool, Option<String>),
) -> Result<Option<SavedCall>, StoreError> {
    if let Some(started) = started {
        let kept = KeptCall::Started(state(&started)?, output);
        return Ok(Some(SavedCall { same, kept }));
    }
    let Some(refused) = refused else {
        return Ok(None);
    };
    let (same, reason) = kept_refusal(work, &refused, (asked, None)).await?;
    let kept = KeptCall::Refused(reason);
    Ok(Some(SavedCall { same, kept }))
}

/// What the refusal kept as `refused` says: whether it is of the call `asked`, one of the `group` that
/// starts at a place, if it is of one, and why it was refused.
pub async fn kept_refusal(
    work: &mut Work,
    refused: &str,
    (asked, group): (&AskedTool<'_>, Option<u32>),
) -> Result<(bool, ToolRefusal), StoreError> {
    let refused: Refused =
        serde_json::from_str(refused).map_err(|error| unknown(&error.to_string()))?;
    let reason = ToolRefusal::parse(&refused.reason).ok_or_else(|| unknown(&refused.reason))?;
    let same = refused.group == group && sha256(work, &asked.text()).await? == refused.sha256;
    Ok((same, reason))
}
