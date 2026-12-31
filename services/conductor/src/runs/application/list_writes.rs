//! What a script's writes asked for together do once none of them runs any more: those that wait are shown
//! to the person in lists, all at once, so no list grows after it is seen.

use crate::database::{StoreError, Work};
use crate::ids::{ProjectId, RunId};

use super::super::domain::{AtRest, RunState, SCRIPT_ENDED};
use super::super::ports::{Governor, RunGroups};
use super::Moving;

/// Shows, as part of `work`, the writes `rest` found waiting to be shown, each list told to the session of
/// their script; none while a run of their call goes on. When the script already ended nobody is asked:
/// their runs fail, and are given back.
pub(super) async fn list_writes(
    (store, sessions, governor): Moving<'_, impl RunGroups, impl Governor>,
    work: &mut Work,
    project: &ProjectId,
    rest: AtRest,
) -> Result<Vec<(RunId, RunState)>, StoreError> {
    if rest.script.ended() {
        let runs: Vec<&RunId> = rest.writes.iter().map(|write| &write.run).collect();
        store.fail_waiting(work, &runs, SCRIPT_ENDED).await?;
        let failed = rest.writes.into_iter();
        return Ok(failed.map(|write| (write.run, RunState::Failed)).collect());
    }
    if rest.going || rest.writes.is_empty() {
        return Ok(Vec::new());
    }
    let session = rest.session.as_ref();
    let shown_in = (project, session.map(|(session, _)| session));
    let lists = governor.make_lists(work, shown_in, rest.writes).await?;
    for list in lists {
        store.list_runs(work, &list.runs, &list.id).await?;
        if let Some((session, step)) = session {
            let place = format!("list/{}", list.id);
            // The event's `approval_id` is the list's, since one answer is for all of it.
            let waits = (place.as_str(), &list.id, &list.tree);
            sessions
                .run_waits(work, project, (session, step), waits)
                .await?;
        }
    }
    Ok(Vec::new())
}
