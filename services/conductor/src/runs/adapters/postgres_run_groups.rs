//! The runs a script started in one call, in conductor's PostgreSQL.

use sqlx::Row;
use sqlx::postgres::PgRow;

use crate::database::{StoreError, Work};
use crate::governance::{Gathered, endpoint_of};
use crate::ids::{ApprovalId, ProjectId, RunId};

use super::super::domain::{
    AskedTogether, AskedTool, AtRest, HeldScript, HeldTogether, KeptInput, RunState, SavedInput,
};
use super::super::ports::{RunGroups, RunStore as _};
use super::postgres::{PgRuns, run_id, unknown};
use super::rows::{person, session, tool};
use super::script_rows::{count, kept_refusal, place, state, tools};

impl RunGroups for PgRuns {
    async fn hold_family(&self, work: &mut Work, run: &RunId) -> Result<(), StoreError> {
        sqlx::query(
            "SELECT id FROM run
             WHERE parent_run_id = $1::uuid
                OR (parent_run_id, parent_group) = (
                    SELECT parent_run_id, parent_group FROM run WHERE id = $1::uuid)
             ORDER BY id FOR UPDATE",
        )
        .bind(run.as_str())
        .execute(work.connection())
        .await?;
        Ok(())
    }

    async fn hold_together(
        &self,
        work: &mut Work,
        run: &RunId,
        asked: &AskedTogether<'_>,
    ) -> Result<Option<HeldTogether>, StoreError> {
        let Some((RunState::Running, Some(person))) = self.hold(work, run).await? else {
            return Ok(None);
        };
        // Read once the row is held, so of two asking at one place the second finds the first's.
        let script: Option<(String, i32)> =
            sqlx::query_as("SELECT tools::text, calls FROM script WHERE run_id = $1::uuid")
                .bind(run.as_str())
                .fetch_optional(work.connection())
                .await?;
        let Some((offered, calls)) = script else {
            return Ok(None);
        };
        let rows = saved_rows(work, run, asked).await?;
        let mut saved = Vec::with_capacity(rows.len());
        for (row, call) in rows.iter().zip(&asked.calls) {
            saved.push(saved_input(work, row, (call, asked.first)).await?);
        }
        let script = HeldScript {
            person,
            tools: tools(&offered)?,
            calls: count(calls.into()),
            saved: None,
        };
        Ok(Some(HeldTogether { script, saved }))
    }

    async fn note_refused(&self, project: &ProjectId, run: &RunId) -> Result<(), StoreError> {
        let mut work = self.begin(project).await?;
        sqlx::query(
            "UPDATE run SET refused = true
             WHERE id = $1::uuid AND state = 'running' AND parent_group IS NOT NULL
               AND NOT refused",
        )
        .bind(run.as_str())
        .execute(work.connection())
        .await?;
        work.commit().await
    }

    async fn script_of(&self, work: &mut Work, run: &RunId) -> Result<Option<RunId>, StoreError> {
        let script: Option<String> = sqlx::query_scalar(
            "SELECT parent_run_id::text FROM run WHERE id = $1::uuid AND parent_group IS NOT NULL",
        )
        .bind(run.as_str())
        .fetch_optional(work.connection())
        .await?;
        script.as_deref().map(run_id).transpose()
    }

    async fn at_rest(&self, work: &mut Work, script: &RunId) -> Result<AtRest, StoreError> {
        let (stands, started, step): (String, Option<String>, Option<String>) = sqlx::query_as(
            "SELECT state, session_id::text, session_step FROM run WHERE id = $1::uuid FOR UPDATE",
        )
        .bind(script.as_str())
        .fetch_one(work.connection())
        .await?;
        let going: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM run
                            WHERE parent_run_id = $1::uuid AND parent_group IS NOT NULL
                              AND state IN ('queued', 'running'))",
        )
        .bind(script.as_str())
        .fetch_one(work.connection())
        .await?;
        let unapproved: Option<String> = sqlx::query_scalar(
            "SELECT state FROM run
             WHERE parent_run_id = $1::uuid AND parent_group IS NOT NULL
               AND state IN ('rejected', 'expired') AND NOT taken_out
             ORDER BY parent_call LIMIT 1",
        )
        .bind(script.as_str())
        .fetch_optional(work.connection())
        .await?;
        Ok(AtRest {
            script: state(&stands)?,
            session: session(started, step)?,
            going,
            unapproved: unapproved.as_deref().map(state).transpose()?,
            writes: gathered(work, script).await?,
        })
    }

    async fn list_runs(
        &self,
        work: &mut Work,
        runs: &[RunId],
        list: &ApprovalId,
    ) -> Result<(), StoreError> {
        let runs: Vec<&str> = runs.iter().map(RunId::as_str).collect();
        sqlx::query("UPDATE run SET list_id = $2::uuid WHERE id = ANY($1::uuid[])")
            .bind(runs)
            .bind(list.as_str())
            .execute(work.connection())
            .await?;
        Ok(())
    }

    async fn take_out(&self, work: &mut Work, run: &RunId) -> Result<(), StoreError> {
        sqlx::query("UPDATE run SET taken_out = true WHERE id = $1::uuid")
            .bind(run.as_str())
            .execute(work.connection())
            .await?;
        Ok(())
    }

    async fn fail_waiting(
        &self,
        work: &mut Work,
        runs: &[&RunId],
        reason: &str,
    ) -> Result<(), StoreError> {
        let runs: Vec<&str> = runs.iter().map(|run| run.as_str()).collect();
        sqlx::query(
            "UPDATE run SET state = 'failed', ended_at = now(), output = $2
             WHERE id = ANY($1::uuid[]) AND state = 'waiting'",
        )
        .bind(runs)
        .bind(reason)
        .execute(work.connection())
        .await?;
        Ok(())
    }
}

