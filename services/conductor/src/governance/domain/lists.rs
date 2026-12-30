//! A list of approvals: which writes are shown together, where a list stands, and what an answer of it does
//! to each. Every write keeps its own approval; the list is only how a person sees and answers them.

use std::collections::HashSet;

use crate::ids::{ApprovalId, PersonId, RunId};
use crate::trees::{Action, InterfaceTree};

use super::approvals::{Conflict, NotApproved, action_of, answerable};
use super::{Approval, ApprovalState, Endpoint, ToolName};

/// A write that waits to be shown in a list: its run, its approval, the person who answers it, and the
/// call it makes with its facts in canonical form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gathered {
    pub run: RunId,
    pub approval: ApprovalId,
    pub person: Option<PersonId>,
    pub tool: ToolName,
    pub endpoint: Endpoint,
    pub facts: String,
}

/// `writes` as they are shown together: those of one endpoint that one person answers, in their order,
/// and the kinds in the order of their first write.
pub fn alike(writes: Vec<Gathered>) -> Vec<Vec<Gathered>> {
    let mut kinds: Vec<Vec<Gathered>> = Vec::new();
    for write in writes {
        let kind = kinds.iter_mut().find(|kind| {
            kind.iter().any(|first| {
                first.endpoint == write.endpoint
                    && first.tool == write.tool
                    && first.person == write.person
            })
        });
        match kind {
            Some(kind) => kind.push(write),
            None => kinds.push(vec![write]),
        }
    }
    kinds
}

/// An answer as a person gives it: the version of the tree they saw, the id of the action they chose,
/// and, for a list, the ids of the writes they took out of it.
#[derive(Debug, Clone, Copy)]
pub struct Given<'a> {
    pub version: u32,
    pub node: &'a str,
    pub taken_out: Option<&'a [String]>,
}

/// What an answer of a list does to one of its writes: the state its approval is left in, the node that
/// says so, and how its run ends, unless it goes on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settled {
    pub state: ApprovalState,
    pub node: String,
    pub ends: Option<NotApproved>,
}

/// Where the list of the approvals `listed` stands. They are answered together, so it is where they all
/// stand, and `Approved` once one of them is, whatever was taken out.
pub fn list_state(listed: &[Approval]) -> ApprovalState {
    [
        ApprovalState::Pending,
        ApprovalState::Approved,
        ApprovalState::Rejected,
        ApprovalState::Expired,
    ]
    .into_iter()
    .find(|state| listed.iter().any(|each| each.state == *state))
    .unwrap_or(ApprovalState::Cancelled)
}

/// What the answer `given` does to each approval of `listed`, in their order, when they are shown in
/// `tree`. Approving says which writes are taken out, even none, so what cannot show a list never
/// approves one; each of them is named once, by its id in that very tree. With every write taken out
/// nothing is left to approve, which is a no.
pub fn judge_list(
    listed: &[Approval],
    tree: Option<&InterfaceTree>,
    given: Given<'_>,
) -> Result<Vec<Settled>, Conflict> {
    answerable(list_state(listed), listed.iter().any(|each| each.past))?;
    let (tree, action) = action_of(tree, (given.version, given.node))?;
    let writes = tree.root.writes();
    if writes.len() != listed.len() {
        return Err(Conflict::Version);
    }
    let out = match (action, given.taken_out) {
        (_, Some(ids)) => taken_out(ids, &writes)?,
        (Action::Reject, None) => HashSet::new(),
        (Action::Approve, None) => return Err(Conflict::TakenOut),
    };
    let all_out = out.len() == writes.len();
    let settled = writes
        .iter()
        .map(|write| settled(action, given.node, (write, out.contains(write), all_out)));
    Ok(settled.collect())
}

/// What `action`, answered with `node`, does to `write`, which was taken `out`, and with it every one when
/// `all_out`.
fn settled(action: Action, node: &str, (write, out, all_out): (&str, bool, bool)) -> Settled {
    match action {
        Action::Reject => rejected(node, NotApproved::Rejected),
        Action::Approve if all_out => rejected(write, NotApproved::Rejected),
        Action::Approve if out => rejected(write, NotApproved::TakenOut),
        Action::Approve => Settled {
            state: ApprovalState::Approved,
            node: node.to_owned(),
            ends: None,
        },
    }
}

fn rejected(node: &str, ends: NotApproved) -> Settled {
    Settled {
        state: ApprovalState::Rejected,
        node: node.to_owned(),
        ends: Some(ends),
    }
}

/// `ids`, each the id of one of `writes` and named once.
fn taken_out<'a>(ids: &'a [String], writes: &[&str]) -> Result<HashSet<&'a str>, Conflict> {
    let out: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let known = out.iter().all(|id| writes.contains(id));
    (known && out.len() == ids.len())
        .then_some(out)
        .ok_or(Conflict::Node)
}

#[cfg(test)]
mod tests;
