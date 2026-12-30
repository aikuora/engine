//! Where the runs a script started in one call are kept as one group.

use std::future::Future;

use crate::database::{StoreError, Work};
use crate::ids::{ProjectId, RunId};

use super::super::domain::{AskedTogether, HeldTogether};
use super::ScriptStore;

pub trait RunGroups: ScriptStore {
    /// Holds until `work` ends the rows a move of `run` may move with it, in one order, before any
    /// other: those of its group, when it has one, and those it started, when it is a script. So of
    /// two runs of a group that end at once, the second sees how the first did.
    fn hold_family(
        &self,
        work: &mut Work,
        run: &RunId,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Holds `run`'s row until `work` ends, if it is a script that runs, and reads what it saved at
    /// the place of each input of `asked`.
    fn hold_together(
        &self,
        work: &mut Work,
        run: &RunId,
        asked: &AskedTogether<'_>,
    ) -> impl Future<Output = Result<Option<HeldTogether>, StoreError>> + Send;

    /// Notes that a call of the running `run` was refused, when it is one of a group.
    fn note_refused(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}
