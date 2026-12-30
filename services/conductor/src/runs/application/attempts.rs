//! How a run's attempt ends, recorded with its compute, and the answer that lets its waiting step
//! leave or ends the run. A run is queued again, or ends as rejected or expired, by whichever comes
//! second of its step's answer and its attempt's report that it waits; each holds the run's row, so
//! the run is queued once and handed out once, or ends once.

use crate::database::{StoreError, Work};
use crate::ids::{PersonId, ProjectId, RunId, StepId};

use super::super::domain::{
    ENGINE_CHANGED, Ended, FEWER_CALLS, Outcome, RunState, StepState, script_after_wait,
};
use super::super::ports::{
    Finish, Governor, RunGroups, RunRecorder, RunStore, ScriptStore, Sessions,
};
use super::scripts::{close, goes_on};
use super::{Moving, tell};

#[derive(Debug, thiserror::Error)]
pub enum FinishError {
    #[error("the run is not running")]
    NotRunning,
    #[error("the run has no call that waits for its approval")]
    NoWait,
    #[error("the component the script goes on with is not kept")]
    NoComponent,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Stores how a running run's attempt ended, and records it with its compute, in one
/// transaction. An attempt that waits leaves the run waiting for its step's approval, queues it
/// again when that approval came first, or ends it when the step was rejected or its approval
/// expired first. A script that waits does so for the run of a tool it called. Any other end ends the
/// run, a script's as diverged when it asked for fewer calls than an earlier attempt. The session or
/// the script that started an ended run is told in the same transaction, and the approval of a run an
/// ended script leaves waiting is cancelled. Only a running run's
/// attempt ends, so a report of an attempt that already ended is refused and records nothing.
pub async fn finish_run(
    (store, sessions, governor): (&impl RunGroups, &dyn Sessions, &impl Governor),
    recorder: &impl RunRecorder,
    project: &ProjectId,
    run: &RunId,
    finish: Finish<'_>,
) -> Result<(), FinishError> {
    if finish.outcome == Outcome::Waiting {
        let ports = (store, sessions, recorder, governor);
        return wait(ports, project, run, finish).await;
    }
    let mut work = store.begin(project).await?;
    store.hold_family(&mut work, run).await?;
    let (ended, script) = end_attempt(store, &mut work, (project, run), finish).await?;
    let mut others = tell((store, sessions, governor), &mut work, project, &ended).await?;
    // After its session is told: every transaction holds a session before a component.
    if script {
        others.extend(close(store, &mut work, project, run).await?);
    }
    let attempt = Attempt {
        person: ended.person,
        state: ended.state,
        others,
    };
    let ports = (recorder, governor);
    settle(ports, &mut work, (project, run), (attempt, &finish)).await?;
    Ok(work.commit().await?)
}

/// Ends, as part of `work`, the running `run` as `finish` says: how it ended, and whether it is a
/// script.
async fn end_attempt(
    store: &impl ScriptStore,
    work: &mut Work,
    (project, run): (&ProjectId, &RunId),
    finish: Finish<'_>,
) -> Result<(Ended, bool), FinishError> {
    let script = store.hold_attempt(work, run).await?;
    let finish = match &script {
        Some(attempt) => script_finish(attempt.diverged(finish.outcome), finish),
        None => finish,
    };
    let ended = store.finish(work, (project, run), finish).await?;
    Ok((ended.ok_or(FinishError::NotRunning)?, script.is_some()))
}

/// The runs of `ended` that failed with the script that started them, whose approvals no one answers any
/// more.
pub fn failed_of(ended: &[(RunId, RunState)]) -> Vec<RunId> {
    let failed = ended.iter().filter(|(_, state)| *state == RunState::Failed);
    failed.map(|(run, _)| run.clone()).collect()
}

/// An attempt that ended, to record.
struct Attempt {
    person: Option<PersonId>,
    state: RunState,
    /// Each run that ended with it, as it did.
    others: Vec<(RunId, RunState)>,
}

/// Cancels, as part of `work`, what `run` still waited for when it ended, and the approvals of the runs that
/// failed with it, and then records how its
/// attempt ended, with its compute, what it asked the system for and was refused, and each run that ended
/// with it.
async fn settle(
    (recorder, governor): (&impl RunRecorder, &impl Governor),
    work: &mut Work,
    (project, run): (&ProjectId, &RunId),
    (attempt, finish): (Attempt, &Finish<'_>),
) -> Result<(), StoreError> {
    let mut failed = failed_of(&attempt.others);
    if attempt.state.ended() {
        failed.push(run.clone());
    }
    governor.cancel_approvals(work, &failed).await?;
    let ended = (attempt.state, finish.run_micros);
    recorder
        .record_attempt(work, project, (run, attempt.person.as_ref()), ended)
        .await?;
    recorder
        .record_system_refused(work, project, (run, finish.refused))
        .await?;
    for (other, state) in &attempt.others {
        recorder
            .record_ended(work, project, (other, *state))
            .await?;
    }
    Ok(())
}

/// How a script's attempt that ended as `finish` is kept: `diverged` when it is no replay of an
/// earlier one, and with an output of its own when its component could not run.
fn script_finish(diverged: bool, finish: Finish<'_>) -> Finish<'_> {
    if diverged {
        return Finish {
            outcome: Outcome::Diverged,
            output: FEWER_CALLS,
            ..finish
        };
    }
    let output = match finish.outcome {
        Outcome::EngineChanged => ENGINE_CHANGED,
        _ => finish.output,
    };
    Finish { output, ..finish }
}

/// Ends a running run's attempt at the step it waits on, and records the attempt with its compute:
/// the run waits while the step does, is queued again once the step was approved, and ends,
/// telling its session, once the step was rejected or its approval expired.
async fn wait(
    ports: Waiting<'_, impl RunGroups, impl RunRecorder, impl Governor>,
    project: &ProjectId,
    run: &RunId,
    finish: Finish<'_>,
) -> Result<(), FinishError> {
    let mut work = ports.0.begin(project).await?;
    match waited(ports, &mut work, (project, run), &finish).await {
        Ok(()) => Ok(work.commit().await?),
        // The refusal held the run's row, which a hand-out right after it would skip as taken.
        Err(refused) => {
            work.abandon().await?;
            Err(refused)
        }
    }
}

/// What moves a run whose attempt ended waiting: where runs are kept, the sessions told, the record, and
/// governance.
type Waiting<'a, S, R, G> = (&'a S, &'a dyn Sessions, &'a R, &'a G);

/// `wait`'s part of `work`, which holds the run's row from its start, after those of its group, or of
/// the runs it waits for when it is a script.
async fn waited(
    (store, sessions, recorder, governor): Waiting<
        '_,
        impl RunGroups,
        impl RunRecorder,
        impl Governor,
    >,
    work: &mut Work,
    (project, run): (&ProjectId, &RunId),
    finish: &Finish<'_>,
) -> Result<(), FinishError> {
    let (script, person) = hold_attempt(store, work, run).await?;
    let to = after_wait(store, work, run, script.as_deref()).await?;
    let moved = (to, finish.run_micros);
    let (ended, mut others) =
        go_on((store, sessions, governor), work, (project, run), moved).await?;
    if script.is_some() && ended.is_some() {
        others.extend(close(store, work, project, run).await?);
    }
    let attempt = Attempt {
        person,
        // An attempt that ended at its wait is recorded waiting, however the run goes on, unless
        // the step's answer ended the run.
        state: ended.unwrap_or(RunState::Waiting),
        others,
    };
    settle(
        (recorder, governor),
        work,
        (project, run),
        (attempt, finish),
    )
    .await?;
    Ok(())
}

/// Holds, as part of `work`, the running `run` after those of its group, or of the runs it waits for when
/// it is a script: the states of these, and the person it acts for.
async fn hold_attempt(
    store: &impl RunGroups,
    work: &mut Work,
    run: &RunId,
) -> Result<(Option<Vec<RunState>>, Option<PersonId>), FinishError> {
    store.hold_family(work, run).await?;
    let waited = store.waited(work, run).await?;
    match store.hold(work, run).await? {
        Some((RunState::Running, person)) => Ok((waited, person)),
        _ => Err(FinishError::NotRunning),
    }
}

/// Where `run`, whose attempt ended waiting, goes: a tool's by the step it waits on; a `script` by
/// the runs it waits for, whose states are `waited`, once the component it goes on with is kept.
async fn after_wait(
    store: &impl ScriptStore,
    work: &mut Work,
    run: &RunId,
    waited: Option<&[RunState]>,
) -> Result<RunState, FinishError> {
    let Some(waited) = waited else {
        let step = store.waited_on(work, run).await?;
        return Ok(step.ok_or(FinishError::NoWait)?.state.run_after_wait());
    };
    if waited.is_empty() {
        return Err(FinishError::NoWait);
    }
    let to = script_after_wait(waited);
    if !to.ended() && !store.component_kept(work, run).await? {
        return Err(FinishError::NoComponent);
    }
    Ok(to)
}

/// Moves, as part of `work`, the running `run` to `to`, ending it, with what started it told, when
/// what it waited for ended it; one of a group that waits may be the last its script's writes are listed
/// after: the state it ended in, if it did, and each run that ended with it.
async fn go_on(
    ports: Moving<'_, impl RunGroups, impl Governor>,
    work: &mut Work,
    (project, run): (&ProjectId, &RunId),
    (to, run_micros): (RunState, u64),
) -> Result<(Option<RunState>, Vec<(RunId, RunState)>), FinishError> {
    let store = ports.0;
    let moved = (RunState::Running, to);
    let Some(output) = to.unapproved() else {
        store.transition(work, run, moved, run_micros).await?;
        let script = match to {
            RunState::Waiting => store.script_of(work, run).await?,
            _ => None,
        };
        let stopped = match script {
            Some(script) => goes_on(ports, work, project, &script).await?,
            None => Vec::new(),
        };
        return Ok((None, stopped));
    };
    let ended = store
        .end(work, (project, run), moved, (output, run_micros))
        .await?
        .ok_or(FinishError::NotRunning)?;
    let stopped = tell(ports, work, project, &ended).await?;
    Ok((Some(to), stopped))
}

/// The person `run` acts for, the only one who answers its steps' approvals, read as part of
/// `work`, which holds the run's row, after those of its group, until it ends.
pub async fn hold_person(
    store: &impl RunGroups,
    work: &mut Work,
    run: &RunId,
) -> Result<Option<PersonId>, StoreError> {
    store.hold_family(work, run).await?;
    Ok(store.hold(work, run).await?.and_then(|(_, person)| person))
}

/// Lets the approved step `step` of `run` leave, as part of `work` that holds the run's row, and
/// queues the run if its attempt already ended waiting; a run still running is queued by its
/// attempt's report instead. An approval opened before steps names none, and queues its run.
pub async fn allow_step(
    store: &impl RunStore,
    work: &mut Work,
    (run, step): (&RunId, Option<&StepId>),
) -> Result<(), StoreError> {
    if let Some(step) = step {
        let moved = (StepState::Waiting, StepState::Allowed);
        store.move_step(work, step, moved).await?;
    }
    let queued = (RunState::Waiting, RunState::Queued);
    store.transition(work, run, queued, 0).await.map(drop)
}

/// Ends, as part of `work` that holds the run's row, the run whose step `step` was rejected or
/// whose approval expired, as `ended` says, `Rejected` or `Expired`: the step ends so, and so does
/// the run if its attempt already ended waiting, what started it told; a run still running ends once
/// its attempt reports that it waits. The runs that ended now and how, the script that called the run
/// among them, so their end is recorded.
pub async fn end_step(
    ports: Moving<'_, impl RunGroups, impl Governor>,
    work: &mut Work,
    project: &ProjectId,
    (run, step): (&RunId, Option<&StepId>),
    ended: RunState,
) -> Result<Vec<(RunId, RunState)>, StoreError> {
    let Some(output) = ended.unapproved() else {
        return Ok(Vec::new());
    };
    let step = step.map(|step| (step, StepState::unapproved(ended)));
    let stopped = stop(ports.0, work, (project, run, step), (ended, output)).await?;
    let Some(stopped) = stopped else {
        return Ok(Vec::new());
    };
    let mut all = vec![(run.clone(), ended)];
    all.extend(tell(ports, work, project, &stopped).await?);
    Ok(all)
}

/// Ends, as part of `work`, the waiting `step` of `run` in its state, and the run, once it waits, in `to`
/// with `output`: the run as it ended, if it did now.
pub(super) async fn stop(
    store: &impl RunStore,
    work: &mut Work,
    (project, run, step): (&ProjectId, &RunId, Option<(&StepId, StepState)>),
    (to, output): (RunState, &str),
) -> Result<Option<Ended>, StoreError> {
    if let Some((step, ended)) = step {
        let moved = (StepState::Waiting, ended);
        store.move_step(work, step, moved).await?;
    }
    let moved = (RunState::Waiting, to);
    store.end(work, (project, run), moved, (output, 0)).await
}
