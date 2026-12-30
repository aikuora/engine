//! Moving the runs of a list as the person answered each, before what started them is told once.

use crate::database::{StoreError, Work};
use crate::ids::{ProjectId, RunId, StepId};

use super::super::domain::{RunState, StepState, TAKEN_OUT};
use super::super::ports::{Governor, RunGroups};
use super::attempts::{allow_step, stop};
use super::{Moving, scripts};

/// How the write a run waits with was answered: the person let it leave, said no to the whole list, took
/// this one out of it, or answered nothing in time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepAnswer {
    Approved,
    Rejected,
    TakenOut,
    Expired,
}

impl StepAnswer {
    /// The state the run ends in and its output, or `None` for one that goes on.
    fn ends(self) -> Option<(RunState, &'static str)> {
        let (to, output) = match self {
            Self::Approved => return None,
            Self::TakenOut => (RunState::Rejected, Some(TAKEN_OUT)),
            Self::Rejected => (RunState::Rejected, RunState::Rejected.unapproved()),
            Self::Expired => (RunState::Expired, RunState::Expired.unapproved()),
        };
        Some((to, output.unwrap_or_default()))
    }
}

/// Moves, as part of `work` that holds the runs of their group, each run of a list as `answered` says, and
/// then their script: each run that ended now, and how. One taken out ends as rejected and stops no other.
pub async fn answer_runs(
    ports: Moving<'_, impl RunGroups, impl Governor>,
    work: &mut Work,
    project: &ProjectId,
    answered: &[(&RunId, Option<&StepId>, StepAnswer)],
) -> Result<Vec<(RunId, RunState)>, StoreError> {
    let store = ports.0;
    let mut ended = Vec::new();
    let mut script = None;
    for (run, step, answer) in answered {
        let Some((to, output)) = answer.ends() else {
            allow_step(store, work, (run, *step)).await?;
            continue;
        };
        if *answer == StepAnswer::TakenOut {
            store.take_out(work, run).await?;
        }
        let step = step.map(|step| (step, StepState::unapproved(to)));
        let stopped = stop(store, work, (project, run, step), (to, output)).await?;
        if let Some(stopped) = stopped {
            ended.push((stopped.run, to));
            script = stopped.parent.or(script);
        }
    }
    if let Some(script) = script {
        ended.extend(scripts::goes_on(ports, work, project, &script).await?);
    }
    Ok(ended)
}
