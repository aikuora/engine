//! How a run's attempt ends, recorded with its compute, and the answer that lets its waiting step
//! leave or ends the run. A run is queued again, or ends as rejected or expired, by whichever comes
//! second of its step's answer and its attempt's report that it waits; each holds the run's row, so
//! the run is queued once and handed out once, or ends once.

use crate::database::{StoreError, Work};
use crate::ids::{PersonId, ProjectId, RunId, StepId};

use super::super::domain::{
    ENGINE_CHANGED, Ended, FEWER_CALLS, Outcome, RunState, StepState, script_after_wait,
};
use super::super::ports::{Finish, Governor, RunRecorder, RunStore, ScriptStore, Sessions};
use super::scripts::close;
use super::tell;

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
    (store, sessions, governor): (&impl ScriptStore, &dyn Sessions, &impl Governor),
    recorder: &impl RunRecorder,
    project: &ProjectId,
    run: &RunId,
    finish: Finish<'_>,
) -> Result<(), FinishError> {
    if finish.outcome == Outcome::Waiting {
        return wait((store, sessions, recorder), project, run, finish).await;
    }
    let mut work = store.begin(project).await?;
    let (ended, script) = end_attempt(store, &mut work, (project, run), finish).await?;
    let stopped = tell((store, sessions), &mut work, project, &ended).await?;
    // After its session is told: every transaction holds a session before a component.
    let mut others = Vec::new();
    if script {
        others = close(store, &mut work, project, run).await?;
        let left: Vec<RunId> = others.iter().map(|(run, _)| run.clone()).collect();
        governor.cancel_approvals(&mut work, &left).await?;
    }
    others.extend(stopped.map(|script| (script, ended.state)));
    let attempt = Attempt {
        person: ended.person,
        state: ended.state,
        others,
    };
    record(recorder, &mut work, (project, run), (attempt, &finish)).await?;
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

/// An attempt that ended, to record.
struct Attempt {
    person: Option<PersonId>,
    state: RunState,
    /// Each run that ended with it, as it did.
    others: Vec<(RunId, RunState)>,
}

/// Records, as part of `work`, how the attempt of `run` ended, with its compute, what it asked the
/// system for and was refused, and each run that ended with it.
async fn record(
    recorder: &impl RunRecorder,
    work: &mut Work,
    (project, run): (&ProjectId, &RunId),
    (attempt, finish): (Attempt, &Finish<'_>),
) -> Result<(), StoreError> {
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
    (store, sessions, recorder): (&impl ScriptStore, &dyn Sessions, &impl RunRecorder),
    project: &ProjectId,
    run: &RunId,
    finish: Finish<'_>,
) -> Result<(), FinishError> {
    let mut work = store.begin(project).await?;
    let ports = (store, sessions, recorder);
    match waited(ports, &mut work, (project, run), &finish).await {
        Ok(()) => Ok(work.commit().await?),
        // The refusal held the run's row, which a hand-out right after it would skip as taken.
        Err(refused) => {
            work.abandon().await?;
            Err(refused)
        }
    }
}

/// `wait`'s part of `work`, which holds the run's row from its start, after that of the run it waits
/// for when it is a script.
async fn waited(
    (store, sessions, recorder): (&impl ScriptStore, &dyn Sessions, &impl RunRecorder),
    work: &mut Work,
    (project, run): (&ProjectId, &RunId),
    finish: &Finish<'_>,
) -> Result<(), FinishError> {
    let script = store.hold_waited(work, run).await?;
    let Some((RunState::Running, person)) = store.hold(work, run).await? else {
        return Err(FinishError::NotRunning);
    };
    let to = after_wait(store, work, run, (script.is_some(), script.flatten())).await?;
    let moved = (to, finish.run_micros);
    let (ended, stopped) = go_on((store, sessions), work, (project, run), moved).await?;
    let mut others: Vec<_> = stopped.map(|script| (script, to)).into_iter().collect();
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
    record(recorder, work, (project, run), (attempt, finish)).await?;
    Ok(())
}

/// Where `run`, whose attempt ended waiting, goes: a tool's by the step it waits on; a `script` by
/// the run it waits for, which is `waited`, once the component it goes on with is kept.
async fn after_wait(
    store: &impl ScriptStore,
    work: &mut Work,
    run: &RunId,
    (script, waited): (bool, Option<RunState>),
) -> Result<RunState, FinishError> {
    if !script {
        let step = store.waited_on(work, run).await?;
        return Ok(step.ok_or(FinishError::NoWait)?.state.run_after_wait());
    }
    let to = script_after_wait(waited.ok_or(FinishError::NoWait)?);
    if !to.ended() && !store.component_kept(work, run).await? {
        return Err(FinishError::NoComponent);
    }
    Ok(to)
}

/// Moves, as part of `work`, the running `run` to `to`, ending it, with what started it told, when
/// what it waited for ended it: the state it ended in, if it did, and the script that ended with it.
async fn go_on(
    (store, sessions): (&impl ScriptStore, &dyn Sessions),
    work: &mut Work,
    (project, run): (&ProjectId, &RunId),
    (to, run_micros): (RunState, u64),
) -> Result<(Option<RunState>, Option<RunId>), FinishError> {
    let moved = (RunState::Running, to);
    let Some(output) = to.unapproved() else {
        store.transition(work, run, moved, run_micros).await?;
        return Ok((None, None));
    };
    let ended = store
        .end(work, (project, run), moved, (output, run_micros))
        .await?
        .ok_or(FinishError::NotRunning)?;
    let stopped = tell((store, sessions), work, project, &ended).await?;
    Ok((Some(to), stopped))
}

/// The person `run` acts for, the only one who answers its steps' approvals, read as part of
/// `work`, which holds the run's row until it ends.
pub async fn hold_person(
    store: &impl RunStore,
    work: &mut Work,
    run: &RunId,
) -> Result<Option<PersonId>, StoreError> {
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
/// its attempt reports that it waits. The runs that ended now, the script that called the run among
/// them, so their end is recorded.
pub async fn end_step(
    (store, sessions): (&impl ScriptStore, &dyn Sessions),
    work: &mut Work,
    project: &ProjectId,
    (run, step): (&RunId, Option<&StepId>),
    ended: RunState,
) -> Result<Vec<RunId>, StoreError> {
    let Some(output) = ended.unapproved() else {
        return Ok(Vec::new());
    };
    if let Some(step) = step {
        let to = if ended == RunState::Rejected {
            StepState::Rejected
        } else {
            StepState::Expired
        };
        store
            .move_step(work, step, (StepState::Waiting, to))
            .await?;
    }
    let moved = (RunState::Waiting, ended);
    let Some(stopped) = store.end(work, (project, run), moved, (output, 0)).await? else {
        return Ok(Vec::new());
    };
    let script = tell((store, sessions), work, project, &stopped).await?;
    Ok([Some(run.clone()), script].into_iter().flatten().collect())
}
