//! Holds again the runs whose process says it still has them.

use crate::database::StoreError;
use crate::ids::{ProjectId, RunId};

use super::super::ports::HeldRuns;

/// Holds each of `runs` that still runs, from now.
pub async fn hold_runs(
    store: &impl HeldRuns,
    project: &ProjectId,
    runs: &[RunId],
) -> Result<(), StoreError> {
    let mut work = store.begin(project).await?;
    store.hold_again(&mut work, runs).await?;
    work.commit().await
}
