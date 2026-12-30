//! Opening bytes sealed for a project's key.

use crate::database::StoreError;
use crate::ids::ProjectId;

use super::super::domain::Sealing;
use super::super::ports::{Cipher, KeyStore, MasterKey, MasterKeyError};

/// The sealed bytes did not open.
#[derive(Debug, thiserror::Error)]
pub enum OpenSealedError {
    #[error("the bytes are not sealed for the project's key")]
    OtherKey,
    #[error("the bytes do not open")]
    NotOpened,
    #[error(transparent)]
    MasterKey(#[from] MasterKeyError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// What `sealing` holds, when it is sealed for the current key of `project` with its `info`. The
/// private key is unwrapped for this open alone and dropped with it, so every open is one use of
/// the master key, which its key service logs.
pub async fn open_sealed(
    store: &impl KeyStore,
    master: &impl MasterKey,
    cipher: &impl Cipher,
    project: &ProjectId,
    sealing: &Sealing<'_>,
) -> Result<Vec<u8>, OpenSealedError> {
    let key = store.key(project).await?.ok_or(OpenSealedError::OtherKey)?;
    if key.id.as_str() != sealing.key {
        return Err(OpenSealedError::OtherKey);
    }
    let private = master.unwrap(&key.wrapped).await?;
    cipher
        .open(&private, sealing.enc, sealing.ciphertext, sealing.info)
        .ok_or(OpenSealedError::NotOpened)
}
