//! The runs a script started in one call, in conductor's PostgreSQL.

use sqlx::Row;
use sqlx::postgres::PgRow;

use crate::database::{StoreError, Work};
use crate::ids::{ProjectId, RunId};

use super::super::domain::{
    AskedTogether, AskedTool, HeldScript, HeldTogether, KeptInput, RunState, SavedInput,
};
use super::super::ports::{RunGroups, RunStore as _};
use super::postgres::PgRuns;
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
        refused: row.try_get("refused")?,
        unknown: row.try_get("unknown")?,
    };
    let same = row.try_get("same")?;
    Ok(SavedInput { same, kept })
}
