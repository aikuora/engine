//! Giving a project's key, made on its first ask.

use crate::database::StoreError;
use crate::ids::ProjectId;

use super::super::domain::ProjectKey;
use super::super::ports::{Cipher, KeyStore, MasterKey, MasterKeyError};

/// The project's key was neither found nor made.
#[derive(Debug, thiserror::Error)]
pub enum GetProjectKeyError {
    #[error(transparent)]
    MasterKey(#[from] MasterKeyError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The key of `project`, made on its first ask: a fresh pair whose private key is kept only as the
/// master key wrapped it.
pub async fn get_project_key(
    store: &impl KeyStore,
    master: &impl MasterKey,
    cipher: &impl Cipher,
    project: &ProjectId,
) -> Result<ProjectKey, GetProjectKeyError> {
    if let Some(key) = store.key(project).await? {
        return Ok(key);
    }
    let (private, public) = cipher.generate();
    let wrapped = master.wrap(&private).await?;
    Ok(store.keep(project, &public, &wrapped).await?)
}
