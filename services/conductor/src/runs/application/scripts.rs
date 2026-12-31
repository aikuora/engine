//! An agent's script as a run: asked for once by its session's step, each tool it calls decided as a
//! call of the model is and run as a run of its own, and moved by how that run ends. Every work that
//! moves both holds the tool's run, with every run of its group, before the script's, then the
//! session, then the script's component, and the record's chain last.

use std::collections::HashMap;

use crate::database::{StoreError, Work};
use crate::governance::{DecideError, ToolName};
use crate::ids::{AgentSessionId, PersonId, ProjectId, RunId, VersionId};

use super::super::domain::{
    AskedTool, HeldScript, NewScript, RUN_SCRIPT, RunState, SCRIPT_ENDED, ScriptCall, ToolAnswer,
    ToolRefusal, script_after_wait,
};
use super::super::ports::{Governor, NewRun, RunGroups, RunRecorder, ScriptStore, Sessions};
use super::list_writes::list_writes;
use super::{Accepted, Moving};

/// Asks for the script the session step `step` wrote, for the session's person, once: a session
/// step asking again gets the run it started.
pub async fn request_session_script(
    store: &impl ScriptStore,
    (project, person): (&ProjectId, &PersonId),
    script: NewScript<'_>,
    step: (&AgentSessionId, &str),
) -> Result<Accepted, StoreError> {
    if let Some(started) = store.of_session_step(project, step).await? {
        return Ok(Accepted {
            run: started.run,
            state: started.state,
        });
    }
    let tool =
        ToolName::parse(RUN_SCRIPT).ok_or_else(|| StoreError::Unknown(RUN_SCRIPT.to_owned()))?;
    let mut work = store.begin(project).await?;
    let new = NewRun {
        person,
        tool: &tool,
        input: &serde_json::json!({}),
        version: None,
        session: Some(step),
        parent: None,
        group: None,
    };
    let run = store.create(&mut work, project, new).await?;
    store
        .create_script(&mut work, project, (&run, script))
        .await?;
    work.commit().await?;
    Ok(Accepted {
        run,
        state: RunState::Queued,
    })
}

/// Why a script's call was not answered.
#[derive(Debug, thiserror::Error)]
pub enum ScriptError {
    #[error("no such script is running")]
    NotRunning,
    #[error("the component is not the one the script began with")]
    OtherComponent,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Answers the call `asked` of the script `run`: how the run it started goes, or, the first time,
/// that run started, when the tool is one its agent offered and every endpoint it uses has a Grant
/// that applies, or its refusal kept, and recorded with the person the script acts for within the
/// record's cap. The Grants are read before the script's row is held again, since they are read on
/// a connection of their own.
pub async fn ask_tool(
    (store, governor, recorder): (&impl ScriptStore, &impl Governor, &impl RunRecorder),
    (project, run): (&ProjectId, &RunId),
    asked: &AskedTool<'_>,
) -> Result<ToolAnswer, ScriptError> {
    let decided = match open(store, (project, run), asked).await? {
        Opened::Answered(answer) => return Ok(answer),
        Opened::New(work, held) => {
            work.abandon().await?;
            decide(governor, project, (&held, asked)).await?
        }
    };
    match open(store, (project, run), asked).await? {
        Opened::Answered(answer) => Ok(answer),
        Opened::New(work, held) => {
            let asked = (&held, asked, decided);
            Ok(answer_new((store, recorder), work, (project, run), asked).await?)
        }
    }
}

/// Answers a call asked for the first time, as part of `work`, which holds the script: its run is
/// queued, or its refusal kept and then recorded.
async fn answer_new(
    (store, recorder): (&impl ScriptStore, &impl RunRecorder),
    mut work: Work,
    (project, run): (&ProjectId, &RunId),
    (held, asked, decided): NewCall<'_>,
) -> Result<ToolAnswer, StoreError> {
    store.note_call(&mut work, run, asked.sequence).await?;
    let new = (held, asked, decided);
    let started = start(store, &mut work, (project, run), new, None).await?;
    let Err(refusal) = started else {
        work.commit().await?;
        return Ok(ToolAnswer::Going);
    };
    store
        .keep_refusal(&mut work, run, (asked, refusal, None))
        .await?;
    work.commit().await?;
    let refused = (&held.person, Some(run));
    recorder
        .record_refused(project, refused, refusal.as_str())
        .await?;
    Ok(ToolAnswer::Refused(refusal))
}

/// Queues, as part of `work`, the run of the tool `asked` for the script `held`, under the version
/// `decided`, as one of the `group` that starts at a place, if it is of one, or why it is refused.
pub(super) async fn start(
    store: &impl ScriptStore,
    work: &mut Work,
    (project, run): (&ProjectId, &RunId),
    (held, asked, decided): NewCall<'_>,
    group: Option<u32>,
) -> Result<Result<(), ToolRefusal>, StoreError> {
    let (version, tool, input) = match (decided, held.offered(asked)) {
        (Ok(version), Ok((tool, input))) => (version, tool, input),
        (Err(refusal), _) | (_, Err(refusal)) => return Ok(Err(refusal)),
    };
    let new = NewRun {
        person: &held.person,
        tool: &tool,
        input,
        version: version.as_ref(),
        session: None,
        parent: Some((run, asked.sequence)),
        group,
    };
    store.create(work, project, new).await?;
    Ok(Ok(()))
}

/// A call asked for the first time: its script, the call, and the version it runs under or why it is
/// refused.
pub(super) type NewCall<'a> = (
    &'a HeldScript,
    &'a AskedTool<'a>,
    Result<Option<VersionId>, ToolRefusal>,
);

