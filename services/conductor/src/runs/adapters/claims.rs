//! Which queued run is handed out next, in conductor's PostgreSQL.

use crate::database::{StoreError, Work};
use crate::ids::{PersonId, ProjectId};

use super::super::domain::{HELD_SECONDS, Work as RunWork};
use super::rows::{handed_out, person};

/// Hands out, as part of `work`, the oldest queued run of `project`, a script only when `scripts`, and
/// holds it. The runs of a list start one after another, so one waits while another before it in its list
/// is queued or runs.
pub(super) async fn next(
    work: &mut Work,
    project: &ProjectId,
    scripts: bool,
) -> Result<Option<(RunWork, Option<PersonId>)>, StoreError> {
    let row = sqlx::query(
        "UPDATE run SET state = 'running', held_until = now() + make_interval(secs => $3)
         WHERE (project_id, id) = (
             SELECT project_id, id FROM run
             WHERE project_id = $1::uuid AND state = 'queued'
               AND ($2 OR NOT EXISTS (SELECT 1 FROM script WHERE script.run_id = run.id))
               AND NOT EXISTS (
                   SELECT 1 FROM run before
                   WHERE before.list_id = run.list_id AND before.parent_call < run.parent_call
                     AND before.state IN ('queued', 'running'))
             ORDER BY created_at, parent_call LIMIT 1 FOR UPDATE SKIP LOCKED)
         RETURNING id::text AS id, tool, input::text AS input, version_id::text AS version_id,
                   person_id::text AS person_id",
    )
    .bind(project.as_str())
    .bind(scripts)
    .bind(f64::from(HELD_SECONDS))
    .fetch_optional(work.connection())
    .await?;
    row.map(|row| Ok((handed_out(&row)?, person(&row)?)))
        .transpose()
}
