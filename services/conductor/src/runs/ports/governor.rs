//! What governance decides for a run: whether its tool may be called, and the approvals of its writes.

use std::future::Future;

use crate::database::{StoreError, Work};
use crate::governance::{DecideError, Decided, Gathered, MadeList, Opened, Opening, ToolName};
use crate::ids::{AgentSessionId, ApprovalId, PersonId, ProjectId, RunId, StepId};

/// Governance's decision on a tool call, and the approval of a step's exact effect, shown in its
/// interface tree.
pub trait Governor: Sync {
    /// The Grant of each endpoint the tool uses, every one of which applies, and the version they
    /// were decided by.
    fn decide(
        &self,
        project: &ProjectId,
        tool: &ToolName,
    ) -> impl Future<Output = Result<Decided, DecideError>> + Send;

    /// Opens, as part of `work`, the approval of the step `opening` names, and shows its tree.
    fn open_approval(
        &self,
        work: &mut Work,
        project: &ProjectId,
        opening: Opening<'_>,
    ) -> impl Future<Output = Result<Opened, StoreError>> + Send;

    /// Opens, as part of `work`, the approval of the step `opening` names, to be shown in a list once its
    /// group comes to rest.
    fn gather_approval(
        &self,
        work: &mut Work,
        project: &ProjectId,
        opening: Opening<'_>,
    ) -> impl Future<Output = Result<ApprovalId, StoreError>> + Send;

    /// Shows, as part of `work`, the gathered `writes` of a script in as many lists as they need, in its
    /// session when one shows them.
    fn make_lists(
        &self,
        work: &mut Work,
        shown_in: (&ProjectId, Option<&AgentSessionId>),
        writes: Vec<Gathered>,
    ) -> impl Future<Output = Result<Vec<MadeList>, StoreError>> + Send;

    /// Records, as part of `work`, that the approval of `run`'s step `step` opened and waits for
    /// `person`, who asked: the last thing its transaction writes.
    fn record_opened(
        &self,
        work: &mut Work,
        project: &ProjectId,
        opened: (&RunId, &StepId, Option<&PersonId>),
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Cancels, as part of `work`, the pending approvals of `runs`, which a revocation failed.
    fn cancel_approvals(
        &self,
        work: &mut Work,
        runs: &[RunId],
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}
