//! Where the runs a script started in one call are kept as one group.

use std::future::Future;

use crate::database::{StoreError, Work};
use crate::ids::{ApprovalId, ProjectId, RunId};

use super::super::domain::{AskedTogether, AtRest, HeldTogether};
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

    /// The script that started `run` in a group, if one did, read as part of `work`.
    fn script_of(
        &self,
        work: &mut Work,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<RunId>, StoreError>> + Send;

    /// How the groups of the script `script` stand, holding its row until `work` ends, after those of the
    /// runs it moves.
    fn at_rest(
        &self,
        work: &mut Work,
        script: &RunId,
    ) -> impl Future<Output = Result<AtRest, StoreError>> + Send;

    /// Notes, as part of `work`, that the writes of `runs` are in the list `list`.
    fn list_runs(
        &self,
        work: &mut Work,
        runs: &[RunId],
        list: &ApprovalId,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Notes, as part of `work`, that the person took the write of `run` out of its list.
    fn take_out(
        &self,
        work: &mut Work,
        run: &RunId,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Fails, as part of `work`, each of `runs` that waits, with `reason` as its output.
    fn fail_waiting(
        &self,
        work: &mut Work,
        runs: &[&RunId],
        reason: &str,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}
