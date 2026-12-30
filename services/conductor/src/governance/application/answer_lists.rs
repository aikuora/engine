//! Reading, answering and expiring a list of approvals, all of them in one transaction: it holds the runs
//! of their group and then the approvals, in order, so of two answers the second finds the list answered.

use crate::database::{StoreError, Work};
use crate::ids::{ApprovalId, PersonId, ProjectId};

use super::super::domain::{
    Approval, ApprovalState, Conflict, Given, NotApproved, Settled, judge_list, list_state,
};
use super::super::ports::{Answer, ApprovalRecorder, GovernanceStore, RunQueue, Trees};
use super::approvals::{AnswerError, Answering, Moving, ShowError, ShownApproval};

/// The approvals of a list, each with its id, in the order they are shown.
type Listed = Vec<(ApprovalId, Approval)>;

/// The list `list` and its tree, read as part of `work`, only to `person`, who answers every write in it;
/// one past its lifetime expires first.
pub(super) async fn show_list(
    (store, trees, queue, recorder): Answering<
        '_,
        impl GovernanceStore,
        impl Trees,
        impl RunQueue,
        impl ApprovalRecorder,
    >,
    work: &mut Work,
    project: &ProjectId,
    (list, person): (&ApprovalId, &PersonId),
) -> Result<ShownApproval, ShowError> {
    let moving = (store, queue, recorder);
    let listed = current(moving, work, project, (list, Some(person))).await?;
    let tree = trees.newest(work, list).await?;
    match tree {
        Some(tree) if !listed.is_empty() => Ok(ShownApproval {
            state: state_of(&listed),
            tree,
        }),
        _ => Err(ShowError::NotFound),
    }
}

/// Answers, as part of `work`, every write of the list `list` as `person`, with what `given` says: each
/// approval is marked, its step left to leave or its run ended, and its answer recorded. An answer that is
/// refused changes nothing, but a list past its lifetime expires.
pub(super) async fn answer_list(
    (store, trees, queue, recorder): Answering<
        '_,
        impl GovernanceStore,
        impl Trees,
        impl RunQueue,
        impl ApprovalRecorder,
    >,
    work: &mut Work,
    (project, person): (&ProjectId, &PersonId),
    (list, given): (&ApprovalId, Given<'_>),
) -> Result<Result<ShownApproval, Conflict>, AnswerError> {
    let moving = (store, queue, recorder);
    let listed = current(moving, work, project, (list, Some(person))).await?;
    if listed.is_empty() {
        return Err(AnswerError::NotFound);
    }
    let tree = trees.newest(work, list).await?;
    let approvals: Vec<Approval> = listed.iter().map(|(_, each)| each.clone()).collect();
    let settled = match judge_list(&approvals, tree.as_ref(), given) {
        Ok(settled) => settled,
        Err(conflict) => return Ok(Err(conflict)),
    };
    let answered = Some((person, given.version));
    settle(moving, work, project, (&listed, &settled, answered)).await?;
    let state = if settled.iter().any(|each| each.ends.is_none()) {
        ApprovalState::Approved
    } else {
        ApprovalState::Rejected
    };
    Ok(tree
        .map(|tree| ShownApproval { state, tree })
        .ok_or(Conflict::Version))
}

/// Expires, as part of `work`, the list `list` when it is pending past its lifetime: whether it did.
pub(super) async fn expire_list(
    ports: Moving<'_, impl GovernanceStore, impl RunQueue, impl ApprovalRecorder>,
    work: &mut Work,
    project: &ProjectId,
    list: &ApprovalId,
) -> Result<bool, StoreError> {
    let listed = current(ports, work, project, (list, None)).await?;
    Ok(!listed.is_empty() && state_of(&listed) == ApprovalState::Expired)
}

/// Holds, as part of `work`, the runs of the list `list` and then its approvals, in order. None when there
/// is no such list, or `person`, when named, is not who answers every one.
async fn held(
    (store, queue): (&impl GovernanceStore, &impl RunQueue),
    work: &mut Work,
    (list, person): (&ApprovalId, Option<&PersonId>),
) -> Result<Listed, StoreError> {
    let found = store.listed(work, list, false).await?;
    let Some((_, first)) = found.first() else {
        return Ok(Vec::new());
    };
    let asker = queue.asker(work, &first.run).await?;
    let listed = store.listed(work, list, true).await?;
    let theirs = asker.as_ref() == person && all_of(&listed, person);
    Ok(if person.is_none() || theirs {
        listed
    } else {
        Vec::new()
    })
}

/// The approvals of the list `list`, held as `held` says and expired when they are pending past their
/// lifetime, as they stand now.
async fn current(
    ports: Moving<'_, impl GovernanceStore, impl RunQueue, impl ApprovalRecorder>,
    work: &mut Work,
    project: &ProjectId,
    asked: (&ApprovalId, Option<&PersonId>),
) -> Result<Listed, StoreError> {
    let mut listed = held((ports.0, ports.1), work, asked).await?;
    if listed.iter().any(|(_, each)| each.expires()) {
        expire(ports, work, project, &listed).await?;
        for (_, each) in &mut listed {
            each.state = ApprovalState::Expired;
        }
    }
    Ok(listed)
}

/// Expires, as part of `work`, every one of the held approvals `listed`.
async fn expire(
    ports: Moving<'_, impl GovernanceStore, impl RunQueue, impl ApprovalRecorder>,
    work: &mut Work,
    project: &ProjectId,
    listed: &Listed,
) -> Result<(), StoreError> {
    let expired = Settled {
        state: ApprovalState::Expired,
        node: String::new(),
        ends: Some(NotApproved::Expired),
    };
    let settled = vec![expired; listed.len()];
    settle(ports, work, project, (listed, &settled, None)).await
}

/// Whether `person` is who answers every one of `listed`.
fn all_of(listed: &Listed, person: Option<&PersonId>) -> bool {
    listed
        .iter()
        .all(|(_, each)| each.person.as_ref() == person)
}

fn state_of(listed: &Listed) -> ApprovalState {
    let approvals: Vec<Approval> = listed.iter().map(|(_, each)| each.clone()).collect();
    list_state(&approvals)
}

/// Leaves, as part of `work`, each of `listed` as `settled` says: every approval is marked, then every run
/// moved, and then each answer recorded, as one approval answered alone is, with the person who answered
/// and the version they saw, when one did.
async fn settle(
    (store, queue, recorder): Moving<
        '_,
        impl GovernanceStore,
        impl RunQueue,
        impl ApprovalRecorder,
    >,
    work: &mut Work,
    project: &ProjectId,
    (listed, settled, answered): (&Listed, &[Settled], Option<(&PersonId, u32)>),
) -> Result<(), StoreError> {
    let mut moved = Vec::with_capacity(listed.len());
    let mut answers = Vec::with_capacity(listed.len());
    for ((id, approval), each) in listed.iter().zip(settled) {
        let by = answered.map(|(person, version)| (person, version, each.node.as_str()));
        if !store.mark(work, id, (each.state, by)).await? {
            // One of them failed with its run: it stays as it is, and so does its run.
            continue;
        }
        moved.push((&approval.run, approval.step.as_ref(), each.ends));
        answers.push(Answer {
            run: &approval.run,
            step: approval.step.as_ref(),
            state: each.state,
            asked: approval.person.as_ref(),
            answered: by,
        });
    }
    queue.answer_list(work, project, &moved).await?;
    for answer in answers {
        recorder.record_answer(work, project, answer).await?;
    }
    Ok(())
}
