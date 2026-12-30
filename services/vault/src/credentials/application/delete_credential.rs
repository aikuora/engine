//! Deleting a sealed credential.

use crate::database::StoreError;
use crate::ids::ProjectId;

use super::super::domain::Entry;
use super::super::ports::SealedStore;

/// Deletes the sealed credential of `entry` in `project`; whether it had one.
pub async fn delete_credential(
    store: &impl SealedStore,
    project: &ProjectId,
    entry: &Entry,
) -> Result<bool, StoreError> {
    store.delete(project, entry).await
}