/// How a script's call begins to be answered.
enum Opened {
    /// What the script saved decides it.
    Answered(ToolAnswer),
    /// It is asked for the first time: the script as its work holds it.
    New(Work, HeldScript),
}

/// Holds the script `run` and answers `asked` with what it saved, if anything decides it already.
async fn open(
    store: &impl ScriptStore,
    (project, run): (&ProjectId, &RunId),
    asked: &AskedTool<'_>,
) -> Result<Opened, ScriptError> {
    let mut work = store.begin(project).await?;
    let Some(held) = store.hold_script(&mut work, run, asked).await? else {
        return Err(ScriptError::NotRunning);
    };
    let Some(answer) = noted(store, &mut work, run, (&held, asked.sequence)).await? else {
        return Ok(Opened::New(work, held));
    };
    work.commit().await?;
    Ok(Opened::Answered(answer))
}

/// What the call `sequence` is answered with what the script `held` saved, once this attempt is
/// noted to have asked for it, if anything decides it already.
async fn noted(
    store: &impl ScriptStore,
    work: &mut Work,
    run: &RunId,
    (held, sequence): (&HeldScript, u32),
) -> Result<Option<ToolAnswer>, StoreError> {
    let answer = held.answer(sequence);
    let replayed = !matches!(
        answer,
        None | Some(ToolAnswer::Diverged | ToolAnswer::Refused(ToolRefusal::TooManyCalls))
    );
    if replayed {
        store.note_call(work, run, sequence).await?;
    }
    Ok(answer)
}

