//! Admitting a request only from the caller its route answers.

use crate::database::StoreError;

use super::super::domain::{Caller, Callers};
use super::super::ports::Hasher;

/// Why a request is refused before vault does anything else.
#[derive(Debug, thiserror::Error)]
pub enum AdmitCallerError {
    #[error("no known service key")]
    Anonymous,
    #[error("this route answers another caller")]
    Other,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Admits a request whose service key is `presented` only when it is `expected`'s.
pub async fn admit_caller(
    hasher: &impl Hasher,
    callers: &Callers,
    presented: Option<&str>,
    expected: Caller,
) -> Result<(), AdmitCallerError> {
    let presented = presented.ok_or(AdmitCallerError::Anonymous)?;
    let caller = callers
        .identify(&hasher.hash(presented).await?)
        .ok_or(AdmitCallerError::Anonymous)?;
    if caller == expected {
        Ok(())
    } else {
        Err(AdmitCallerError::Other)
    }
}
