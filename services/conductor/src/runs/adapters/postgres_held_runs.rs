//! Which runs are still held, in conductor's PostgreSQL.

use crate::database::{StoreError, Work, projects_answered};
use crate::ids::{ProjectId, RunId};

use super::super::domain::{HELD_SECONDS, LOST_AT_MOST};
use super::super::ports::HeldRuns;
use super::postgres::{PgRuns, run_id};

impl HeldRuns for PgRuns {
    async fn hold_again(&self, work: &mut Work, runs: &[RunId]) -> Result<(), StoreError> {
        let runs: Vec<&str> = runs.iter().map(RunId::as_str).collect();
        sqlx::query(
            "UPDATE run SET held_until = now() + make_interval(secs => $2)
             WHERE (project_id, id) IN (
                 SELECT project_id, id FROM run
                 WHERE id = ANY($1::uuid[]) AND state = 'running' FOR UPDATE SKIP LOCKED)",
        )
        .bind(runs)
        .bind(f64::from(HELD_SECONDS))
        .execute(work.connection())
        .await?;
        Ok(())
    }

    async fn queue_lost(&self, work: &mut Work) -> Result<u64, StoreError> {
        let queued = sqlx::query(
            "UPDATE run SET state = 'queued', lost = lost + 1
             WHERE (project_id, id) IN (
                 SELECT project_id, id FROM run
                 WHERE state = 'running' AND held_until < now() AND lost < $1
                 FOR UPDATE SKIP LOCKED)",
        )
        .bind(LOST_AT_MOST)
        .execute(work.connection())
        .await?;
        Ok(queued.rows_affected())
    }

    async fn lost(&self, work: &mut Work) -> Result<Vec<RunId>, StoreError> {
        let lost: Vec<String> = sqlx::query_scalar(
            "SELECT id::text FROM run
             WHERE state = 'running' AND held_until < now() AND lost >= $1 ORDER BY id",
        )
        .bind(LOST_AT_MOST)
        .fetch_all(work.connection())
        .await?;
        lost.iter().map(|run| run_id(run)).collect()
    }

    async fn projects_with_lost_runs(&self) -> Result<Vec<ProjectId>, StoreError> {
        projects_answered(
            &self.pool,
            "SELECT id::text FROM projects_with_lost_runs() AS id ORDER BY 1",
        )
        .await
    }
}
