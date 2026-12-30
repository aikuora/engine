//! Storing a sealed credential once it opens for its entry.

use crate::database::StoreError;
use crate::ids::ProjectId;

use super::super::domain::{Credential, Entry, NotSealed, read};
use super::super::ports::{OpenError, Opener, SealedStore, Stored};

/// Why a sealed credential is not stored.
#[derive(Debug, thiserror::Error)]
pub enum StoreCredentialError {
    #[error(transparent)]
    NotSealed(#[from] NotSealed),
    #[error("the sealed credential does not open as this entry of this project with its key")]
    NotOpened,
    #[error("the sealed credential's ticket was already spent")]
    Spent,
    #[error("{0}")]
    Failed(String),
}

impl From<StoreError> for StoreCredentialError {
    fn from(error: StoreError) -> Self {
        Self::Failed(error.to_string())
    }
}

impl From<OpenError> for StoreCredentialError {
    fn from(error: OpenError) -> Self {
        match error {
            OpenError::NotOpened => Self::NotOpened,
            OpenError::Failed(cause) => Self::Failed(cause),
        }
    }
}

/// Stores `body`, one sealed credential, as `entry` of `project`. It is opened once, with the
/// `info` of that entry, the model provider's kind it names and its own ticket, to prove it was
/// sealed for exactly that; what it holds is dropped at once, and only the sealed bytes are kept.
pub async fn store_credential(
    store: &impl SealedStore,
    opener: &impl Opener,
    project: &ProjectId,
    entry: &Entry,
    body: &[u8],
) -> Result<Stored, StoreCredentialError> {
    let sealed = read(body)?;
    sealed.bound_to(entry)?;
    if store.spent(project, &sealed.ticket).await? {
        return Err(StoreCredentialError::Spent);
    }
    let held = opener
        .open(project, &sealed, &sealed.info(project, entry))
        .await?;
    if Credential::opened(held).is_none() {
        return Err(StoreCredentialError::NotOpened);
    }
    store
        .keep(project, entry, &sealed)
        .await?
        .ok_or(StoreCredentialError::Spent)
}