/// The writes of the runs the script `script` started in groups that wait and are in no list yet, in the
/// order of its calls.
async fn gathered(work: &mut Work, script: &RunId) -> Result<Vec<Gathered>, StoreError> {
    let rows = sqlx::query(
        "SELECT run.id::text AS id, run.person_id::text AS person_id, run.tool, step.connector,
                step.endpoint, step.method, step.path, step.facts,
                step.approval_id::text AS approval_id
         FROM run JOIN step ON step.run_id = run.id AND step.state = 'waiting'
         WHERE run.parent_run_id = $1::uuid AND run.parent_group IS NOT NULL
           AND run.state = 'waiting' AND run.list_id IS NULL
         ORDER BY run.parent_call",
    )
    .bind(script.as_str())
    .fetch_all(work.connection())
    .await?;
    rows.iter()
        .map(|row| {
            let (run, approval): (String, String) =
                (row.try_get("id")?, row.try_get("approval_id")?);
            Ok(Gathered {
                run: run_id(&run)?,
                approval: ApprovalId::parse(&approval).map_err(|error| unknown(&error.0))?,
                person: person(row)?,
                tool: tool(row)?,
                endpoint: endpoint_of(row)?,
                facts: row.try_get("facts")?,
            })
        })
        .collect()
}

/// What the script `run` saved at the place of each input of `asked`, one row each, in order.
async fn saved_rows(
    work: &mut Work,
    run: &RunId,
    asked: &AskedTogether<'_>,
) -> Result<Vec<PgRow>, StoreError> {
    let inputs: Vec<Option<String>> = asked
        .calls
        .iter()
        .map(|call| call.input.as_ref().map(ToString::to_string))
        .collect();
    let tool = asked.calls.first().map(|call| call.tool.as_ref());
    Ok(sqlx::query(
        "SELECT started.state, COALESCE(started.output, '') AS output, started.refused,
                started.taken_out,
                COALESCE(started.tool = $3 AND started.input = asked.input::jsonb
                         AND started.parent_group = $2, false) AS same,
                EXISTS (SELECT 1 FROM step WHERE step.run_id = started.id
                          AND step.state IN ('sent', 'uncertain')) AS unknown,
                (script.refused -> ($2 + asked.nth - 1)::text)::text AS refusal
         FROM script
         CROSS JOIN unnest($4::text[]) WITH ORDINALITY AS asked(input, nth)
         LEFT JOIN run started ON started.parent_run_id = script.run_id
                              AND started.parent_call = $2 + asked.nth - 1
         WHERE script.run_id = $1::uuid ORDER BY asked.nth",
    )
    .bind(run.as_str())
    .bind(place(asked.first))
    .bind(tool)
    .bind(inputs)
    .fetch_all(work.connection())
    .await?)
}

/// What `row` says was saved for the input `call` of the group that starts at `first`.
async fn saved_input(
    work: &mut Work,
    row: &PgRow,
    (call, first): (&AskedTool<'_>, u32),
) -> Result<Option<SavedInput>, StoreError> {
    if let Some(started) = row.try_get::<Option<String>, _>("state")? {
        return started_input(row, &started).map(Some);
    }
    let Some(refusal): Option<String> = row.try_get("refusal")? else {
        return Ok(None);
    };
    let (same, refusal) = kept_refusal(work, &refusal, (call, Some(first))).await?;
    let kept = KeptInput::Refused(refusal);
    Ok(Some(SavedInput { same, kept }))
}

/// The run `row` says an input started, which is in the state `started`.
fn started_input(row: &PgRow, started: &str) -> Result<SavedInput, StoreError> {
    let kept = KeptInput::Started {
        state: state(started)?,
        output: row.try_get("output")?,
        taken_out: row.try_get("taken_out")?,
        refused: row.try_get("refused")?,
        unknown: row.try_get("unknown")?,
    };
    let same = row.try_get("same")?;
    Ok(SavedInput { same, kept })
}
