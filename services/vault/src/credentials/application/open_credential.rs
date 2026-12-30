//! Opening the one credential a signed request names, once.

use crate::ids::ProjectId;

use super::super::domain::{Credential, Spending, WantedCredential};
use super::super::ports::{OpenError, Opener, SealedStore, Spent};

/// Why a credential was not opened.
#[derive(Debug, thiserror::Error)]
pub enum OpenCredentialError {
    #[error("the request was already spent")]
    Spent,
    #[error(transparent)]
    Failed(#[from] OpenError),
}

/// The credential `wanted` names in `project`, for the request `spending`, which it spends at
/// `now`, so the request opens nothing again: the sealed one when stored, and for a model key only
/// when it was sealed for the kind asked. Every credential is only ever sealed.
pub async fn open_credential(
    store: &impl SealedStore,
    opener: &impl Opener,
    (project, wanted): (&ProjectId, &WantedCredential),
    (spending, now): (&Spending, i64),
) -> Result<Option<Credential>, OpenCredentialError> {
    let entry = wanted.entry();
    let spent = store
        .spend(project, entry, spending, now)
        .await
        .map_err(|error| OpenError::Failed(error.to_string()))?;
    let Spent::Now(sealed) = spent else {
        return Err(OpenCredentialError::Spent);
    };
    let Some(sealed) = sealed.filter(|sealed| wanted.fits(sealed)) else {
        return Ok(None);
    };
    let held = opener
        .open(project, &sealed, &sealed.info(project, entry))
        .await?;
    Credential::opened(held)
        .map(Some)
        .ok_or(OpenCredentialError::Failed(OpenError::NotOpened))
}
