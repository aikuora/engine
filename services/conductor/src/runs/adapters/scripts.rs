//! Scripts in conductor's PostgreSQL: each beside its run, the calls it saved, and the component a
//! project keeps for its unfinished ones, each read and written as part of the work it belongs to,
//! which row-level security confines to its project.

use std::collections::HashMap;

use sqlx::{PgConnection, Row};

use crate::database::{Hold, StoreError, Work, unknown};
use crate::ids::{AgentSessionId, ProjectId, RunId};

use super::super::domain::{
    AskedTool, HandedScript, HeldScript, NewScript, RunState, ScriptAttempt, ScriptCall,
    ToolRefusal,
};
use super::super::ports::{RunStore as _, ScriptStore};
use super::postgres::{PgRuns, run_id};
use super::script_rows::{Begun, SESSION_CALLS, Saved, count, place, saved, state, tools};

/// The SHA-256 of the script `run` is, or was started by, in the caller's transaction; `None` for a
/// run of neither.
pub async fn script_sha256_of(
    connection: &mut PgConnection,
    run: &RunId,
) -> Result<Option<String>, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT script.sha256 FROM run
         JOIN script ON script.run_id = COALESCE(run.parent_run_id, run.id)
         WHERE run.id = $1::uuid",
    )
    .bind(run.as_str())
    .fetch_optional(connection)
    .await?)
}

