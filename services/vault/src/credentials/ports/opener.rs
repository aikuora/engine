//! The opening of sealed bytes.

use std::future::Future;

use crate::ids::ProjectId;

use super::super::domain::SealedCredential;

/// Sealed bytes did not give what they hold.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("the bytes are not sealed with this info for the project's current key")]
    NotOpened,
    #[error("the key service or the database failed: {0}")]
    Failed(String),
}

pub trait Opener: Sync {
    /// What `sealed` holds, when it is sealed for the current key of `project` with `info`.
    fn open(
        &self,
        project: &ProjectId,
        sealed: &SealedCredential,
        info: &[u8],
    ) -> impl Future<Output = Result<Vec<u8>, OpenError>> + Send;
}
