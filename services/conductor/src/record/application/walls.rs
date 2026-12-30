//! What a project's code tried and was refused: by the walls around its process, as `sandbox`'s main
//! process reports it, one entry per kind of attempt, naming what was tried, with how many times as
//! its content; and by the functions of a system a script has none of, as its run's end reports them.

use protocol::RefusedAttempts;

use crate::database::{StoreError, Work};
use crate::ids::{ProjectId, RunId};

use super::super::domain::EntryKind;
use super::super::ports::{NewEntry, RecordStore};
use super::entry;

/// Records every attempt of `refused` in `project`, all or none, so a report that failed can be
/// sent again whole. It names no run, since a project's process runs several at once.
pub async fn record_attempts(
    store: &impl RecordStore,
    project: &ProjectId,
    refused: &RefusedAttempts,
) -> Result<(), StoreError> {
    let mut work = store.begin(project).await?;
    for attempt in &refused.attempts {
        let count = serde_json::json!({ "count": attempt.count }).to_string();
        let entry = NewEntry {
            outcome: Some(&attempt.tried),
            content: Some(&count),
            ..entry(EntryKind::AttemptRefused)
        };
        store.append_in(&mut work, project, entry).await?;
    }
    work.commit().await
}

/// Records, as part of `work`, each function of the system the script `run` was refused, by name.
/// The project's own process reports them, so code that escaped Wasmtime could forge or hide one.
pub async fn record_system_refused(
    store: &impl RecordStore,
    work: &mut Work,
    project: &ProjectId,
    (run, refused): (&RunId, &[String]),
) -> Result<(), StoreError> {
    for function in refused {
        let entry = NewEntry {
            run: Some(run),
            outcome: Some(function),
            ..entry(EntryKind::AttemptRefused)
        };
        store.append_in(work, project, entry).await?;
    }
    Ok(())
}
