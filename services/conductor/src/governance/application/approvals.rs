//! The approval of a step's exact effect: opened with the tree it is shown in, read and answered
//! only by the person who asked, and expired past its lifetime. Every read, answer and expiry
//! holds the run's row and then the approval's, in that order, as a run's attempt holds the run's
//! row when it reports that it waits, so whichever of the two comes second moves the run, once.

use serde_json::Value;

use crate::database::{StoreError, Work};
use crate::identity::{ActingError, Caller};
use crate::ids::{AgentSessionId, ApprovalId, PersonId, ProjectId, RunId, StepId};
use crate::trees::{Action, InterfaceTree};

use super::super::domain::{
    Approval, ApprovalLifetime, ApprovalState, Conflict, Endpoint, Given, NotApproved, ToolName,
    judge_answer,
};
use super::super::ports::{Answer, ApprovalRecorder, GovernanceStore, RunQueue, Trees, Versions};
use super::answer_lists::{answer_list, expire_list, show_list};
use super::describe_calls::declared;

/// A step that waits for its approval: its run and id, the person the run acts for, who alone
/// answers it, the session that started the run, if one did, the call it makes, its facts in
/// canonical form, and the exact effect the approval covers.
pub struct Opening<'a> {
    pub run: &'a RunId,
    pub step: &'a StepId,
    pub person: Option<&'a PersonId>,
    pub session: Option<&'a AgentSessionId>,
    pub tool: &'a ToolName,
    pub endpoint: &'a Endpoint,
    pub facts: &'a str,
    pub effect: &'a Value,
}

/// An approval opened, and the tree it is shown in.
#[derive(Debug, Clone, PartialEq)]
pub struct Opened {
    pub approval: ApprovalId,
    pub tree: InterfaceTree,
}

/// An approval as the person who answers it reads it: where it stands, and its tree.
#[derive(Debug, Clone, PartialEq)]
pub struct ShownApproval {
    pub state: ApprovalState,
    pub tree: InterfaceTree,
}