impl ScriptStore for PgRuns {
    async fn create_script(
        &self,
        work: &mut Work,
        project: &ProjectId,
        (run, script): (&RunId, NewScript<'_>),
    ) -> Result<(), StoreError> {
        let tools =
            serde_json::to_string(script.tools).map_err(|error| unknown(&error.to_string()))?;
        sqlx::query(
            "INSERT INTO script (project_id, run_id, text, sha256, tools)
             VALUES ($1::uuid, $2::uuid, $3, encode(sha256(convert_to($3, 'UTF8')), 'hex'),
                     $4::jsonb)",
        )
        .bind(project.as_str())
        .bind(run.as_str())
        .bind(script.text)
        .bind(tools)
        .execute(work.connection())
        .await?;
        Ok(())
    }

    /// The seed is two random UUIDs: it only has to differ between scripts, since their random
    /// numbers guard nothing.
    async fn begin_script(
        &self,
        work: &mut Work,
        project: &ProjectId,
        (run, component): (&RunId, &str),
    ) -> Result<Option<HandedScript>, StoreError> {
        // The moment and the seed are those of the first hand-out, so the script runs again as it did.
        let begun: Option<Begun> = sqlx::query_as(
            "UPDATE script
             SET calls = 0,
                 unix_seconds = COALESCE(unix_seconds, extract(epoch FROM now())::bigint),
                 seed = COALESCE(seed, uuid_send(gen_random_uuid()) || uuid_send(gen_random_uuid())),
                 component_sha256 = COALESCE(component_sha256, $2)
             WHERE run_id = $1::uuid
             RETURNING text, tools::text, unix_seconds, seed, component_sha256",
        )
        .bind(run.as_str())
        .bind(component)
        .fetch_optional(work.connection())
        .await?;
        let Some((text, offered, seconds, seed, component_sha256)) = begun else {
            return Ok(None);
        };
        // Held until the hand-out commits, so a component read as kept is not removed meanwhile.
        work.hold_script_component(project, &component_sha256, Hold::Shared)
            .await?;
        Ok(Some(HandedScript {
            component_kept: self.component_kept(work, run).await?,
            text,
            tools: tools(&offered)?,
            unix_seconds: u64::try_from(seconds).map_err(|_| unknown(&seconds.to_string()))?,
            seed,
            component_sha256,
        }))
    }

    async fn hold_script(
        &self,
        work: &mut Work,
        run: &RunId,
        asked: &AskedTool<'_>,
    ) -> Result<Option<HeldScript>, StoreError> {
        let Some((RunState::Running, Some(person))) = self.hold(work, run).await? else {
            return Ok(None);
        };
        // Read once the row is held, so of two asking at one place the second finds the first's.
        let row: Option<Saved> = sqlx::query_as(
            "SELECT script.tools::text, script.calls, started.state, started.output,
                    COALESCE(started.tool = $3 AND started.input = $4::jsonb
                             AND started.parent_group IS NULL, false),
                    (script.refused -> $2::text)::text
             FROM script
             LEFT JOIN run started
               ON started.parent_run_id = script.run_id AND started.parent_call = $2
             WHERE script.run_id = $1::uuid",
        )
        .bind(run.as_str())
        .bind(place(asked.sequence))
        .bind(asked.tool.as_ref())
        .bind(asked.input.as_ref().map(ToString::to_string))
        .fetch_optional(work.connection())
        .await?;
        let Some((offered, calls, started, output, same, refused)) = row else {
            return Ok(None);
        };
        Ok(Some(HeldScript {
            person,
            tools: tools(&offered)?,
            calls: count(calls.into()),
            saved: saved(work, asked, (started, output, same, refused)).await?,
        }))
    }

    async fn note_call(
        &self,
        work: &mut Work,
        run: &RunId,
        sequence: u32,
    ) -> Result<(), StoreError> {
        sqlx::query("UPDATE script SET calls = GREATEST(calls, $2) WHERE run_id = $1::uuid")
            .bind(run.as_str())
            .bind(place(sequence))
            .execute(work.connection())
            .await?;
        Ok(())
    }

    async fn keep_refusal(
        &self,
        work: &mut Work,
        run: &RunId,
        (asked, refusal, group): (&AskedTool<'_>, ToolRefusal, Option<u32>),
    ) -> Result<(), StoreError> {
        let tool = (refusal != ToolRefusal::NotOffered).then_some(asked.tool.as_ref());
        sqlx::query(
            "UPDATE script SET refused = refused || jsonb_build_object($2::text,
                 jsonb_build_object('sha256', encode(sha256(convert_to($3, 'UTF8')), 'hex'),
                                    'reason', $4::text, 'tool', $5::text, 'at', now(),
                                    'group', $6::integer))
             WHERE run_id = $1::uuid",
        )
        .bind(run.as_str())
        .bind(asked.sequence.to_string())
        .bind(asked.text())
        .bind(refusal.as_str())
        .bind(tool)
        .bind(group.map(place))
        .execute(work.connection())
        .await?;
        Ok(())
    }

    async fn session_calls(
        &self,
        work: &mut Work,
        session: &AgentSessionId,
    ) -> Result<HashMap<String, Vec<ScriptCall>>, StoreError> {
        let rows = sqlx::query(SESSION_CALLS)
            .bind(session.as_str())
            .fetch_all(work.connection())
            .await?;
        let mut calls: HashMap<String, Vec<ScriptCall>> = HashMap::new();
        for row in &rows {
            let called = calls.entry(row.try_get("step")?).or_default();
            if let Some(tool) = row.try_get("tool")? {
                let started: Option<String> = row.try_get("state")?;
                called.push(ScriptCall {
                    tool,
                    state: started.as_deref().map(state).transpose()?,
                    start: row.try_get("start")?,
                    took_ms: row.try_get("took")?,
                });
            }
        }
        Ok(calls)
    }

    async fn hold_attempt(
        &self,
        work: &mut Work,
        run: &RunId,
    ) -> Result<Option<ScriptAttempt>, StoreError> {
        let row: Option<(i32, i64)> = sqlx::query_as(
            "SELECT script.calls,
                    (SELECT count(*) FROM run started WHERE started.parent_run_id = script.run_id)
                        + (SELECT count(*) FROM jsonb_object_keys(script.refused))
             FROM script JOIN run ON run.id = script.run_id
             WHERE script.run_id = $1::uuid AND run.state = 'running' FOR UPDATE OF run",
        )
        .bind(run.as_str())
        .fetch_optional(work.connection())
        .await?;
        Ok(row.map(|(calls, saved)| ScriptAttempt {
            calls: count(calls.into()),
            saved: count(saved),
        }))
    }

    async fn waited(
        &self,
        work: &mut Work,
        run: &RunId,
    ) -> Result<Option<Vec<RunState>>, StoreError> {
        let states: Option<Vec<String>> = sqlx::query_scalar(
            "SELECT ARRAY(SELECT waited.state FROM run waited
                          WHERE waited.parent_run_id = script.run_id AND NOT waited.taken_out
                            AND waited.parent_call BETWEEN COALESCE(
                                    (SELECT parent_group FROM run last
                                     WHERE last.parent_run_id = script.run_id
                                       AND last.parent_call = script.calls),
                                    (script.refused -> script.calls::text ->> 'group')::integer,
                                    script.calls)
                                AND script.calls
                          ORDER BY waited.parent_call)
             FROM script WHERE script.run_id = $1::uuid",
        )
        .bind(run.as_str())
        .fetch_optional(work.connection())
        .await?;
        let states = states.map(|states| states.iter().map(|each| state(each)).collect());
        states.transpose()
    }

