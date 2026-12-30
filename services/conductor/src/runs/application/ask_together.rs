//! Answers a tool a script calls with many inputs at once: each a run of its own, all of them saved in
//! one transaction, for the person the script acts for.

use crate::database::{StoreError, Work};
use crate::ids::{ProjectId, RunId, VersionId};

use super::super::domain::{AskedTogether, HeldTogether, TogetherAnswer, ToolRefusal};
use super::super::ports::{Governor, RunGroups, RunRecorder};
use super::scripts::{ScriptError, decide, start};

/// Answers the call `asked` of the script `run`: how its runs go, or, the first time, those runs
/// queued. An input its tool cannot run is refused, kept so and recorded, and stops no other. The
/// Grants are read before the script's row is held again, since they are read on a connection of their
/// own.
pub async fn ask_together(
    ports: Asking<'_, impl RunGroups, impl Governor, impl RunRecorder>,
    ids: (&ProjectId, &RunId),
    asked: &AskedTogether<'_>,
) -> Result<TogetherAnswer, ScriptError> {
    let store = ports.0;
    let decided = match open(store, ids, asked).await? {
        Opened::Answered(answer) => return Ok(answer),
        Opened::New(work, held) => {
            work.abandon().await?;
            grants(ports.1, ids.0, (&held, asked)).await?
        }
    };
    if let Opened::New(work, held) = open(store, ids, asked).await? {
        save((store, ports.2), work, ids, (&held, asked, decided)).await?;
    }
    match open(store, ids, asked).await? {
        Opened::Answered(answer) => Ok(answer),
        // What was just saved is there for as long as the script runs.
        Opened::New(..) => Err(ScriptError::NotRunning),
    }
}

/// What answers a script: where runs are kept, governance, and the record.
type Asking<'a, S, G, R> = (&'a S, &'a G, &'a R);

/// How a `together` begins to be answered.
enum Opened {
    /// What the script saved decides it.
    Answered(TogetherAnswer),
    /// It is asked for the first time: the script as its work holds it.
    New(Work, HeldTogether),
}

/// Holds the script `run` and answers `asked` with what it saved, if anything decides it already.
async fn open(
    store: &impl RunGroups,
    (project, run): (&ProjectId, &RunId),
    asked: &AskedTogether<'_>,
) -> Result<Opened, ScriptError> {
    let mut work = store.begin(project).await?;
    let Some(held) = store.hold_together(&mut work, run, asked).await? else {
        return Err(ScriptError::NotRunning);
    };
    let Some(answer) = held.answer(asked.first) else {
        return Ok(Opened::New(work, held));
    };
    if answer != TogetherAnswer::Diverged {
        store.note_call(&mut work, run, asked.last()).await?;
    }
    work.commit().await?;
    Ok(Opened::Answered(answer))
}

/// The version the runs of `asked` run under, or why none may, read once for them all, since they are
/// all of one tool. Inputs that cannot run need none read.
async fn grants(
    governor: &impl Governor,
    project: &ProjectId,
    (held, asked): (&HeldTogether, &AskedTogether<'_>),
) -> Result<Result<Option<VersionId>, ToolRefusal>, StoreError> {
    let can_run = asked
        .calls
        .iter()
        .find(|call| held.script.offered(call).is_ok());
    match can_run {
        Some(call) => decide(governor, project, (&held.script, call)).await,
        None => Ok(Ok(None)),
    }
}

/// Queues, in `work`, which ends here, a run for each input of `asked`, under what `decided` says, or
/// keeps why it is refused; each refusal is recorded after.
async fn save(
    (store, recorder): (&impl RunGroups, &impl RunRecorder),
    mut work: Work,
    (project, run): (&ProjectId, &RunId),
    (held, asked, decided): (
        &HeldTogether,
        &AskedTogether<'_>,
        Result<Option<VersionId>, ToolRefusal>,
    ),
) -> Result<(), StoreError> {
    store.note_call(&mut work, run, asked.last()).await?;
    let mut refused = Vec::new();
    let group = Some(asked.first);
    for call in &asked.calls {
        let new = (&held.script, call, decided.clone());
        if let Err(refusal) = start(store, &mut work, (project, run), new, group).await? {
            let kept = (call, refusal, group);
            store.keep_refusal(&mut work, run, kept).await?;
            refused.push(refusal.as_str());
        }
    }
    work.commit().await?;
    let person = (&held.script.person, Some(run));
    for reason in refused {
        recorder.record_refused(project, person, reason).await?;
    }
    Ok(())
}
