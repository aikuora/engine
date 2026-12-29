//! What the walls around a project's process refused, as `sandbox`'s main process reports it: one
//! entry per kind of attempt, naming what was tried, with how many times as its content.

use protocol::RefusedAttempts;

use crate::database::StoreError;
use crate::ids::ProjectId;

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
