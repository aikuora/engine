//! Where scripts are kept, beside the runs they are: their text, the calls each saved, and the
//! component a script that waits goes on with.

use std::collections::HashMap;
use std::future::Future;

use crate::database::{StoreError, Work};
use crate::ids::{AgentSessionId, ProjectId, RunId};

use super::super::domain::{AskedTool, HandedScript, HeldScript, NewScript, RunState};
use super::super::domain::{ScriptAttempt, ScriptCall, ToolRefusal};
use super::RunStore;

/// Scripts, each beside its run, and every one read and written as part of a work.
pub trait ScriptStore: RunStore {
    /// Stores the script of `run`.
    fn create_script(
        &self,
        work: &mut Work,
        project: &ProjectId,
        script: (&RunId, NewScript<'_>),
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Begins an attempt of `run`'s script, if it is one, fixing the first time what makes it repeat
    /// itself, `component` among it.
    fn begin_script(
        &self,
        work: &mut Work,
        project: &ProjectId,
        begun: (&RunId, &str),
    ) -> impl Future<Output = Result<Option<HandedScript>, StoreError>> + Send;

    /// Each tool the scripts of `session` called, in their order, by the session step of its script;
    /// a script that called none is there with none.
    fn session_calls(
        &self,
        work: &mut Work,
        session: &AgentSessionId,
    ) -> impl Future<Output = Result<HashMap<String, Vec<ScriptCall>>, StoreError>> + Send;

    /// Holds `run`'s row until `work` ends, if it is a script that runs, and reads what it saved at
    /// the place of `asked`.
    fn hold_script(
        &self,
        work: &mut Work,
        run: &RunId,
        asked: &AskedTool<'_>,
    ) -> impl Future<Output = Result<Option<HeldScript>, StoreError>> + Send;

    /// Notes that this attempt of the script `run` asked for its call of `sequence`.
    fn note_call(
        &self,
        work: &mut Work,
        run: &RunId,
        sequence: u32,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Keeps that the script `run` was refused its call `asked`, one of the group that starts at a
    /// place, if it is of one.
    fn keep_refusal(
        &self,
        work: &mut Work,
        run: &RunId,
        refused: (&AskedTool<'_>, ToolRefusal, Option<u32>),
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Holds `run`'s row until `work` ends, if it is a script that runs: its attempt so far.
    fn hold_attempt(
        &self,
        work: &mut Work,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<ScriptAttempt>, StoreError>> + Send;

    /// Where each run the last call of the script `run` started stands, but one the person took out of its
    /// list, which ended and stops nothing, read as part of `work`, which
    /// holds them; `None` when `run` is no script.
    fn waited(
        &self,
        work: &mut Work,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<Vec<RunState>>, StoreError>> + Send;

    /// Fails each run the script `run` started that is still queued or waits, with `reason` as its
    /// output, but one whose approved write is still to leave.
    fn fail_unended(
        &self,
        work: &mut Work,
        run: &RunId,
        reason: &str,
    ) -> impl Future<Output = Result<Vec<RunId>, StoreError>> + Send;

    /// Whether the component of the script `run` is kept.
    fn component_kept(
        &self,
        work: &mut Work,
        run: &RunId,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    /// Keeps `component` for the script `run`, unless it is kept already; false when the script does
    /// not run or `component` is not the one it began with.
    fn keep_component(
        &self,
        work: &mut Work,
        run: &RunId,
        component: &[u8],
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    /// The component kept for the script `run`, if it runs and one is.
    fn component(
        &self,
        work: &mut Work,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, StoreError>> + Send;

    /// Removes the component of the script `run`, which ended, unless an unfinished script of
    /// `project` names it.
    fn drop_component(
        &self,
        work: &mut Work,
        project: &ProjectId,
        run: &RunId,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}
