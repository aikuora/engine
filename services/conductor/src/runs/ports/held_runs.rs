//! Which runs handed out are still held, so those lost with their process are known.

use std::future::Future;

use crate::database::{StoreError, Work};
use crate::ids::{ProjectId, RunId};

use super::RunStore;

pub trait HeldRuns: RunStore {
    /// Holds each of `runs` that still runs from now, as part of `work`, passing over one whose row
    /// another work holds.
    fn hold_again(
        &self,
        work: &mut Work,
        runs: &[RunId],
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Queues again, as part of `work`, each run nobody holds that was lost no more than
    /// `LOST_AT_MOST` times in a row: how many.
    fn queue_lost(&self, work: &mut Work) -> impl Future<Output = Result<u64, StoreError>> + Send;

    /// The runs nobody holds, read as part of `work`.
    fn lost(&self, work: &mut Work) -> impl Future<Output = Result<Vec<RunId>, StoreError>> + Send;

    /// The projects with a run nobody holds.
    fn projects_with_lost_runs(
        &self,
    ) -> impl Future<Output = Result<Vec<ProjectId>, StoreError>> + Send;
}
