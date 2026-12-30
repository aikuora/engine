//! Gathering the approvals of the writes a script asks for together, and showing them in lists once no
//! more can come: until then nobody is asked, so nobody approves a list that grows.

use crate::database::{StoreError, Work, unknown};
use crate::ids::{AgentSessionId, ApprovalId, ProjectId, RunId};
use crate::trees::{InterfaceTree, Shown, list_trees};

use super::super::domain::{ApprovalLifetime, Gathered, alike};
use super::super::ports::{GovernanceStore, Trees, Versions};
use super::approvals::Opening;
use super::describe_calls::declared;

/// A list that was made: its id, which its writes are read and answered by, its tree, and the run of
/// each write, in order.
#[derive(Debug, Clone, PartialEq)]
pub struct MadeList {
    pub id: ApprovalId,
    pub tree: InterfaceTree,
    pub runs: Vec<RunId>,
}

/// Opens, as part of `work`, the approval of the step `opening` names, to be shown in a list later: it is
/// shown to nobody yet, takes no answer and does not expire.
pub async fn gather_approval(
    store: &impl GovernanceStore,
    work: &mut Work,
    project: &ProjectId,
    opening: Opening<'_>,
) -> Result<ApprovalId, StoreError> {
    let asked = (opening.person, None, opening.effect);
    let of = (opening.run, opening.step);
    store.open_approval(work, project, of, asked).await
}

/// Shows, as part of `work`, the gathered `writes` of one tool in as many lists as they need, each waiting
/// `lifetime` from now, in `session` when a session shows them.
pub async fn make_lists(
    (store, versions, trees): (&impl GovernanceStore, &impl Versions, &impl Trees),
    work: &mut Work,
    (project, session): (&ProjectId, Option<&AgentSessionId>),
    (writes, lifetime): (Vec<Gathered>, ApprovalLifetime),
) -> Result<Vec<MadeList>, StoreError> {
    let Some(first) = writes.first() else {
        return Ok(Vec::new());
    };
    let declared = declared(versions, work, &first.tool).await?;
    let kinds = alike(writes);
    let shown = kinds
        .iter()
        .map(|kind| {
            kind.iter()
                .map(|write| declared.call(&write.endpoint, &write.facts))
                .collect()
        })
        .collect::<Result<Vec<Vec<Shown>>, _>>()?;
    let mut waiting = kinds.into_iter().flatten();
    let mut made = Vec::new();
    for root in list_trees(shown) {
        let listed: Vec<Gathered> = waiting.by_ref().take(root.writes().len()).collect();
        let approvals: Vec<&ApprovalId> = listed.iter().map(|write| &write.approval).collect();
        let id = store
            .list_approvals(work, &approvals, lifetime)
            .await?
            .ok_or_else(|| unknown("a list with a write that no longer waits"))?;
        let tree = trees
            .show_list(work, (project, &id, session), &root)
            .await?;
        made.push(MadeList {
            id,
            tree,
            runs: listed.into_iter().map(|write| write.run).collect(),
        });
    }
    Ok(made)
}
