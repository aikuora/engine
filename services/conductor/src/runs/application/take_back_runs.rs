//! Takes back the runs nobody holds any more, so a `sandbox` that stops loses none. A run taken back
//! starts again from its first line, with its saved steps: a call that was let out and never sent
//! leaves then, and one that was sent never leaves again.

use crate::database::StoreError;
use crate::ids::ProjectId;

use super::super::domain::{LOST, Outcome};
use super::super::ports::{Finish, Governor, HeldRuns, RunRecorder, ScriptStore, Sessions};
use super::attempts::{FinishError, finish_run};

/// Queues again each run of `project` nobody holds, and fails one lost too often, telling what
/// started it: how many were taken back.
pub async fn take_back_runs<S: ScriptStore + HeldRuns>(
    (store, sessions, governor): (&S, &dyn Sessions, &impl Governor),
    recorder: &impl RunRecorder,
    project: &ProjectId,
) -> Result<u64, StoreError> {
    let mut work = store.begin(project).await?;
    let queued = store.queue_lost(&mut work).await?;
    let given_up = store.lost(&mut work).await?;
    work.commit().await?;
    let mut failed = 0;
    for run in given_up {
        let finish = Finish {
            outcome: Outcome::Failed,
            output: LOST,
            startup_micros: 0,
            run_micros: 0,
            refused: &[],
        };
        let ports = (store, sessions, governor);
        match finish_run(ports, recorder, project, &run, finish).await {
            Ok(()) => failed += 1,
            Err(FinishError::Store(error)) => return Err(error),
            // Its report came first.
            Err(_) => {}
        }
    }
    Ok(queued + failed)
}