/// The version `asked` runs under, once its tool is one `held` was offered and its Grants apply, or
/// why it is refused.
pub(super) async fn decide(
    governor: &impl Governor,
    project: &ProjectId,
    (held, asked): (&HeldScript, &AskedTool<'_>),
) -> Result<Result<Option<VersionId>, ToolRefusal>, StoreError> {
    let tool = match held.offered(asked) {
        Ok((tool, _)) => tool,
        Err(refusal) => return Ok(Err(refusal)),
    };
    match governor.decide(project, &tool).await {
        Ok(decided) => Ok(Ok(decided.version)),
        Err(DecideError::NoGrant) => Ok(Err(ToolRefusal::NoGrant)),
        Err(DecideError::Store(error)) => Err(error),
    }
}

/// Keeps `component` for the running script `run`, which began with it, so it may wait.
pub async fn keep_script_component(
    store: &impl ScriptStore,
    (project, run): (&ProjectId, &RunId),
    component: &[u8],
) -> Result<(), ScriptError> {
    let mut work = store.begin(project).await?;
    if !store.keep_component(&mut work, run, component).await? {
        work.abandon().await?;
        return Err(ScriptError::OtherComponent);
    }
    Ok(work.commit().await?)
}

/// The component kept for the running script `run`, if one is.
pub async fn script_component(
    store: &impl ScriptStore,
    project: &ProjectId,
    run: &RunId,
) -> Result<Option<Vec<u8>>, StoreError> {
    let mut work = store.begin(project).await?;
    let component = store.component(&mut work, run).await?;
    work.commit().await?;
    Ok(component)
}

/// Each tool the scripts of `session` called, by the session step of its script.
pub async fn session_script_calls(
    store: &impl ScriptStore,
    project: &ProjectId,
    session: &AgentSessionId,
) -> Result<HashMap<String, Vec<ScriptCall>>, StoreError> {
    let mut work = store.begin(project).await?;
    let calls = store.session_calls(&mut work, session).await?;
    work.commit().await?;
    Ok(calls)
}

/// Lets go, as part of `work`, of what the script `run`, which just ended, leaves: the component no
/// other needs, and each run it started that is queued or waits, which fails; those.
pub(super) async fn close(
    store: &impl ScriptStore,
    work: &mut Work,
    project: &ProjectId,
    run: &RunId,
) -> Result<Vec<(RunId, RunState)>, StoreError> {
    let failed = fail_unended(store, work, run).await?;
    store.drop_component(work, project, run).await?;
    Ok(failed)
}

/// Fails, as part of `work`, each run the script `run` started that is queued or waits; those.
async fn fail_unended(
    store: &impl ScriptStore,
    work: &mut Work,
    run: &RunId,
) -> Result<Vec<(RunId, RunState)>, StoreError> {
    let failed = store.fail_unended(work, run, SCRIPT_ENDED).await?;
    Ok(failed
        .into_iter()
        .map(|run| (run, RunState::Failed))
        .collect())
}

/// Moves, as part of `work` that holds the group of a run of `script` that just ended or waits, that
/// script, once it waits for it: it is queued again when every run of the call ended, or ends as the first
/// of them that was not approved. When none of them runs any more, the writes that wait are shown to the
/// person. Each run that ended now, the script first. One still running asks for itself.
pub(super) async fn goes_on(
    ports: Moving<'_, impl RunGroups, impl Governor>,
    work: &mut Work,
    project: &ProjectId,
    script: &RunId,
) -> Result<Vec<(RunId, RunState)>, StoreError> {
    let store = ports.0;
    let rest = store.at_rest(work, script).await?;
    if rest.script.ended() || !rest.writes.is_empty() && rest.unapproved.is_none() {
        return list_writes(ports, work, project, rest).await;
    }
    let waited = store.waited(work, script).await?.unwrap_or_default();
    let to = rest
        .unapproved
        .unwrap_or_else(|| script_after_wait(&waited));
    if let Some(output) = to.unapproved() {
        return stopped((store, ports.1), work, (project, script), (to, output)).await;
    }
    if to == RunState::Queued {
        let moved = (RunState::Waiting, to);
        store.transition(work, script, moved, 0).await?;
    }
    Ok(Vec::new())
}

/// Ends, as part of `work`, the waiting `script` in `to` with `output`, its session told, and what it left:
/// each run that ended now, the script first. One still running ends once it reports that it waits, and
/// until then nothing else it asked for can be approved.
async fn stopped(
    (store, sessions): (&impl ScriptStore, &dyn Sessions),
    work: &mut Work,
    (project, script): (&ProjectId, &RunId),
    (to, output): (RunState, &str),
) -> Result<Vec<(RunId, RunState)>, StoreError> {
    let moved = (RunState::Waiting, to);
    let stopped = store
        .end(work, (project, script), moved, (output, 0))
        .await?;
    let Some(stopped) = stopped else {
        return fail_unended(store, work, script).await;
    };
    if let Some((session, step)) = &stopped.session {
        sessions.run_ended(work, project, (session, step)).await?;
    }
    let mut ended = vec![(script.clone(), to)];
    ended.extend(close(store, work, project, script).await?);
    Ok(ended)
}