    /// A run another work holds is being handed out or failed already, and is passed over rather
    /// than waited for: its work may be waiting for the script's row. One of a group whose write was approved and
    /// did not leave yet is spared, since the person said yes to it.
    async fn fail_unended(
        &self,
        work: &mut Work,
        run: &RunId,
        reason: &str,
    ) -> Result<Vec<RunId>, StoreError> {
        let failed: Vec<String> = sqlx::query_scalar(
            "UPDATE run SET state = 'failed', ended_at = now(), output = $2
             WHERE (project_id, id) IN (
                 SELECT project_id, id FROM run
                 WHERE parent_run_id = $1::uuid AND (state = 'waiting' OR state = 'queued'
                       AND NOT (parent_group IS NOT NULL AND EXISTS (
                           SELECT 1 FROM step WHERE step.run_id = run.id
                             AND step.decision = 'wait' AND step.state = 'allowed')))
                 FOR UPDATE SKIP LOCKED)
             RETURNING id::text",
        )
        .bind(run.as_str())
        .bind(reason)
        .fetch_all(work.connection())
        .await?;
        failed.iter().map(|run| run_id(run)).collect()
    }

    async fn component_kept(&self, work: &mut Work, run: &RunId) -> Result<bool, StoreError> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM script
                            JOIN script_component kept ON kept.sha256 = script.component_sha256
                            WHERE script.run_id = $1::uuid)",
        )
        .bind(run.as_str())
        .fetch_one(work.connection())
        .await?)
    }

    async fn keep_component(
        &self,
        work: &mut Work,
        run: &RunId,
        component: &[u8],
    ) -> Result<bool, StoreError> {
        let Some((RunState::Running, _)) = self.hold(work, run).await? else {
            return Ok(false);
        };
        // Once per project: every unfinished script that began with it reads the same row.
        sqlx::query(
            "INSERT INTO script_component (project_id, sha256, bytes)
             SELECT project_id, component_sha256, $2 FROM script
             WHERE run_id = $1::uuid AND component_sha256 = encode(sha256($2), 'hex')
             ON CONFLICT DO NOTHING",
        )
        .bind(run.as_str())
        .bind(component)
        .execute(work.connection())
        .await?;
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM script WHERE run_id = $1::uuid
                              AND component_sha256 = encode(sha256($2), 'hex'))",
        )
        .bind(run.as_str())
        .bind(component)
        .fetch_one(work.connection())
        .await?)
    }

    async fn component(&self, work: &mut Work, run: &RunId) -> Result<Option<Vec<u8>>, StoreError> {
        let row = sqlx::query(
            "SELECT kept.bytes FROM script
             JOIN run ON run.id = script.run_id
             JOIN script_component kept ON kept.sha256 = script.component_sha256
             WHERE script.run_id = $1::uuid AND run.state = 'running'",
        )
        .bind(run.as_str())
        .fetch_optional(work.connection())
        .await?;
        Ok(row.map(|row| row.try_get(0)).transpose()?)
    }

    async fn drop_component(
        &self,
        work: &mut Work,
        project: &ProjectId,
        run: &RunId,
    ) -> Result<(), StoreError> {
        let component: Option<Option<String>> =
            sqlx::query_scalar("SELECT component_sha256 FROM script WHERE run_id = $1::uuid")
                .bind(run.as_str())
                .fetch_optional(work.connection())
                .await?;
        let Some(component) = component.flatten() else {
            return Ok(());
        };
        // Held alone before it is read who names it, so a script handed out meanwhile is seen.
        work.hold_script_component(project, &component, Hold::Alone)
            .await?;
        sqlx::query(
            "DELETE FROM script_component WHERE sha256 = $1 AND NOT EXISTS (
                 SELECT 1 FROM script JOIN run ON run.id = script.run_id
                 WHERE script.component_sha256 = $1
                   AND run.state IN ('waiting', 'queued', 'running'))",
        )
        .bind(component)
        .execute(work.connection())
        .await?;
        Ok(())
    }
}