#[derive(Debug, thiserror::Error)]
pub enum ShowError {
    #[error("no such approval")]
    NotFound,
    #[error(transparent)]
    Acting(#[from] ActingError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Debug, thiserror::Error)]
pub enum AnswerError {
    #[error("no such approval")]
    NotFound,
    #[error("the approval takes no such answer: {}", .0.as_str())]
    Conflict(Conflict),
    #[error(transparent)]
    Acting(#[from] ActingError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// What reads, answers and expires approvals: where they are kept, their trees, the runs they move
/// and the record.
pub(super) type Answering<'a, S, T, Q, R> = (&'a S, &'a T, &'a Q, &'a R);

/// Opens, as part of `work`, the approval of the step `opening` names, waiting `lifetime` for the
/// person who asked, and shows its first tree: the call as the newest version declares it, at its
/// connector's host, each fact as it will leave, and the description its builder wrote for the
/// tool.
pub async fn open_approval(
    (store, versions, trees): (&impl GovernanceStore, &impl Versions, &impl Trees),
    work: &mut Work,
    project: &ProjectId,
    (opening, lifetime): (Opening<'_>, ApprovalLifetime),
) -> Result<Opened, StoreError> {
    let asked = (opening.person, Some(lifetime), opening.effect);
    let of = (opening.run, opening.step);
    let approval = store.open_approval(work, project, of, asked).await?;
    let declared = declared(versions, work, opening.tool).await?;
    let shown = declared.call(opening.endpoint, opening.facts)?;
    let shown_in = (project, &approval, opening.session);
    let tree = trees.show(work, shown_in, shown).await?;
    Ok(Opened { approval, tree })
}

/// Holds, as part of `work`, the run of `approval` and then the approval, when `person` is the one
/// who answers it, by its own id: the approval as held. To anyone else there is no such approval, nor is
/// there one that is answered in a list, or will be.
async fn held(
    (store, queue): (&impl GovernanceStore, &impl RunQueue),
    work: &mut Work,
    (approval, person): (&ApprovalId, &PersonId),
) -> Result<Option<Approval>, StoreError> {
    let found = store.approval(work, approval, false).await?;
    let Some(found) = found.filter(|found| found.alone) else {
        return Ok(None);
    };
    if queue.asker(work, &found.run).await?.as_ref() != Some(person) {
        return Ok(None);
    }
    store.approval(work, approval, true).await
}

/// What moves an approval and records it: where approvals are kept, the runs they move and the
/// record.
pub(super) type Moving<'a, S, Q, R> = (&'a S, &'a Q, &'a R);

/// Expires the held `approval`, as part of `work`, when it is pending past its lifetime: its run
/// ends as expired, and its expiry is recorded; whether it expired.
async fn expire(
    (store, queue, recorder): Moving<
        '_,
        impl GovernanceStore,
        impl RunQueue,
        impl ApprovalRecorder,
    >,
    work: &mut Work,
    project: &ProjectId,
    (id, approval): (&ApprovalId, &Approval),
) -> Result<bool, StoreError> {
    if !approval.expires() || !store.mark(work, id, (ApprovalState::Expired, None)).await? {
        return Ok(false);
    }
    let unapproved = (&approval.run, approval.step.as_ref());
    queue
        .end(work, project, unapproved, NotApproved::Expired)
        .await?;
    let expired = Answer {
        run: &approval.run,
        step: approval.step.as_ref(),
        state: ApprovalState::Expired,
        asked: approval.person.as_ref(),
        answered: None,
    };
    recorder.record_answer(work, project, expired).await?;
    Ok(true)
}

/// Holds, as part of `work`, `approval` and its run when `person` answers it, and expires it when it
/// is pending past its lifetime: the approval as it stands now. To anyone else there is none.
async fn current(
    ports: Moving<'_, impl GovernanceStore, impl RunQueue, impl ApprovalRecorder>,
    work: &mut Work,
    project: &ProjectId,
    (approval, person): (&ApprovalId, &PersonId),
) -> Result<Option<Approval>, StoreError> {
    let (store, queue, _) = ports;
    let Some(mut held) = held((store, queue), work, (approval, person)).await? else {
        return Ok(None);
    };
    if expire(ports, work, project, (approval, &held)).await? {
        held.state = ApprovalState::Expired;
    }
    Ok(Some(held))
}

/// The approval `approval`, or the list of that id, and the tree it is shown in, only to `caller`'s person, who answers it,
/// in a work that first checks their platform token still counts; one past its lifetime expires
/// first, ending its run. An approval opened before trees were shown has none, and is shown to no
/// one.
pub async fn show_approval(
    ports: Answering<'_, impl GovernanceStore, impl Trees, impl RunQueue, impl ApprovalRecorder>,
    caller: &impl Caller,
    approval: &ApprovalId,
) -> Result<ShownApproval, ShowError> {
    let (store, trees, queue, recorder) = ports;
    let (project, person) = (caller.project(), caller.person());
    let mut work = store.begin(project).await?;
    caller.check(&mut work).await?;
    let moving = (store, queue, recorder);
    let Some(held) = current(moving, &mut work, project, (approval, person)).await? else {
        let listed = (approval, person);
        let shown = show_list(ports, &mut work, project, listed).await?;
        work.commit().await?;
        return Ok(shown);
    };
    let tree = trees
        .newest(&mut work, approval)
        .await?
        .ok_or(ShowError::NotFound)?;
    work.commit().await?;
    Ok(ShownApproval {
        state: held.state,
        tree,
    })
}

/// Answers `approval` as `caller`'s person with the node `node` of the version `version` of its
/// tree, in one transaction: it checks first that their platform token still counts, holding their
/// person and its app, then holds the approval, checks the person, the state, the expiry and the
/// version, takes the node's action from the tree conductor keeps, marks the approval, lets the
/// step leave, queueing the run if its attempt reported that it waits, or ends the run as
/// rejected, and records the answer with the person and the node. An approval past its lifetime
/// expires instead, and the answer is refused. To anyone but the person who asked there is no such
/// approval. The id of a list answers every approval in it, as `answer_list` does.
pub async fn answer(
    ports: Answering<'_, impl GovernanceStore, impl Trees, impl RunQueue, impl ApprovalRecorder>,
    caller: &impl Caller,
    approval: &ApprovalId,
    given: Given<'_>,
) -> Result<ShownApproval, AnswerError> {
    let store = ports.0;
    let mut work = store.begin(caller.project()).await?;
    caller.check(&mut work).await?;
    let asked = (caller.project(), caller.person());
    let listed = store.listed(&mut work, approval, false).await?;
    let answered = if listed.is_empty() {
        answer_alone(ports, &mut work, asked, (approval, given)).await?
    } else {
        answer_list(ports, &mut work, asked, (approval, given)).await?
    };
    // An approval that expired as it was answered stays expired, though its answer is refused.
    work.commit().await?;
    answered.map_err(AnswerError::Conflict)
}

/// Answers, as part of `work`, the approval `approval` alone, as `answer` says, or why it is refused.
async fn answer_alone(
    ports: Answering<'_, impl GovernanceStore, impl Trees, impl RunQueue, impl ApprovalRecorder>,
    work: &mut Work,
    (project, person): (&ProjectId, &PersonId),
    (approval, given): (&ApprovalId, Given<'_>),
) -> Result<Result<ShownApproval, Conflict>, AnswerError> {
    let (store, _, queue, recorder) = ports;
    let judged = judged(ports, work, (project, person), (approval, given)).await?;
    let (held, action, tree) = match judged {
        Ok(judged) => judged,
        Err(conflict) => return Ok(Err(conflict)),
    };
    let moving = (store, queue, recorder);
    let answered = (action, (person, given.version, given.node));
    let state = settle(moving, work, project, (approval, &held), answered).await?;
    Ok(Ok(ShownApproval { state, tree }))
}

/// The held `approval`, the action `node` of its tree's version `version` takes and that tree,
/// read as part of `work`, or why the answer is refused; an approval past its lifetime expires.
async fn judged(
    ports: Answering<'_, impl GovernanceStore, impl Trees, impl RunQueue, impl ApprovalRecorder>,
    work: &mut Work,
    (project, person): (&ProjectId, &PersonId),
    (approval, given): (&ApprovalId, Given<'_>),
) -> Result<Result<(Approval, Action, InterfaceTree), Conflict>, AnswerError> {
    let (store, trees, queue, recorder) = ports;
    let moving = (store, queue, recorder);
    let Some(held) = current(moving, work, project, (approval, person)).await? else {
        return Err(AnswerError::NotFound);
    };
    if given.taken_out.is_some() {
        return Ok(Err(Conflict::TakenOut));
    }
    let tree = trees.newest(work, approval).await?;
    let judged = judge_answer(&held, tree.as_ref(), (given.version, given.node));
    Ok(judged.and_then(|action| {
        tree.map(|tree| (held, action, tree))
            .ok_or(Conflict::Version)
    }))
}

/// Marks, as part of `work`, the held `approval` with `person`'s answer, lets the step leave or
/// ends its run as rejected, and then records the answer with the person and the node, as an
/// expiry does, every row it moves held before the record's head: the state the approval was left
/// in. An approval another answer marked first refuses this one.
async fn settle(
    (store, queue, recorder): Moving<
        '_,
        impl GovernanceStore,
        impl RunQueue,
        impl ApprovalRecorder,
    >,
    work: &mut Work,
    project: &ProjectId,
    (approval, held): (&ApprovalId, &Approval),
    (action, answered): (Action, (&PersonId, u32, &str)),
) -> Result<ApprovalState, AnswerError> {
    let state = ApprovalState::answered(action);
    if !store.mark(work, approval, (state, Some(answered))).await? {
        return Err(AnswerError::Conflict(Conflict::Answered));
    }
    let unapproved = (&held.run, held.step.as_ref());
    match action {
        Action::Approve => queue.allow(work, unapproved).await?,
        Action::Reject => {
            queue
                .end(work, project, unapproved, NotApproved::Rejected)
                .await?;
        }
    }
    let entry = Answer {
        run: &held.run,
        step: held.step.as_ref(),
        state,
        asked: Some(answered.0),
        answered: Some(answered),
    };
    recorder.record_answer(work, project, entry).await?;
    Ok(state)
}

/// Records that `caller`'s read or answer of an approval was refused for `reason`, within the
/// record's cap of refusals per person, once their platform token still counts.
pub async fn refuse(
    recorder: &impl ApprovalRecorder,
    caller: &impl Caller,
    reason: &str,
) -> Result<(), ActingError> {
    recorder.record_refused_answer(caller, reason).await
}

/// Expires each approval of `project` pending past its lifetime, and each list, each in a transaction of its own,
/// as an answer does: its run ends as expired, and its expiry is recorded. How many expired.
pub async fn expire_due(
    ports: Moving<'_, impl GovernanceStore, impl RunQueue, impl ApprovalRecorder>,
    project: &ProjectId,
) -> Result<usize, StoreError> {
    let (store, _, _) = ports;
    let mut work = store.begin(project).await?;
    let due = store.due(&mut work).await?;
    work.commit().await?;
    let mut expired = 0;
    for approval in due {
        if expire_one(ports, project, &approval).await? {
            expired += 1;
        }
    }
    Ok(expired)
}

/// Expires `approval` of `project`, or the list of that id, when it is pending past its lifetime, in a
/// transaction that holds its run's row and then its own: whether it expired.
async fn expire_one(
    ports: Moving<'_, impl GovernanceStore, impl RunQueue, impl ApprovalRecorder>,
    project: &ProjectId,
    approval: &ApprovalId,
) -> Result<bool, StoreError> {
    let store = ports.0;
    let mut work = store.begin(project).await?;
    let expired = match store.approval(&mut work, approval, false).await? {
        Some(found) => expire_alone(ports, &mut work, project, (approval, &found)).await?,
        None => expire_list(ports, &mut work, project, approval).await?,
    };
    work.commit().await?;
    Ok(expired)
}

/// Expires, as part of `work`, `approval`, `found` for the run it names, once both are held.
async fn expire_alone(
    ports: Moving<'_, impl GovernanceStore, impl RunQueue, impl ApprovalRecorder>,
    work: &mut Work,
    project: &ProjectId,
    (approval, found): (&ApprovalId, &Approval),
) -> Result<bool, StoreError> {
    let (store, queue, _) = ports;
    queue.asker(work, &found.run).await?;
    let Some(held) = store.approval(work, approval, true).await? else {
        return Ok(false);
    };
    expire(ports, work, project, (approval, &held)).await
}

/// The projects with an approval pending, whose approvals the sweep looks at.
pub async fn projects_with_approvals(
    store: &impl GovernanceStore,
) -> Result<Vec<ProjectId>, StoreError> {
    store.projects_with_approvals().await
}

/// Cancels, as part of `work`, the pending approvals of `runs`, which a revocation failed.
pub async fn cancel_approvals(
    store: &impl GovernanceStore,
    work: &mut Work,
    runs: &[RunId],
) -> Result<(), StoreError> {
    store.cancel(work, runs).await
}

/// The approval `approval`, read as part of `work`: who asked, where it stands, and who answered
/// it with which node of which version of its tree.
pub async fn approval_answer(
    store: &impl GovernanceStore,
    work: &mut Work,
    approval: &ApprovalId,
) -> Result<Option<Approval>, StoreError> {
    store.approval(work, approval, false).await
}
